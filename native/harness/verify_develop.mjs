// An AI that has nothing but MCP makes plugins of every kind: it reads the guide, creates, edits, is told what is
// wrong, looks at the pages, presses, plays, and packs.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readFile, rm, stat, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const root = await mkdtemp(join(tmpdir(), 'lx-develop-'))
await mkdir(join(root, 'plugins'))
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
try {
  const web = String((await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0]).match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const rpc = async (method, params = {}) => (await fetch(web + '/mcp', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }) })).json()
  const raw = async (name, args = {}) => (await rpc('tools/call', { name, arguments: args })).result
  const mcp = async (name, args) => { const r = await raw(name, args); assert.ok(!r.isError, name + ': ' + r.content[0].text); return JSON.parse(r.content[0].text) }
  const refused = async (name, args, why) => { const r = await raw(name, args); assert.ok(r.isError, name); assert.match(r.content[0].text, why) }
  const dev = (op, args = {}) => mcp('lx_plugin_dev', { op, ...args })

  // ---- What it learns ----
  const hello = (await rpc('initialize')).result
  assert.match(hello.instructions, /lx_plugin_dev op=guide first/)
  assert.ok((await rpc('tools/list')).result.tools.some(t => t.name === 'lx_plugin_dev'))
  const guide = await dev('guide')
  assert.match(guide.guide, /怎样才算适配/); assert.ok(guide.sections.includes('脚本'))
  assert.match((await dev('guide', { section: '加页面' })).guide, /lx\.page\(\{/)
  assert.equal((await rpc('resources/read', { uri: 'lx://plugin-guide' })).result.contents[0].text, (await dev('guide', { section: 'all' })).guide)
  await refused('lx_plugin_dev', { op: 'guide', section: '没有的' }, /没有「没有的」/)

  // ---- Every kind of plugin, and every beginning ----
  const tools = (await rpc('tools/list')).result.tools, create = tools.find(t => t.name === 'lx_create_plugin').inputSchema.properties
  const kinds = create.group_id.enum.map(g => [g, '']).concat(create.starter.enum.filter(Boolean).map(s => ['integration', s]))
  for (const [group_id, starter] of kinds) {
    const slug = 'kind-' + (starter || group_id)
    await mcp('lx_create_plugin', { group_id, slug, name: slug, starter })
    const all = await mcp('lx_list_plugins'), id = JSON.stringify(all).match(new RegExp(`"(user\\.[a-z-]+\\.${slug})"`))?.[1]
    assert.ok(id, slug)
    const told = await dev('check', { plugin_id: id })
    // An engine waits until the user allows its program: an AI cannot do that for them.
    assert.deepEqual(told.problems, [], slug)
    assert.ok(told.advice.some(a => a.includes('author')), slug)
    if (group_id === 'audio-engine' || group_id === 'video-engine') assert.ok(told.advice.some(a => a.includes('允许')))
    await mcp('lx_market', { op: 'uninstall', id })
  }
  console.log(kinds.length, 'kinds of plugins')

  // ---- One from beginning to end ----
  const id = 'user.integration.shows', script = 'scripts/shows.js'
  const { created_path } = await mcp('lx_create_plugin', { group_id: 'integration', slug: 'shows', name: '节目', starter: 'shelf' })
  const read = await mcp('lx_read_plugin_source', { plugin_id: id })
  assert.equal(read.script_path, script); assert.equal(read.relative_path, created_path)
  // As somebody writes who takes this for Node.js.
  await mcp('lx_edit_plugin_source', { relative_path: script, content: `const http = require('http')\nlx.fetch('https://api.example.org/')` })
  let told = await dev('check', { plugin_id: id })
  assert.equal(told.ok, false); assert.match(told.problems.join(), /没有 require/); assert.match(told.advice.join(), /没有 api\.example\.org/)
  await mcp('lx_edit_plugin_source', { relative_path: script, content: read.script })
  await mcp('lx_edit_plugin_source', { relative_path: created_path, content: JSON.stringify({ ...JSON.parse(read.content), author: '小明', description: '看节目' }) })
  told = await dev('check', { plugin_id: id })
  assert.equal(told.ok, true, JSON.stringify(told)); assert.ok(!told.advice.some(a => /author|description/.test(a)))

  const { entries } = await dev('look', { plugin_id: id })
  assert.deepEqual(entries.map(e => [e.name, e.act.page]), [['节目', id + '/main']])
  let page = await dev('look', { plugin_id: id, page: 'main' })
  const tiles = p => p.blocks.find(b => b.kind === 'tiles')?.items || []
  assert.equal(tiles(page).length, 12)
  page = (await dev('press', { plugin_id: id, page: 'main', run: page.blocks.at(-1).controls[0].act.run })).page
  assert.equal(tiles(page).length, 24)
  page = (await dev('press', { plugin_id: id, page: 'main', run: page.blocks[0].controls[0].act.run, value: '节目 7' })).page
  assert.equal(tiles(page).length, 1)
  const to = tiles(page)[0].act, one = await dev('look', { page: to.page, args: to.args })
  assert.equal(one.blocks.find(b => b.kind === 'songs').songs.length, 24); assert.equal(one.blocks.at(-1).items.length, 14)
  await dev('play', { page: to.page, args: to.args, index: 2 })
  let state; for (let i = 0; i < 50 && state?.active_playlist.count !== 24; i++) { await sleep(100); state = await mcp('lx_get_state') }
  assert.equal(state.active_playlist.count, 24)
  await refused('lx_plugin_dev', { op: 'play', page: to.page, args: to.args, index: 99 }, /只有 24 首/)
  await refused('lx_plugin_dev', { op: 'look', page: to.page, args: { id: 'x' } }, /没有这个节目/)

  const target_path = join(root, 'shows.lxplugin')
  await mcp('lx_market', { op: 'pack', plugin_id: id, target_path })
  for (let i = 0; i < 50 && !(await stat(target_path).catch(() => 0)).size; i++) await sleep(100)
  assert.ok((await stat(target_path)).size < 20000)
  await mcp('lx_market', { op: 'uninstall', id })
  await refused('lx_plugin_dev', { op: 'check', plugin_id: id }, /没有插件/)

  // ---- The same for a person who has only the player ----
  const command = async (cmd, more = {}) => { const r = await (await fetch(web + '/api/command', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ cmd, ...more }) })).json(); assert.ok(r.ok, r.error); return r }
  const snapshot = async () => (await fetch(web + '/api/snapshot')).json(), check = async id => (await (await fetch(web + '/api/plugin-check?id=' + id)).json()).check
  const rel = (await command('create-user-plugin', { group_id: 'integration', slug: '', name: '我的', starter: 'page' })).message, own = 'user.integration.' + rel.match(/([^/]+)\.plugin/)[1]
  assert.match(own, /\.my-[a-z][a-z0-9]{7}$/, 'nobody else has this id')
  const folder = join(root, 'plugins', rel.replace('.plugin.json', ''))
  await mkdir(folder); await writeFile(join(folder, 'pic.png'), 'p')
  await sleep(600)
  let c = await check(own); assert.deepEqual([c.problems, c.files], [[], 3]); assert.ok(c.advice.some(a => /作者/.test(a)))
  const m = JSON.parse(await readFile(join(root, 'plugins', rel), 'utf8'))
  await command('save-user-plugin', { relative_path: rel, content: JSON.stringify({ ...m, author: '小明', description: '一页' }) }); await sleep(600)
  assert.deepEqual((await check(own)).advice, [])
  const pack = Buffer.from(await (await fetch(web + '/api/plugin-package?id=' + own)).arrayBuffer())
  assert.ok(pack.includes('/pic.png'), 'its own files go along')
  await command('remove-user-plugin', { plugin_id: own }); await assert.rejects(stat(join(folder, 'pic.png')))
  assert.equal((await (await fetch(web + '/api/upload-plugin?name=a.lxplugin', { method: 'POST', body: pack })).json()).ok, true)
  await command('market', { action: { op: 'confirm' } }); assert.equal(await readFile(join(folder, 'pic.png'), 'utf8'), 'p')
  // A whole program inside is said before it is installed.
  await writeFile(join(folder, 'engine.exe'), Buffer.concat([Buffer.from('MZ'), Buffer.alloc(6 << 20), Buffer.from('NODE_SEA_FUSE')]))
  c = await check(own); assert.ok(c.advice.some(a => /整套 Node\.js/.test(a)))
  const big = Buffer.from(await (await fetch(web + '/api/plugin-package?id=' + own)).arrayBuffer())
  await fetch(web + '/api/upload-plugin?name=b.lxplugin', { method: 'POST', body: big })
  assert.match((await snapshot()).market.waiting.notes.join(), /6\.0 MB，包括整套 Node\.js/)
  await command('market', { action: { op: 'cancel' } })
  console.log('a person with only the player')
  console.log('one plugin from the guide to its package')
} finally {
  child.kill(); if (child.exitCode === null) await once(child, 'exit')
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }).catch(() => {})
}
console.log('development verified')
