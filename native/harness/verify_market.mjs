// Plugins from a market, a file and an address, end to end: what is shown, what is refused, updates, packing, removing.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import zlib from 'node:zlib'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)

function zip(files) {
  const all = [], list = []
  let at = 0
  for (const [name, text] of Object.entries(files)) {
    const data = Buffer.from(text), packed = zlib.deflateRawSync(data), n = Buffer.from(name), common = Buffer.alloc(26)
    common.writeUInt16LE(20, 0); common.writeUInt16LE(8, 4); common.writeUInt32LE(zlib.crc32?.(data) ?? 0, 10)
    common.writeUInt32LE(packed.length, 14); common.writeUInt32LE(data.length, 18); common.writeUInt16LE(n.length, 22)
    const head = Buffer.concat([Buffer.from('PK\x03\x04', 'latin1'), common, n, packed]), place = Buffer.alloc(14)
    place.writeUInt32LE(at, 10)
    list.push(Buffer.concat([Buffer.from('PK\x01\x02\x14\x00', 'latin1'), common, place, n]))
    all.push(head); at += head.length
  }
  const l = Buffer.concat(list), end = Buffer.alloc(22)
  end.write('PK\x05\x06', 'latin1'); end.writeUInt16LE(list.length, 8); end.writeUInt16LE(list.length, 10); end.writeUInt32LE(l.length, 12); end.writeUInt32LE(at, 16)
  return Buffer.concat([...all, l, end])
}
const plugin = (slug, version, { hosts = ['a.example'], ...more } = {}) => ({
  [`scripts/${slug}.plugin.json`]: JSON.stringify({ id: `user.integration.${slug}`, name: `市场 ${slug}`, version, group: 'integration', runtime: 'sandboxed-script', author: '测试', description: '说明', provides: ['player.script'],
    permissions: [{ kind: 'net-domains', scope: hosts }], platforms: ['windows', 'web'], editable: true, config: { script_file: `scripts/${slug}.js` }, ...more }),
  [`scripts/${slug}.js`]: `console.log('${slug} ${version}')`,
})
const theme = (id, name, accent) => ({ id, name, version: '1.0.0', group: 'theme', runtime: 'declarative-file', author: 'x', description: '主题', provides: ['ui.theme'], permissions: [{ kind: 'pure' }], platforms: ['web'], editable: true, config: { accent } })
const SOURCE = name => `/*\n * @name ${name}\n * @version 1.0.0\n */\nglobalThis.lx.send('inited', { sources: { wy: { name: 'wy', type: 'music', actions: ['musicUrl'], qualitys: ['128k'] } } })\n`
const packed = {
  'one-1.lxplugin': zip({ ...plugin('one', '1.0.0'), 'one/pic.svg': '<svg/>', 'readme.md': 'x', 'one/tool.bin': 'any kind of file' }),
  'one-2.lxplugin': zip(plugin('one', '1.1.0', { hosts: ['a.example', 'b.example'] })),
  'two.lxplugin': zip(plugin('two', '1.0.0')),
  'source.lxplugin': zip({ 'sources/gift.plugin.json': JSON.stringify({ ...theme('user.source.gift', '市场音源', '#fff'), group: 'source', runtime: 'sandboxed-script', provides: ['media.source.lx'], permissions: [{ kind: 'net-domains', scope: ['a.example'] }], config: { script_file: 'sources/gift.js' } }), 'sources/gift.js': SOURCE('市场音源') }),
  ...Object.fromEntries([['calm', '1.0.0'], ['calm', '1.2.0'], ['calm', '1.3.0'], ['eager', '1.0.0'], ['eager', '2.0.0', { hosts: ['a.example', 'c.example'] }]].map(([slug, version, more]) => [`${slug}-${version}`, zip(plugin(slug, version, more))])),
  'wide.lxplugin': zip(plugin('wide', '1.0.0', { hosts: ['*'] })),
}
const entry = (slug, version, file, more = {}) => ({ id: `user.integration.${slug}`, name: `市场 ${slug}`, version, author: '测试', description: '说明', group: 'integration', file, sha256: createHash('sha256').update(packed[file]).digest('hex'), size: packed[file].length, hosts: ['a.example'], ...more })
let index, slow = 0
const asked = []
const server = http.createServer(async(q, r) => {
  asked.push(q.url)
  const name = decodeURIComponent(q.url.slice(3))
  if (slow) await sleep(slow)
  const body = name === 'index.json' ? JSON.stringify(index) : name === 'page' ? '<html>' : packed[name]
  if (!body) { r.statusCode = 404; return r.end() }
  r.end(body)
})
server.listen(0, '127.0.0.1'); await once(server, 'listening')
const site = `http://127.0.0.1:${server.address().port}/m`
index = { format: 1, name: '测试市场', submit: 'https://example.com/upload', plugins: [entry('one', '1.0.0', 'one-1.lxplugin'), entry('two', '1.0.0', 'two.lxplugin', { sha256: 'ab'.repeat(32) }), entry('wide', '1.0.0', 'wide.lxplugin'), entry('future', '1.0.0', 'two.lxplugin', { player: '99.0' }), entry('other', '1.0.0', 'two.lxplugin'), { ...entry('two', '3', 'two.lxplugin'), id: 'integration.car' }] }

