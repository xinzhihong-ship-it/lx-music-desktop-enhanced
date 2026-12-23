// Starting on a Mac and listing its sound devices must not ask for the microphone: the program would wait for the
// answer. macOS itself asks when something plays on a device that can also record. Plays silence on every device.
// LX_REPORT=1 only counts, for comparing with an older program.
import assert from 'node:assert/strict'
import { execFile, spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { promisify } from 'node:util'

if (process.platform !== 'darwin') {
  console.log('only on a Mac')
  process.exit()
}
const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
await mkdir(join(root, 'plugins'))
const bytes = 88200 * 60, wav = Buffer.alloc(44 + bytes), song = join(root, '静音.wav')
wav.write('RIFF', 0); wav.writeUInt32LE(36 + bytes, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
wav.writeUInt32LE(44100, 24); wav.writeUInt32LE(88200, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(bytes, 40)
await writeFile(song, wav)

const s = createServer().listen(0, '127.0.0.1')
await once(s, 'listening')
const base = `http://127.0.0.1:${s.address().port}`
s.close()
const two = n => String(n).padStart(2, '0')
const clock = (d = new Date()) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} ${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`
const began = clock(new Date(Date.now() - 1000)), phases = [['start', Date.now()]]
const env = { ...process.env, LX_NATIVE_DATA_DIR: root }
delete env.LX_NULL_AUDIO
const app = spawn(process.env.LX_TEST_EXE, ['--bind', base.slice(7), '--plugins-dir', join(root, 'plugins')], { env, stdio: ['ignore', 'ignore', 'inherit'] })
let ended = null
app.on('exit', (code, signal) => { ended = [code, signal] })
try {
  for (let i = 0; ; i++) {
    try { await fetch(base + '/health'); break } catch (e) { if (i > 100 || ended) throw e; await sleep(100) }
  }
  console.log(`answers after ${Date.now() - phases[0][1]} ms`)
  const state = async () => (await fetch(base + '/api/snapshot')).json()
  const cmd = async (cmd, args = {}) => {
    const r = await (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    assert.equal(r.ok, true, `${cmd} ${r.error}`)
  }
  await cmd('set-volume', { volume: 0 })
  await cmd('import-local-paths', { paths: [song] })
  const find = v => Array.isArray(v?.audio_devices) ? v.audio_devices : v && typeof v === 'object' ? Object.values(v).map(find).find(Boolean) : null
  const devices = find(await state())
  assert.ok(devices.length > 1)
  const dead = []
  for (const device of devices) {
    phases.push([device, Date.now()])
    await cmd('set-audio-device', { device })
    await cmd('play-track', { track_id: 'path:' + song })
    let heard = false
    for (let i = 0; i < 60 && !heard; i++) { await sleep(60); const p = (await state()).playback; heard = p.playing && !p.loading && p.position_ms > 500 }
    if (!heard) dead.push(device)
    await sleep(150)
  }
  // What the system wrote down: the questions about the microphone that name this process.
  const { stdout } = await promisify(execFile)('log', ['show', '--start', began, '--style', 'compact', '--predicate', `process == "tccd" AND (eventMessage CONTAINS "kTCCServiceMicrophone" OR eventMessage CONTAINS "pid=${app.pid},")`], { maxBuffer: 1 << 28 })
  const lines = stdout.split('\n').filter(l => /^\d{4}-/.test(l)), id = l => l.match(/msgID=([\d.]+)/)?.[1]
  const ours = new Set(lines.filter(l => l.includes(`pid=${app.pid},`)).map(id))
  const about = lines.filter(l => l.includes('AUTHREQ_CTX') && l.includes('service=kTCCServiceMicrophone') && ours.has(id(l)))
  // With "preflight" a program only looks whether it may; that never shows anything to the user.
  const [looks, asked] = [true, false].map(only => about.filter(l => l.includes('preflight=yes') === only).map(l => Date.parse(l.slice(0, 23).replace(' ', 'T'))))
  assert.ok(ours.size, 'the system wrote something down')
  phases.forEach(([name, from], i) => {
    const to = phases[i + 1]?.[1] ?? Infinity
    const [q, l] = [asked, looks].map(all => all.filter(t => t >= from - 20 && t < to - 20).length)
    console.log(`${name}: ${q} questions, ${l} looks${dead.includes(name) ? ', does not play' : ''}`)
  })
  if (process.env.LX_REPORT) console.log(about.map(l => l.slice(11, 23) + l.match(/msgID.*/)[0].slice(0, 140)).join('\n'))
  else {
    assert.equal(asked.filter(t => t < phases[1][1] - 20).length, 0, 'questions about the microphone')
    assert.ok(!dead.includes(devices[0]), 'the usual device plays')
    console.log('starts without a question about the microphone')
  }
} finally {
  if (!ended) {
    const gone = once(app, 'exit')
    app.kill()
    await gone
  }
  await rm(root, { recursive: true, force: true })
}
