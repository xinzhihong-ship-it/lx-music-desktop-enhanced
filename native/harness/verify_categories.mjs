// Groups of the user in the plugin centre, showing where a plugin lies, and copies of official
// plugins that were made by an older version.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins'), shown = join(root, 'shown.txt')
await mkdir(plugins)
const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_REVEAL_FILE: shown }
async function run(more, check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...env, ...more }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const post = async (path, body) => (await fetch(web + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const command = (cmd, args = {}) => post('/api/command', { cmd, ...args })
    const state = async () => (await fetch(web + '/api/snapshot')).json()
    const change = (op, args) => command('category', { action: { op, ...args } })
    const own = async () => (await state()).sidebar_groups.filter(g => g.own)
    const no = async (promise, why) => { const r = await promise; assert.equal(r.ok, false); assert.match(r.error, why) }
    const yes = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return r }
    const mcp = async args => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_plugin_categories', arguments: args } })).result.content[0].text)
    await check({ command, state, change, own, no, yes, mcp })
  } finally { child.kill(); await once(child, 'exit') }
}
let copy, made
try {
  await run({}, async ({ command, state, change, own, no, yes, mcp }) => {
    await yes(change('new', { name: ' 常用 ', plugins: ['theme.apple-light', 'not.there'] }))
    assert.deepEqual((await own()).map(g => [g.id, g.label, g.plugins, g.total_count]), [['my:1', '常用', ['theme.apple-light'], 1]])
    await no(change('new', { name: '常用' }), /已经有/)
    await no(change('new', { name: '主题与外观' }), /已经有/)
    await no(change('new', { name: '  ' }), /请填写/)
    await no(change('new', { name: '字'.repeat(25) }), /24/)
    await no(change('put', { id: 'my:9', plugin_id: 'theme.apple-light', on: true }), /不存在/)
    await yes(change('put', { id: 'my:1', plugin_id: 'lyrics.desktop-overlay', on: true }))
    await yes(change('put', { id: 'my:1', plugin_id: 'theme.apple-light', on: false }))
    // The plugin stands in both places.
    assert.equal((await state()).plugins.find(p => p.manifest.id === 'lyrics.desktop-overlay').manifest.group, 'lyrics')
    const told = await mcp({ op: 'new', name: 'AI', plugins: ['theme.apple-light'] })
    assert.deepEqual(told.categories.map(g => g.label), ['常用', 'AI'])
    await yes(change('rename', { id: 'my:2', name: '助手' }))
    // A plugin made in a group is in it.
    made = (await yes(command('create-user-plugin', { group_id: 'my:2', slug: 'mine', name: '我的' }))).snapshot.sidebar_groups.find(g => g.id === 'my:2').plugins.at(-1)
    assert.match(made, /mine/)
    // A plugin of the user is shown in the group of its kind, or in another one it was moved to.
    const where = async () => (await state()).sidebar_groups.filter(g => g.plugins.includes(made)).map(g => g.id)
    assert.deepEqual(await where(), ['integration', 'my:2'])
    const old = (await state()).sidebar_groups.find(g => g.id === 'lyrics')
    await yes(change('move', { plugin_id: made, to: 'lyrics' }))
    assert.deepEqual(await where(), ['lyrics', 'my:2'])
    const then = (await state()).sidebar_groups.find(g => g.id === "lyrics")
    assert.deepEqual([then.total_count, then.enabled_count], [old.total_count + 1, old.enabled_count + 1])
    assert.equal((await state()).plugins.find(p => p.manifest.id === made).manifest.group, 'integration', 'what it is stays')
    await yes(change('move', { plugin_id: made, to: '' })); assert.deepEqual(await where(), ['integration', 'my:2'])
    for (const to of ['source', 'my:1', 'nowhere']) await no(change('move', { plugin_id: made, to }), /不能移到/)
    await no(change('move', { plugin_id: 'lyrics.desktop-overlay', to: 'integration' }), /内置/)
    await no(change('move', { plugin_id: 'not.there', to: 'integration' }), /不存在/)
    assert.ok((await mcp({ op: 'move', plugin_id: made, to: 'library' })).groups.find(g => g.id === 'library').plugins.includes(made))
    console.log('groups')

    await yes(command('reveal-plugin', { plugin_id: made }))
    const place = await readFile(shown, 'utf8')
    assert.ok(place.startsWith(plugins) && existsSync(place), place)
    await yes(command('reveal-plugin', { plugin_id: 'lyrics.desktop-overlay' }))
    assert.equal(basename(await readFile(shown, 'utf8')).replace(/\.exe$/, ''), basename(exe).replace(/\.exe$/, ''))
    await no(command('reveal-plugin', { plugin_id: 'not.there' }), /不存在/)
    console.log('places')

    // A copy that is only opened is no change. A changed one is.
    const rel = (await yes(command('fork-plugin-for-edit', { plugin_id: 'lyrics.desktop-overlay' }))).message
    copy = join(plugins, rel)
    const lyric = async () => (await state()).plugins.find(p => p.manifest.id === 'lyrics.desktop-overlay')
    const now = (await lyric()).manifest.platforms
    assert.equal((await lyric()).is_overridden, false)
    const m = JSON.parse(await readFile(copy, 'utf8'))
    await writeFile(copy, JSON.stringify({ ...m, platforms: ['windows'], version: '0.0.1' }))
    await yes(command('reload-user-plugins'))
    assert.deepEqual((await lyric()).manifest.platforms, now)
    assert.ok(now.includes('macos'), now)
    assert.equal((await lyric()).is_overridden, false)
    await writeFile(copy, JSON.stringify({ ...m, name: '桌面歌词 2' }))
    await yes(command('reload-user-plugins'))
    assert.equal((await lyric()).is_overridden, true)
    assert.equal((await lyric()).manifest.name, '桌面歌词 2')
    console.log('older copies')
  })
  await run({ LX_DOCKER: '1' }, async ({ command, state, own, change, yes, no }) => {
    assert.ok((await state()).sidebar_groups.find(g => g.id === 'library').plugins.includes(made), 'it stays there')
    assert.deepEqual((await own()).map(g => [g.label, g.plugins]), [['常用', ['lyrics.desktop-overlay']], ['助手', ['theme.apple-light', made]]])
    await yes(change('remove', { id: 'my:1' }))
    assert.deepEqual((await own()).map(g => g.id), ['my:2'])
    // Nobody sits in front of that computer. The place is told instead.
    await no(command('reveal-plugin', { plugin_id: made }), /mine/)
    console.log('after a restart')
  })
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
}