let child, web
const start = async(more = {}) => {
  child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1', ...more }, windowsHide: true })
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
}
const stop = async() => { child.kill(); if (child.exitCode === null && child.signalCode === null) await once(child, 'exit') }
const state = async() => (await fetch(web + '/api/snapshot')).json()
const command = async(cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
const market = (op, args = {}) => command('market', { action: { op, ...args } })
const ok = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return r }
const fails = async(promise, text) => { const r = await promise; assert.equal(r.ok, false); assert.match(r.error, text) }
const until = async(what, test) => { let s; for (let i = 0; i < 100; i++) { s = await state(); if (test(s)) return s; await sleep(100) } assert.fail(`${what}: ${s.status_message} ${JSON.stringify(s.market)}`) }
const upload = async(name, data) => (await fetch(`${web}/api/upload-plugin?name=${encodeURIComponent(name)}`, { method: 'POST', body: data })).json()
const find = (s, slug) => s.plugins.find(p => p.manifest.id === `user.integration.${slug}`)
const item = (s, slug) => s.market.items.find(p => p.id === `user.integration.${slug}`)
const get = async slug => { await ok(market('install', { id: `user.integration.${slug}` })); return until('the package of ' + slug, s => !s.market.busy) }

try {
  await start()
  assert.equal((await state()).market.state, '', 'nothing is asked before somebody opens the market')
  await fails(market('address', { url: 'http://example.com/index.json' }), /https/)
  await ok(market('address', { url: site + '/index.json' }))
  let s = await until('the index', s => s.market.state === 'ready')
  assert.deepEqual([s.market.name, s.market.submit, s.market.items.length], ['测试市场', 'https://example.com/upload', 5], 'a plugin named like one of the player is left out')
  const before = asked.length
  await ok(market('refresh', { quiet: true })); await sleep(300)
  assert.equal(asked.length, before, 'a fresh list is not asked for again')

  // Seen first, installed after a yes.
  s = await get('one')
  assert.equal(s.market.local_stats, true)
  assert.deepEqual([item(s,'one').downloads, item(s,'one').downloads_7d], [1, 1])
  assert.deepEqual([s.market.waiting.checked, s.market.waiting.plugins[0].hosts, find(s, 'one')], [true, ['a.example'], undefined])
  assert.ok(!existsSync(join(plugins, 'scripts/one.js')))
  await ok(market('cancel'))
  await fails(market('confirm'), /没有等待/)
  // The same by an AI: nothing is installed before the user agreed.
  const mcp = async args => { const r = (await (await fetch(web + '/mcp', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_market', arguments: args } }) })).json()); return JSON.stringify(r) }
  assert.match(await mcp({}), /user\.integration\.two/)
  await mcp({ op: 'install', id: 'user.integration.one' }); await until('the package for the AI', s => s.market.waiting)
  assert.match(await mcp({ op: 'confirm' }), /user_agreed/); assert.ok(!existsSync(join(plugins, 'scripts/one.js')))
  await mcp({ op: 'cancel' }); assert.equal((await state()).market.waiting, null)
  await get('one'); await ok(market('confirm'))
  s = await until('the script', s => s.scripts.some(x => x.id.endsWith('.one') && x.log.join().includes('one 1.0.0')))
  assert.ok(find(s, 'one').enabled && existsSync(join(plugins, 'one/pic.svg')) && existsSync(join(plugins, 'one/tool.bin')) && !existsSync(join(plugins, 'readme.md')))
  assert.equal(item(s, 'one').installed, '1.0.0')
  assert.equal(item(s,'one').downloads, 3, 'one per verified download, not per confirmation')

  // What does not fit is refused with a reason.
  s = await get('two'); assert.equal(s.market.waiting, null); assert.match(s.status_message, /登记的不一致/)
  assert.equal(item(s,'two').downloads, null, 'rejected packages do not count')
  s = await get('other'); assert.equal(s.market.waiting, null); assert.match(s.status_message, /登记的不一致/)
  // Every server at once is allowed, and said.
  s = await get('wide'); assert.deepEqual(s.market.waiting.plugins[0].hosts, ['*']); await ok(market('cancel'))
  await fails(market('install', { id: 'user.integration.future' }), /99\.0/)
  await fails(market('install', { id: 'none' }), /没有这个插件/)

  // An update shows what is new about it and keeps the choice of the user.
  index.plugins[0] = entry('one', '1.1.0', 'one-2.lxplugin', { downloads: 500, downloads_7d: 37 })
  await ok(market('refresh'))
  s = await until('the update', s => s.market.updates === 1)
  assert.ok(item(s, 'one').update)
  assert.deepEqual([s.market.local_stats, item(s,'one').downloads, item(s,'one').downloads_7d, item(s,'wide').downloads], [false,500,37,null], 'do not fill missing market statistics with local counts')
  s = await get('one')
  assert.deepEqual([s.market.waiting.plugins[0].replaces, s.market.waiting.plugins[0].new_hosts], ['1.0.0', ['b.example']])
  await ok(market('confirm'))
  s = await until('the new script', s => s.scripts.some(x => x.log.join().includes('one 1.1.0')))
  assert.ok(find(s, 'one').enabled && s.market.updates === 0 && !existsSync(join(plugins, 'one/pic.svg')))
  assert.equal(item(s,'one').downloads, 500)
  delete index.plugins[0].downloads; delete index.plugins[0].downloads_7d
  await ok(market('refresh'))
  s = await until('back to verified local download counts', s => s.market.local_stats && s.market.state === 'ready')
  assert.equal(item(s,'one').downloads, 4)
  console.log('verified market downloads counted once, local and published counts separated')

  // Given up while it comes.
  slow = 600
  await ok(market('install', { id: 'user.integration.one' })); await ok(market('cancel')); await sleep(900)
  assert.deepEqual([(await state()).market.waiting, (await state()).market.busy], [null, ''])
  slow = 0

  // From an address, and from a file.
  await ok(market('import', { url: site + '/two.lxplugin' }))
  s = await until('the address', s => s.market.waiting)
  assert.equal(s.market.waiting.checked, false)
  await ok(market('confirm')); assert.ok(find(await state(), 'two').enabled)
  await ok(market('import', { url: site + '/page' }))
  await until('a web page', s => /网页/.test(s.status_message))
  await fails(market('import', { url: 'http://example.com/a.lxplugin' }), /https/)
  assert.equal((await upload('t.json', JSON.stringify(theme('user.theme.gift', '礼物', '#123456')))).ok, true)
  s = await state(); assert.ok(s.market.waiting.plugins[0].chosen_later)
  await ok(market('confirm')); s = await state()
  assert.ok(s.plugins.some(p => p.manifest.id === 'user.theme.gift' && !p.active), 'a theme waits until it is chosen')
  for (const [name, data, why] of [['a.txt', 'hello', /不是插件包/], ['a.json', JSON.stringify({ ...theme('user.x', 'x', '#fff'), config: { script_file: 'scripts/x.js' } }), /还要用到/], ['a.lxplugin', zip({ '../../evil.js': 'x' }), /损坏/], ['a.lxplugin', zip({ 'overrides/theme-apple-dark.plugin.json': JSON.stringify(theme('theme.apple-dark', 'x', '#fff')) }), /内置插件/], ['a.lxplugin', zip({ ...plugin('three', '1'), 'scripts/one.js': 'stolen' }), /会覆盖/]]) await fails(upload(name, data), why)

  // Packed, removed, and back from the package.
  const r = await fetch(web + '/api/plugin-package?id=user.integration.one')
  assert.match(r.headers.get('content-disposition'), /one-1\.1\.0\.lxplugin/)
  const pack = Buffer.from(await r.arrayBuffer())
  assert.equal((await fetch(web + '/api/plugin-package?id=integration.car')).status, 400)
  await ok(command('remove-user-plugin', { plugin_id: 'user.integration.one' }))
  assert.ok(!existsSync(join(plugins, 'scripts/one.js')) && (await readdir(join(plugins, '.removed'))).length > 2)
  await ok(upload('again.lxplugin', pack)); await ok(market('confirm'))
  assert.match(await readFile(join(plugins, 'scripts/one.js'), 'utf8'), /1\.1\.0/)
  await ok(market('pack', { plugin_id: 'user.integration.two', target_path: join(root, 'two.lxplugin') }))
  assert.ok((await readFile(join(root, 'two.lxplugin'))).length > 200)

  // Sources are plugins like all others: from the market, as a script, packed, removed and back.
  index.plugins.push({ ...entry('gift', '1.0.0', 'source.lxplugin'), id: 'user.source.gift', group: 'source' })
  await ok(market('refresh')); await until('the source in the list', s => s.market.items.some(p => p.id === 'user.source.gift' && p.kind === '音源'))
  await ok(market('install', { id: 'user.source.gift' }))
  s = await until('the source', s => s.market.waiting)
  assert.deepEqual(s.market.waiting.plugins[0].hosts, ['*'], 'a source may ask everybody, whatever it says')
  await ok(market('confirm'))
  await until('the source runs', s => s.sources.scripts.some(x => x.name === '市场音源' && x.enabled && x.platforms.length === 1) && s.playback.active_lx_source === 'user.source.gift')
  await ok(upload('mine.js', SOURCE('我的源')))
  s = await until('the second source', s => s.sources.scripts.length === 2)
  assert.equal(s.market.waiting, null)
  const mine = s.sources.scripts.find(x => x.name === '我的源').id
  const own = await fetch(web + '/api/plugin-package?id=' + mine)
  assert.equal(own.status, 200)
  const gift = Buffer.from(await own.arrayBuffer())
  await ok(command('remove-user-plugin', { plugin_id: mine }))
  await ok(upload('mine.lxplugin', gift)); await ok(market('confirm'))
  await until('the packed source', s => s.sources.scripts.some(x => x.name === '我的源' && x.enabled))

  // New versions: found on request, installed together. One that wants more is asked about.
  const offer = (...all) => { index.plugins = all.map(([slug, version]) => entry(slug, version, `${slug}-${version}`)) }
  offer(['calm', '1.0.0'], ['eager', '1.0.0'])
  await ok(market('check')); await until('nothing new', s => /都是最新/.test(s.status_message))
  for (const slug of ['calm', 'eager']) { await get(slug); await ok(market('confirm')) }
  assert.match((await ok(market('update-all'))).message, /都是最新/)
  offer(['calm', '1.2.0'], ['eager', '2.0.0'])
  await ok(market('check')); s = await until('both are new', s => s.market.updates === 2 && /「市场 calm」「市场 eager」有新版本/.test(s.status_message))
  const offered = s => s.jobs.filter(j => j.id === 'plugins').map(j => [j.state, j.title])
  assert.deepEqual(offered(s), [['ask', '2 个插件有新版本']], 'the user is asked')
  await ok(market('later')); assert.deepEqual(offered(await state()), [], 'and not again about the same ones')
  await stop(); await start({ LX_UPDATE_SOON: '1' }); s = await until('the list after the start', s => s.market.updates === 2); assert.deepEqual(offered(s), [], 'nor after another start')
  await ok(market('update-all'))
  s = await until('the question', s => s.market.waiting)
  assert.deepEqual([find(s, 'calm').manifest.version, find(s, 'eager').manifest.version, s.market.waiting.plugins[0].new_hosts, s.market.updating], ['1.2.0', '1.0.0', ['c.example'], 1])
  await ok(market('cancel')); s = await until('the end', s => !s.market.updating && /已更新「市场 calm」$/.test(s.status_message))
  assert.equal(s.market.updates, 1, 'the one that was refused stays as it was')
  // By itself after the start, but never one that wants more.
  await ok(command('options', { action: { op: 'set', settings: { plugin_update: 'auto' } } }))
  offer(['calm', '1.3.0'], ['eager', '2.0.0'])
  await sleep(1500); await stop(); await start({ LX_UPDATE_SOON: '1' })
  s = await until('new versions by themselves', s => find(s, 'calm').manifest.version === '1.3.0' && !s.market.updating)
  assert.equal(item(s, 'calm').downloads, 3, 'install, manual update and automatic update across restart')
  assert.ok(find(s, 'eager').manifest.version === '1.0.0' && !s.market.waiting && s.market.updates === 1)
  assert.match(s.status_message, /已更新「市场 calm」；「市场 eager」的新版本要更多权限/)
  await ok(command('options', { action: { op: 'set', settings: { plugin_update: 'off' } } }))
  await sleep(1500); await stop(); const quiet = asked.length; await start({ LX_UPDATE_SOON: '1' }); await state(); await sleep(1200); await state(); await sleep(300)
  assert.equal(asked.length, quiet, 'nothing is asked when it is off')

  // Off: no network. Files still work. All of it is there after the next start.
  await ok(command('toggle-plugin', { plugin_id: 'integration.plugin-market' }))
  await fails(market('refresh'), /已停用/)
  await stop(); await start()
  s = await state()
  assert.ok(find(s, 'one').enabled && find(s, 'two').enabled && s.market.address === site + '/index.json' && !s.plugins.find(p => p.manifest.id === 'integration.plugin-market').enabled)
  console.log('market ok')
} finally {
  await stop(); server.close()
  await rm(root, { recursive: true, force: true, maxRetries: 5 }).catch(() => {})
}
