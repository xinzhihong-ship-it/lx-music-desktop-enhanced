// The app in a simulator of iOS, on a Mac with Xcode: that it starts, plays, records itself and goes on in the background.
//   LX_APP="LX Music.app" LX_DEVICE=<udid of a running simulator> [LX_SHOTS=folder] node verify_ios.mjs
// The app and its data in that simulator are deleted first. It plays at the lowest volume.
import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { readFile, readdir, rm, writeFile, mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

const ID = 'lx.music.mobile', { LX_APP: app, LX_DEVICE: device } = process.env
if (!app || !device) { console.log('no LX_APP or LX_DEVICE, skipped'); process.exit(0) }
const env = { DEVELOPER_DIR: '/Applications/Xcode.app/Contents/Developer', ...process.env, SIMCTL_CHILD_LX_TELL_URL: '1' }
const sim = (...args) => new Promise((done, no) => execFile('xcrun', ['simctl', ...args], { env, maxBuffer: 1 << 26 }, (e, out, err) => e ? no(new Error(`${args.join(' ')}: ${err}`)) : done(out.trim())))
const until = async (what, test, seconds = 12) => {
  let last
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(150)) if (last = await test()) return last
  assert.fail(`${what}: ${JSON.stringify(last)}`)
}
const shot = name => process.env.LX_SHOTS ? sim('io', device, 'screenshot', join(process.env.LX_SHOTS, name + '.png')) : null
const tone = (hz, seconds) => {
  const rate = 48000, wav = Buffer.alloc(44 + rate * 4 * seconds)
  wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(2, 22)
  wav.writeUInt32LE(rate, 24); wav.writeUInt32LE(rate * 4, 28); wav.writeUInt16LE(4, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40)
  for (let i = 0; i < rate * seconds; i++) { const v = Math.round(6000 * Math.sin(i / rate * hz * 2 * Math.PI)); wav.writeInt16LE(v, 44 + i * 4); wav.writeInt16LE(v, 46 + i * 4) }
  return wav
}
/** How much of a tone is in every tenth of a second, the weakest first. */
const strength = (wav, hz) => {
  let at = 12; while (wav.toString('latin1', at, at + 4) !== 'data') { assert.ok(at < 4000); at += 8 + wav.readUInt32LE(at + 4) }
  const rate = wav.readUInt32LE(24), channels = wav.readUInt16LE(22), bytes = wav.readUInt16LE(34) / 8, all = Math.floor((wav.length - at - 8) / channels / bytes), part = Math.floor(rate / 10), levels = []
  for (let from = 0; from + part <= all; from += part) {
    let re = 0, im = 0
    for (let i = from; i < from + part; i++) { const v = wav.readIntLE(at + 8 + i * channels * bytes, bytes) / 2 ** (bytes * 8 - 1), a = i / rate * hz * 2 * Math.PI; re += v * Math.cos(a); im += v * Math.sin(a) }
    levels.push(2 * Math.hypot(re, im) / part)
  }
  return levels.sort((a, b) => a - b)
}

let data, base, cookie
const start = async () => {
  // Not the address of the time before.
  await sim('terminate', device, ID).catch(() => {})
  data = await sim('get_app_container', device, ID, 'data')
  await rm(join(data, 'Library/Application Support/url'), { force: true })
  await sim('launch', device, ID)
  const url = await until('the player starts', () => readFile(join(data, 'Library/Application Support/url'), 'utf8').catch(() => ''))
  assert.match(url, /^http/, url)
  const first = await until('it answers', () => fetch(url, { redirect: 'manual' }).catch(() => null))
  base = new URL(url).origin; cookie = first.headers.get('set-cookie').split(';')[0]
}
const state = async () => (await fetch(base + '/api/snapshot', { headers: { Cookie: cookie } })).json()
const cmd = async (cmd, args = {}) => { const r = await (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json', Cookie: cookie }, body: JSON.stringify({ cmd, ...args }) })).json(); assert.equal(r.ok, true, `${cmd} ${r.error}`) }
const when = (what, test, seconds) => until(what, async () => { const s = await state(); return test(s) && s }, seconds)

await sim('uninstall', device, ID); await sim('install', device, app)
await start()
let s = await state()
assert.equal(s.system, 'ios'); assert.match(s.platform, /^iOS App/)
await cmd('set-volume', { volume: 2 })
const music = join(data, 'Documents', '试音'); await mkdir(music, { recursive: true })
await writeFile(join(music, '第一首.wav'), tone(440, 40)); await writeFile(join(music, '第二首.wav'), tone(660, 40))
const places = await (await fetch(base + '/api/folders', { headers: { Cookie: cookie } })).json()
assert.ok(JSON.stringify(places).includes('Documents'), JSON.stringify(places).slice(0, 300))
await cmd('import-local-paths', { paths: [music] })
s = await when('both songs', s => s.tracks.filter(t => /第.首/.test(t.title)).length === 2)
const two = s.tracks.find(t => t.title === '第二首')
await cmd('play-track', { track_id: two.id })
await when('it plays', s => s.playback.playing && s.playback.position_ms > 1200)
for (let i = 0; i < 6; i++) { await cmd('toggle-play'); await sleep(i * 60) }
await when('it still plays', s => s.playback.playing && s.playback.position_ms > 2000)
await sleep(4000); await shot('phone')
console.log('starts, imports and plays ok')

await cmd('record', { action: { op: 'set', settings: { what: 'music', format: 'wav' } } })
await cmd('record', { action: { op: 'toggle' } }); await when('records', s => s.record.on && s.record.started); await sleep(3000)
await cmd('record', { action: { op: 'toggle' } }); s = await when('ended', s => !s.record.on); assert.equal(s.record.error || '', '')
const file = (await readdir(s.record.folder)).find(n => n.endsWith('.wav')), wav = await readFile(join(s.record.folder, file)), own = strength(wav, 660), other = strength(wav, 440), middle = own[own.length >> 1]
assert.ok(own.length > 24 && own.length < 50, `${own.length} tenths`)
assert.ok(middle > 0.0005 && middle > 20 * other[other.length >> 1] && own[2] > 0.7 * middle, `660 Hz ${own}`)
console.log(`records itself ok, level ${middle.toFixed(4)}`)

// Another app in front: the music goes on.
await sim('launch', device, 'com.apple.Preferences'); const { playback: { position_ms: before } } = await state(); await sleep(6000)
s = await state(); assert.ok(s.playback.playing && s.playback.position_ms > before + 4500, `from ${before} to ${s.playback.position_ms}`)
await cmd('toggle-play'); await when('quiet', s => !s.playback.playing)
console.log('goes on in the background')

// An update gives the app another folder, where the songs have to be found again.
await sim('install', device, app); await start()
s = await when('the songs are still there', s => s.tracks.filter(t => /第.首/.test(t.title)).length === 2)
await cmd('play-track', { track_id: s.tracks.find(t => t.title === '第一首').id })
await when('and play', s => s.playback.playing && s.playback.position_ms > 800); await cmd('toggle-play')
await sleep(3000); await shot('again')
await sim('terminate', device, ID)
console.log('ios verified')
