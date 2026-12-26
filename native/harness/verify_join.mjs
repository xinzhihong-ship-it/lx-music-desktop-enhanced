// Joining by a code to scan: the picture is read, a link asks first, and two players that do not know an address of each
// other sync over the internet. Without a connection to a relay that last part says so and is left out.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { crc32, deflateSync } from 'node:zlib'

const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const root = await mkdtemp(join(tmpdir(), 'lx-join-'))
const all = []
async function open(name) {
  const home = join(root, name), plugins = join(home, 'plugins')
  await mkdir(plugins, { recursive: true })
  const env = { ...process.env, LX_NATIVE_DATA_DIR: home, APPDATA: home, LOCALAPPDATA: home, LX_NULL_AUDIO: '1' }
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env, windowsHide: true })
  all.push(child)
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(base + '/api/snapshot')).json()
  const send = async (cmd, args = {}) => (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const command = async (cmd, args) => { const r = await send(cmd, args); assert.equal(r.ok, true, `${cmd}: ${r.error}`); return r.snapshot }
  const until = async (what, test, seconds = 20) => {
    let s
    for (let i = 0; i < seconds * 10; i++) { s = await state(); if (test(s)) return s; await sleep(100) }
    assert.fail(`${name}, ${what}: ${JSON.stringify({ ...s.sync, qr: undefined, invite: undefined })}`)
  }
  const read = async picture => { const r = await fetch(base + '/api/read-code', { method: 'POST', body: picture }); return { ok: r.ok, text: await r.text() } }
  const mcp = async args => (await (await fetch(base + '/mcp', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_sync', arguments: args } }) })).json())
  return { name, state, send, command, until, read, mcp, sync: (op, args = {}) => command('sync', { action: { op, ...args } }), kill: () => child.kill() }
}
/** A photo of the code: grey, larger, with something around it. */
function png(rows, one = 5) {
  const code = rows.split(' '), side = (code.length + 14) * one
  const raw = Buffer.concat(Array.from({ length: side }, (_, y) => Buffer.from([0, ...Array.from({ length: side }, (_, x) => {
    const [cx, cy] = [Math.floor(x / one) - 7, Math.floor(y / one) - 7]
    return cx < -4 || cy < -4 || cx >= code.length + 4 || cy >= code.length + 4 ? 90 : code[cy]?.[cx] === '1' ? 30 : 225
  })])))
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]), out = Buffer.alloc(body.length + 8)
    out.writeUInt32BE(data.length); body.copy(out, 4); out.writeUInt32BE(crc32(body), body.length + 4)
    return out
  }
  const head = Buffer.alloc(13); head.writeUInt32BE(side); head.writeUInt32BE(side, 4); head[8] = 8
  return Buffer.concat([Buffer.from('89504e470d0a1a0a', 'hex'), chunk('IHDR', head), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))])
}
const port = await new Promise(done => { const s = createServer().listen(0, () => { const { port } = s.address(); s.close(() => done(port)) }) })
const lists = s => s.playlists.map(l => l.name)

try {
  const [a, b] = await Promise.all([open('a'), open('b')])
  await a.command('create-playlist', { name: '从甲来' })
  let s = await a.state()
  assert.deepEqual([s.sync.invite, s.sync.qr, s.sync.remote], ['', '', false], 'nothing before the user wants it')
  await a.sync('serve', { enabled: true, port, remote: false })
  s = await a.until('serves', s => s.sync.running && s.sync.qr)
  assert.ok(s.sync.invite.startsWith('lxmusic://sync/join?') && s.sync.far === '' && !/[?&][ir]=/.test(s.sync.invite))
  assert.ok(s.sync.qr.split(' ').every((r, _, all) => r.length === all.length && /^[01]+$/.test(r)))

  // The picture says what the link says, on the other device too.
  assert.deepEqual(await b.read(png(s.sync.qr)), { ok: true, text: s.sync.invite })
  assert.deepEqual(await b.read(png('1'.repeat(25) + ' 1'.repeat(24))), { ok: true, text: '' })
  assert.equal((await b.read(Buffer.from('no picture'))).ok, false)
  console.log('codes are read: ok')

  // A link from outside waits for the user, and an assistant cannot answer it.
  s = await b.command('open-link', { link: s.sync.invite })
  assert.ok(s.sync.asked?.device && !s.sync.asked.replaces && s.sync.role === 'off')
  assert.match(JSON.stringify(await b.mcp({ op: 'join', accept: true })), /确认/)
  assert.ok(!JSON.stringify(await b.mcp({ op: 'status' })).includes('"qr'))
  s = await b.sync('join', { accept: false })
  assert.deepEqual([s.sync.asked, s.sync.role], [null, 'off'])
  assert.equal((await b.send('sync', { action: { op: 'join', accept: true } })).ok, false)
  assert.equal((await b.send('open-link', { link: 'lxmusic://sync/join?s=x' })).ok, false)
  // In the same network the address is enough. This computer has one unless it is offline.
  const near = (await a.state()).sync
  if (near.addresses.length) {
    await b.command('open-link', { link: near.invite })
    await b.sync('join', { accept: true })
    s = await b.until('near', s => s.sync.running && s.sync.way === 'near' && lists(s).includes('从甲来'))
    assert.ok((await a.state()).sync.code !== near.code, 'a code lets one device in')
    assert.ok(!s.sync.host.includes('c='), 'the code is not kept')
    await b.sync('disconnect')
    console.log('same network by link: ok')
  }

  // Another network: no address is known, only the key and the relay.
  await a.sync('remote', { enabled: true })
  assert.equal((await a.send('sync', { action: { op: 'remote', enabled: true, relay: 'nonsense' } })).ok, false)
  s = await a.until('answers about other networks', s => !['', 'starting'].includes(s.sync.far), 45)
  if (s.sync.far !== 'on') {
    console.log('OTHER NETWORKS NOT CHECKED, no relay answers:', s.sync.far)
  } else {
    const c = await open('c')
    const far = s.sync.invite.replace(/([?&])a=[^&]*&?/, '$1')
    assert.ok(/[?&]i=[^&]{40,}/.test(far) && /[?&]r=/.test(far) && !/[?&]a=/.test(far))
    assert.deepEqual(await c.read(png(s.sync.qr)), { ok: true, text: s.sync.invite })
    await c.sync('connect', { host: far })
    s = await c.until('far', s => s.sync.running && !s.sync.message && lists(s).includes('从甲来'), 45)
    s = await c.until('knows the way', s => ['direct', 'relay'].includes(s.sync.way), 10)
    console.log('other network, connected', s.sync.way)
    await c.command('create-playlist', { name: '从丙来' })
    await a.until('the way back', s => lists(s).includes('从丙来'))
    // It finds the way again without a new code.
    await c.sync('disconnect')
    await a.command('create-playlist', { name: '后来的' })
    await c.sync('connect', { host: (await c.state()).sync.host })
    await c.until('again', s => s.sync.running && lists(s).includes('后来的'), 45)
    // Switched off there it ends, and nobody else gets in.
    await a.sync('remote', { enabled: false })
    await c.until('ended', s => !s.sync.running && s.sync.message, 40)
    s = await a.state()
    assert.ok(s.sync.running && s.sync.far === '' && !/[?&]i=/.test(s.sync.invite))
    console.log('other network, back again and switched off: ok')
  }
  await a.sync('serve', { enabled: false })
  s = await a.until('off', s => s.sync.role === 'off')
  assert.deepEqual([s.sync.invite, s.sync.qr], ['', ''])
} finally {
  all.forEach(c => c.kill())
  await sleep(500)
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }).catch(() => {})
}
