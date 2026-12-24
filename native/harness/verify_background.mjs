// Backgrounds that move: which files are taken, how they are sent, and that they go with their theme.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-')), plugins = join(root, 'plugins'), at = name => join(root, name)
await mkdir(plugins)
const frame = data => '21f904000a0000002c00000000010001000002' + data + '00'
const gif = (...frames) => Buffer.from('47494638396101000100800000ff00000000ff' + frames.map(frame).join('') + '3b', 'hex')
const film = Buffer.concat([Buffer.from([0, 0, 0, 16]), Buffer.from('ftypisom'), Buffer.alloc(5000, 7)])
await writeFile(at('two.gif'), gif('024401', '024c01'))
await writeFile(at('one.gif'), gif('024401'))
await writeFile(at('a.MP4'), film)
await writeFile(at('not.mp4'), Buffer.alloc(500, 65))
await writeFile(at('not.gif'), 'text')
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const change = async action => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd: 'appearance', action }) })).json()
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const use = async name => { const r = await change({ op: 'picture', path: at(name) }); return r.ok ? (await state()).theme.picture : r.error }
  const pictures = () => readdir(join(plugins, 'themes', 'pictures'))
  assert.equal((await change({ op: 'picture', path: at('two.gif') })).ok, false, 'themes of the program stay as they are')
  assert.equal((await change({ op: 'new', name: '会动' })).ok, true)
  const id = (await state()).appearance.active, get = (more = '', init) => fetch(`${web}/api/theme-picture?id=${id}${more}`, init)

  assert.match(await use('two.gif'), /\.gif$/)
  assert.equal((await get()).headers.get('content-type'), 'image/gif')
  const still = await get('&still=1')
  assert.deepEqual([still.headers.get('content-type'), Buffer.from(await still.arrayBuffer()).readUInt16BE(0)], ['image/jpeg', 0xffd8])
  // A single frame does not move.
  assert.match(await use('one.gif'), /\.jpg$/)

  assert.match(await use('a.MP4'), /\.mp4$/)
  const whole = await get()
  assert.deepEqual([whole.status, whole.headers.get('content-type'), Buffer.from(await whole.arrayBuffer()).equals(film)], [200, 'video/mp4', true])
  const part = await get('', { headers: { Range: 'bytes=4-11' } })
  assert.deepEqual([part.status, await part.text()], [206, 'ftypisom'])
  assert.equal((await get('', { method: 'HEAD' })).headers.get('content-length'), String(film.length))
  assert.equal((await pictures()).length, 1, 'the ones before are gone')

  for (const bad of ['not.mp4', 'not.gif', 'missing.mp4']) assert.match(await use(bad), /无法/)
  assert.match((await state()).theme.picture, /\.mp4$/, 'what does not work changes nothing')
  assert.equal((await change({ op: 'picture', path: '' })).ok, true)
  assert.deepEqual([(await state()).theme.picture, await pictures()], ['', []])
  assert.equal((await get()).status, 404)
  console.log('backgrounds: pictures with frames, videos, refusals')
} finally { child.kill(); await once(child, 'exit'); await rm(root, { recursive: true, force: true }) }
