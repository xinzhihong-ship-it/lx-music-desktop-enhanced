// Fetches the real MPV from its project and plays with it, silently and in a folder of its own.
// Only on demand, it needs the internet: LX_ONLINE=1 node verify_mpv_real.mjs
import assert from 'node:assert/strict'
import { execFile, spawn } from 'node:child_process'
import { once } from 'node:events'
import { copyFile, mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { promisify } from 'node:util'

if (!process.env.LX_ONLINE) {
  console.log('skipped: needs LX_ONLINE=1')
  process.exit()
}
const windows = process.platform === 'win32'
const root = await mkdtemp(join(tmpdir(), 'lx-mpv-real-')), data = join(root, 'data')
await mkdir(join(data, 'plugins'), { recursive: true })
// Away from an MPV next to the program.
const exe = join(root, windows ? 'player.exe' : 'player')
await copyFile(process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url)), exe)
const env = { ...process.env, LX_NATIVE_DATA_DIR: data, APPDATA: data, HOME: root, USERPROFILE: root, PATH: windows ? join(process.env.SystemRoot, 'System32') : '/usr/bin:/bin' }
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(data, 'plugins')], { env, windowsHide: true })
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(base + '/api/snapshot')).json()
  const command = async (cmd, args = {}) => { const r = await (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json(); assert.equal(r.ok, true, r.error); return r }
  const until = async (what, seconds, test) => {
    let s
    for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(100)) { s = await state(); if (test(s)) return s }
    assert.fail(`${what}: ${s.status_message} ${JSON.stringify(s.mpv)} ${JSON.stringify(s.playback)}`)
  }
  await command('set-volume', { volume: 0 })
  await command('options', { action: { op: 'set', settings: { mpv_args: ['--ao=null'] } } })
  let s = await state()
  if (s.mpv.found) console.log('this computer has an MPV already')
  else {
    const began = Date.now()
    await command('mpv', { action: { op: 'install', then_use: true } })
    s = await until('installed', 150, s => s.mpv.found || s.mpv.failed)
    assert.equal(s.mpv.failed, false, s.mpv.note)
    await until('in use', 5, s => /MPV/.test(s.playback.active_engine) && !s.playback.engine_note)
    console.log(`installed in ${((Date.now() - began) / 1000).toFixed(1)} s, engine changed`)
  }
  await command('activate-plugin', { plugin_id: 'audio.mpv-adapter' })
  const sound = Buffer.alloc(44 + 16000 * 14)
  sound.write('RIFF', 0); sound.writeUInt32LE(sound.length - 8, 4); sound.write('WAVEfmt ', 8); sound.writeUInt32LE(16, 16); sound.writeUInt16LE(1, 20); sound.writeUInt16LE(1, 22)
  sound.writeUInt32LE(8000, 24); sound.writeUInt32LE(16000, 28); sound.writeUInt16LE(2, 32); sound.writeUInt16LE(16, 34); sound.write('data', 36); sound.writeUInt32LE(16000 * 14, 40)
  for (let i = 0; i < 8000 * 14; i++) sound.writeInt16LE(Math.round(8000 * Math.sin(i * 0.3)), 44 + i * 2)
  await writeFile(join(root, 'song.wav'), sound)
  await command('import-local-paths', { paths: [join(root, 'song.wav')] })
  s = await until('the song', 10, s => s.tracks.length)
  await command('play-track', { track_id: s.tracks[0].id })
  s = await until('plays', 40, s => s.playback.playing && s.playback.position_ms > 800)
  assert.equal(s.playback.engine_note, '')
  const running = windows ? '' : (await promisify(execFile)('/bin/ps', ['-axo', 'ppid=,command='])).stdout.split('\n').find(l => l.trim().startsWith(child.pid + ' ')) || ''
  if (!windows) assert.match(running, /\/data\/mpv\/|\/mpv /, 'the one that was fetched plays')
  if (process.platform === 'darwin') {
    // A helper has no place in the Dock.
    const apps = (await promisify(execFile)('/usr/bin/lsappinfo', ['list'])).stdout.split(/\n(?=\s*\d+\))/).filter(a => a.includes(root))
    console.log('known to the Dock:', apps.map(a => a.match(/type="[^"]*"/)?.[0] || 'type unknown').join(', ') || 'no')
    assert.ok(!apps.some(a => /type="Foreground"/.test(a)), 'an icon in the Dock')
  }
  console.log('plays through the MPV that was fetched')
  // A crash of the player must not leave the song playing on its own.
  const helpers = async () => {
    const text = windows
      ? (await promisify(execFile)('powershell', ['-NoProfile', '-Command', `Get-CimInstance Win32_Process -Filter "Name='mpv.exe'" | ForEach-Object CommandLine`], { windowsHide: true })).stdout
      : (await promisify(execFile)('/bin/ps', ['-axo', 'command='])).stdout
    return text.split('\n').filter(l => l.includes(`lx-mpv-${child.pid}-`))
  }
  assert.ok((await helpers()).length > 0, 'the helper is known')
  child.kill('SIGKILL')
  await once(child, 'exit')
  for (const end = Date.now() + 8000; (await helpers()).length; await sleep(200)) assert.ok(Date.now() < end, 'MPV was left behind')
  console.log('ends with a player that crashes')
} finally {
  child.kill()
  if (child.exitCode === null && child.signalCode === null) await once(child, 'exit')
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
}
