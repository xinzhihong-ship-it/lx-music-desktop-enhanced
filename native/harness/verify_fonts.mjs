// The font of the player: following the theme, one of the system, a font file as a plugin.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const sample = ['C:/Windows/Fonts/arial.ttf', '/System/Library/Fonts/Supplemental/Arial.ttf', '/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf'].find(existsSync)
if (!sample) { console.log('skipped: no font to try'); process.exit(0) }
const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)
async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const post = async (path, body) => (await fetch(web + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: Buffer.isBuffer(body) ? body : JSON.stringify(body) })).json()
    const font = action => post('/api/command', { cmd: 'font', action })
    const state = async () => (await fetch(web + '/api/snapshot')).json()
    const mcp = async args => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_fonts', arguments: args } })).result.content[0].text)
    await check({ web, post, font, state, mcp })
  } finally { child.kill(); await once(child, 'exit') }
}
try {
  let plain, id
  await run(async ({ web, post, font, state, mcp }) => {
    let s = await state()
    plain = s.theme.font_family
    assert.deepEqual([s.theme.font, s.appearance.fonts], ['', []])
    assert.equal(s.plugins.find(p => p.manifest.id === 'font.follow-theme').active, true)
    const all = await (await fetch(web + '/api/fonts')).json()
    assert.ok(all.length && all.every(f => f.family && f.name && !f.plugin), JSON.stringify(all.slice(0, 5)))
    assert.deepEqual((await mcp({ op: 'list', words: all[0].family.toUpperCase() })).fonts[0].family, all.find(f => (f.family + '\n' + f.name).toUpperCase().includes(all[0].family.toUpperCase())).family)

    // One of the system stands in front of those of the theme, in every theme.
    assert.equal((await font({ op: 'use', family: 'Some Font 9' })).ok, true)
    s = await state()
    assert.deepEqual([s.theme.font, s.theme.font_family], ['Some Font 9', `"Some Font 9", ${plain}`])
    assert.ok(s.appearance.light_theme.font_family.startsWith('"Some Font 9", ') && s.appearance.dark_theme.font_family.startsWith('"Some Font 9", '))
    assert.match((await font({ op: 'use', family: 'x"; } body { display: none' })).error, /无效/)
    console.log('system fonts')

    // A file becomes a plugin.
    const raw = await readFile(sample)
    const sent = await post('/api/upload-font?name=My%20Font.TTF', raw)
    assert.equal(sent.ok, true, sent.error)
    s = await state()
    const own = s.appearance.fonts[0]
    id = own.plugin
    assert.equal(s.theme.font, own.family)
    assert.equal(s.plugins.find(p => p.manifest.id === id).active, true)
    const served = await fetch(web + '/api/font?id=' + id)
    assert.ok(Buffer.from(await served.arrayBuffer()).equals(raw))
    assert.equal((await fetch(web + '/api/font?id=theme.apple-dark')).status, 404)
    // Again it is the same one, and only known kinds of files are taken.
    assert.equal((await font({ op: 'import', path: sample, apply: false })).ok, true)
    assert.equal((await state()).appearance.fonts.length, 1)
    // One file with every weight.
    const every = 'C:/Windows/Fonts/bahnschrift.ttf'
    if (existsSync(every)) {
      assert.equal((await font({ op: 'import', path: every, apply: false })).ok, true)
      assert.deepEqual((await state()).appearance.fonts.map(f => [f.family === 'Bahnschrift', f.variable]).sort(), [[false, false], [true, true]])
      // An older player gave it the name of the thinnest. Imported again it is the same plugin, and stays chosen.
      const { plugin } = (await state()).appearance.fonts.find(f => f.variable), file = join(root, 'plugins', (await state()).plugins.find(p => p.manifest.id === plugin).manifest.source_path)
      const old = JSON.parse(await readFile(file, 'utf8')); old.config.font_family = 'Bahnschrift Light'; delete old.config.font_variable
      await writeFile(file, JSON.stringify(old)); await post('/api/command', { cmd: 'reload-user-plugins' })
      assert.equal((await font({ op: 'use', family: 'Bahnschrift Light' })).ok, true)
      assert.equal((await font({ op: 'import', path: every, apply: false })).ok, true)
      let s = await state()
      assert.deepEqual([s.theme.font, s.appearance.fonts.length, s.appearance.fonts.find(f => f.variable)?.plugin], ['Bahnschrift', 2, plugin])
      assert.equal((await font({ op: 'use', family: own.family })).ok, true)
      await post('/api/command', { cmd: 'remove-user-plugin', plugin_id: plugin })
    }
    await writeFile(join(root, 'no.ttf'), 'not a font at all, only some text')
    assert.match((await font({ op: 'import', path: join(root, 'no.ttf') })).error, /不是可用的字体/)
    assert.match((await font({ op: 'import', path: join(root, 'no.exe') })).error, /\.ttf/)
    console.log('font files')
  })
  await run(async ({ post, font, state, mcp }) => {
    let s = await state()
    assert.equal(s.theme.font, s.appearance.fonts[0].family)
    await font({ op: 'use', family: 'Some Font 9' })
    // A preset is about looks and parts, not about letters.
    await post('/api/command', { cmd: 'apply-preset', preset_id: s.presets.at(-1).id })
    assert.equal((await state()).theme.font, 'Some Font 9')
    await font({ op: 'use', family: s.appearance.fonts[0].family })
    // Without its file the theme decides again.
    assert.equal((await post('/api/command', { cmd: 'remove-user-plugin', plugin_id: id })).ok, true)
    s = await state()
    assert.deepEqual([s.theme.font, s.appearance.fonts.length], ['', 0])
    assert.deepEqual(await readdir(join(plugins, 'fonts')), [])
    assert.equal((await mcp({ op: 'status' })).font, '')
    console.log('after a restart')
  })
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
}
