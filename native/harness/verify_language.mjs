// The language of the interface, end to end: the choices, restart, presets, tables, a language of the user, the page.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import vm from 'node:vm'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)

async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async() => (await fetch(web + '/api/snapshot')).json()
    const ok = async(cmd, args = {}) => {
      const r = await (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
      assert.equal(r.ok, true, r.error)
      return state()
    }
    await check({ web, state, ok })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}
const group = s => s.plugins.filter(p => p.manifest.group === 'language')
const on = s => group(s).filter(p => p.enabled).map(p => p.manifest.id)
const own = 'user.language.mine'
// The rules of the page, outside of a browser.
const page = vm.createContext({ navigator: { language: 'de-DE' } })
vm.runInContext(await readFile(new URL('./crates/lx-shell-web/src/lang.js', import.meta.url), 'utf8') + '\nglobalThis.use = (t, own) => { words = wordsOf(t, own) }; globalThis.speakOne = say; globalThis.near = nearestLanguage', page)
const lines = text => text.trimEnd().split('\n').map(l => l.split('\t'))

try {
  await run(async({ web, state, ok }) => {
    let s = await state()
    assert.deepEqual(group(s).map(p => p.manifest.id).sort(), ['language.auto', 'language.en-us', 'language.zh-cn', 'language.zh-tw'])
    assert.deepEqual([on(s), s.language.base], [['language.zh-cn'], 'zh-cn'])

    const table = async base => { const r = await fetch(`${web}/api/lang?base=${base}`); return [r.status, await r.text()] }
    const [code, english] = await table('en-us')
    assert.equal(code, 200)
    assert.equal((await table('xx'))[0], 404)
    page.use(lines(english), [])
    assert.deepEqual(['设置', '12 首', '内置原生 · 无需任何权限', '晴天', 'abc'].map(page.speakOne), ['Settings', '12 songs', 'Built in · No permissions', '晴天', 'abc'])
    assert.equal(page.near(), 'en-us')
    page.use(lines((await table('zh-tw'))[1]), [])
    assert.equal(page.speakOne('设置'), '設定')
    // Every name of an official plugin is translated.
    const known = new Map(lines(english))
    assert.deepEqual(s.plugins.filter(p => /[\u4e00-\u9fff]/.test(p.manifest.name) && !known.has(p.manifest.name) && p.manifest.group !== 'language').map(p => p.manifest.name), [])

    s = await ok('activate-plugin', { plugin_id: 'language.auto' })
    assert.equal(s.language.base, 'auto')
    // One at a time.
    s = await ok('activate-plugin', { plugin_id: 'language.en-us' })
    assert.deepEqual([on(s), s.language.base], [['language.en-us'], 'en-us'])
    s = await ok('activate-plugin', { plugin_id: 'language.zh-tw' })
    assert.deepEqual([on(s), s.language.base], [['language.zh-tw'], 'zh-tw'])
    // A preset is about the look and the features.
    for (const preset of s.presets) assert.equal((await ok('apply-preset', { preset_id: preset.id })).language.base, 'zh-tw', preset.id)
  })
  await run(async({ state, ok }) => {
    let s = await state()
    assert.deepEqual([on(s), s.language.base], [['language.zh-tw'], 'zh-tw'])
    s = await ok('create-user-plugin', { group_id: 'language', slug: 'mine', name: '我的语言' })
    const mine = s.plugins.find(p => p.manifest.id === own)
    assert.ok(mine, JSON.stringify(group(s).map(p => p.manifest.id)))
    const path = join(plugins, 'languages', 'mine.plugin.json')
    const file = JSON.parse(await readFile(path, 'utf8'))
    file.config = { base: 'en-us', strings: { 主页: 'Start', '{} 首': '{} tunes', 空: '' } }
    await ok('save-user-plugin', { relative_path: 'languages/mine.plugin.json', content: JSON.stringify(file) })
    s = await ok('activate-plugin', { plugin_id: own })
    assert.deepEqual([on(s), s.language.base], [[own], 'en-us'])
    // Texts left empty come from the base.
    assert.deepEqual(new Map(s.language.strings), new Map([['主页', 'Start'], ['{} 首', '{} tunes']]))
    page.use([['主页', 'Home'], ['设置', 'Settings'], ['{} 首', '{} songs']], s.language.strings)
    assert.deepEqual(['主页', '设置', '3 首'].map(page.speakOne), ['Start', 'Settings', '3 tunes'])
  })
  await run(async({ state, ok }) => {
    let s = await state()
    assert.deepEqual([on(s), s.language.strings.length], [[own], 2])
    // A file that cannot be read for a while costs nobody the choice.
    const path = join(plugins, 'languages', 'mine.plugin.json'), whole = await readFile(path, 'utf8')
    await writeFile(path, whole.slice(0, -9))
    s = await ok('reload-user-plugins')
    assert.deepEqual([on(s), s.language.base], [['language.zh-cn'], 'zh-cn'])
    await writeFile(path, whole)
    s = await ok('reload-user-plugins')
    assert.deepEqual(on(s), [own])
    s = await ok('remove-user-plugin', { plugin_id: own })
    assert.deepEqual([on(s), s.language.base], [['language.zh-cn'], 'zh-cn'])
    assert.deepEqual(s.language.strings, [])
  })
  console.log('language ok')
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
