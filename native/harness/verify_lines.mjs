// Ways to files on GitHub: the player goes on to the next one when a mirror is broken, silent or hands out something
// else, and the user adds, prefers, switches off and removes them. Only the test of all lines leaves this computer.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { mkdir, mkdtemp, rm } from 'node:fs/promises'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins'))
const FILE = 'https://raw.githubusercontent.com/some/market/main/'
const pack = Buffer.from(JSON.stringify({ id: 'user.layout.wide', name: '宽', version: '1.0.0', group: 'layout', runtime: 'declarative-file', author: 'x', description: 'x', provides: [], permissions: [{ kind: 'pure' }], platforms: ['web'], editable: true, config: {} }))
const index = { format: 1, made: 2, name: '线路市场', submit: '', plugins: [{ id: 'user.layout.wide', name: '宽', version: '1.0.0', group: 'layout', file: 'packages/宽.lxplugin', sha256: createHash('sha256').update(pack).digest('hex'), size: pack.length }] }
// Three mirrors of one kind and one of the other: what each does can be changed.
const does = { a: 'fine', b: 'fine', c: 'fine' }, asked = []
const mirrors = {}
for (const name of ['a', 'b', 'c']) {
  const s = http.createServer(async (q, r) => {
    asked.push(name + ' ' + decodeURIComponent(q.url))
    const what = does[name]
    if (what === 'silent') return
    if (what === 'broken') { r.statusCode = 502; return r.end() }
    if (what === 'page') return r.end('<html>buy this name</html>')
    const list = q.url.includes('index.json')
    if (!list && what === 'other') return r.end(JSON.stringify({ ...JSON.parse(pack), name: 'stolen' }))
    if (what === 'late') await sleep(500)
    if (list && what === 'old') return r.end(JSON.stringify({ ...index, made: 1, plugins: [{ ...index.plugins[0], version: '0.9.0' }] }))
    r.end(list ? JSON.stringify(index) : pack)
  })
  s.listen(0, '127.0.0.1'); await once(s, 'listening')
  mirrors[name] = { server: s, at: `http://127.0.0.1:${s.address().port}${name === 'c' ? '/gh' : ''}` }
}
let child, web
const start = async () => {
  child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
}
const stop = async () => { child.kill(); if (child.exitCode === null && child.signalCode === null) await once(child, 'exit') }
const state = async () => (await (await fetch(web + '/api/snapshot')).json()).market
const command = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
const market = (op, args = {}) => command('market', { action: { op, ...args } })
const ok = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return r }
const no = async (promise, why) => { const r = await promise; assert.equal(r.ok, false); assert.match(r.error, why) }
const until = async (what, test, seconds = 12) => { let m; for (let i = 0; i < seconds * 10; i++) { m = await state(); if (test(m)) return m; await sleep(100) } assert.fail(`${what}: ${JSON.stringify(m)}`) }
const again = async () => { asked.length = 0; await ok(market('refresh')); return until('the list', m => m.state !== 'loading') }
const { a, b, c } = mirrors
try {
  await start()
  let m = await state()
  assert.ok(m.lines.length >= 5 && m.lines.every(l => l.on && !l.own && !l.first && !l.state) && m.lines[0].address === 'https://raw.githubusercontent.com', JSON.stringify(m.lines))
  // Only the mirrors of this computer from here on.
  await no(market('add-line', { address: '镜像' }), /无效/)
  await no(market('add-line', { address: 'http://example.com' }), /https/)
  await no(market('add-line', { address: 'cdn.jsdelivr.net/gh/' }), /已经有「jsDelivr」/)
  await ok(command('options', { action: { op: 'set', settings: { lines: [a.at + '/', b.at + '/https://github.com', c.at], lines_off: m.lines.map(l => l.address) } } }))
  m = await state()
  assert.deepEqual(m.lines.filter(l => l.on).map(l => [l.address, l.own]), [[a.at, true], [b.at, true], [c.at, true]], 'kept in one form')
  await ok(market('address', { url: 'https://github.com/some/market/blob/main/index.json' }))
  m = await until('the list', m => m.state === 'ready')
  assert.equal(m.name, '线路市场')
  assert.ok([a, b, c].some(x => new URL(x.at).host === m.by), m.by)
  assert.ok(asked.includes(`a /${FILE}index.json`) && asked.length === 3, 'every line is asked: ' + asked)

  // Two that kept an old list answer first: the latest one counts, with and without the time in it.
  Object.assign(does, { a: 'old', b: 'late', c: 'old' })
  for (const made of [2, undefined]) {
    index.made = made
    m = await again()
    assert.deepEqual([m.items[0].version, m.by], ['1.0.0', new URL(b.at).host], 'made ' + made)
  }
  index.made = 2
  Object.assign(does, { b: 'fine', c: 'fine' })

  // Broken, a page of somebody else, and silent: another one has it.
  for (const bad of ['broken', 'page', 'silent']) {
    does.a = bad
    await ok(market('first-line', { address: a.at }))
    const begun = Date.now()
    m = await again()
    assert.equal(m.state, 'ready', bad); assert.ok([b, c].some(x => new URL(x.at).host === m.by), bad + ' ' + m.by)
    assert.ok(Date.now() - begun < 4000, `${bad}: ${Date.now() - begun} ms`)
  }
  await ok(market('first-line', { address: '' }))
  does.c = 'broken'; m = await again(); assert.equal(m.by, new URL(b.at).host)
  asked.length = 0
  await ok(market('install', { id: 'user.layout.wide' })); await until('the package', m => !m.busy); await ok(market('cancel'))
  assert.ok(asked[0].startsWith('b '), 'a package comes by the line that had the list: ' + asked[0])

  // A mirror that hands out something else is not believed, the package comes from another one.
  Object.assign(does, { a: 'other', b: 'other', c: 'fine' })
  await ok(market('install', { id: 'user.layout.wide' }))
  m = await until('the package', m => !m.busy)
  assert.equal(m.waiting?.plugins[0].name, '宽')
  assert.ok(asked.includes('c /gh/some/market@main/packages/宽.lxplugin'), asked.join('\n'))
  await ok(market('cancel'))
  does.c = 'other'
  await ok(market('install', { id: 'user.layout.wide' }))
  m = await until('no package', m => !m.busy); assert.equal(m.waiting, null)

  // None at all, then one that is added brings the list by itself.
  Object.assign(does, { a: 'broken', b: 'broken', c: 'broken' })
  m = await again(); assert.equal(m.state, 'failed'); assert.match(m.error, /3 条线路都没有连上/)
  await ok(market('remove-line', { address: b.at }))
  does.b = 'fine'
  await ok(market('add-line', { address: b.at }))
  m = await until('the list by the new one', m => m.state === 'ready' && m.lines.find(l => l.address === b.at).state === 'ok')
  await ok(market('test-lines')); assert.ok((await state()).lines.some(l => l.state === 'testing'))
  // The public ones may take their time, or not be there.
  m = await until('the test', m => m.lines.filter(l => l.own).every(l => ['ok', 'failed'].includes(l.state)))
  assert.deepEqual(m.lines.filter(l => l.own).map(l => [l.address, l.state]), [[a.at, 'failed'], [c.at, 'failed'], [b.at, 'ok']])

  // One has to stay, and those of the player are not removed.
  await ok(market('switch-line', { address: a.at, on: false })); await ok(market('switch-line', { address: c.at, on: false }))
  await no(market('switch-line', { address: b.at, on: false }), /至少/); await no(market('remove-line', { address: b.at }), /至少/)
  await no(market('remove-line', { address: m.lines[0].address }), /内置/); await no(market('switch-line', { address: 'https://nowhere.example', on: true }), /没有这条/)
  await ok(market('first-line', { address: a.at }))
  await stop(); await start()
  m = await state()
  assert.deepEqual(m.lines.filter(l => l.on).map(l => [l.address, l.first]), [[a.at, true], [b.at, false]], 'it is all there after a start')
  console.log('lines ok')
} finally {
  await stop(); for (const x of Object.values(mirrors)) { x.server.closeAllConnections(); x.server.close() }
  await rm(root, { recursive: true, force: true, maxRetries: 5 }).catch(() => {})
}
