// The MPV engine with its own settings: what it is started with, what is refused, and the song that
// goes on where it was after a change. No sound: MPV plays into nothing.
import assert from 'node:assert/strict'
import { execFile, spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { copyFile, link, mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { promisify } from 'node:util'

const here = path => fileURLToPath(new URL(path, import.meta.url))
const exe = process.env.LX_TEST_EXE || here('./target/release/lx-harness.exe')
const own = here('./target/release/bin/mpv.exe')
if (!existsSync(own)) {
  console.log('skipped: needs target/release/bin/mpv.exe')
  process.exit()
}
const root = await mkdtemp(join(tmpdir(), 'lx-mpv-'))
await mkdir(join(root, 'plugins'))
await mkdir(join(root, 'other'))
const other = join(root, 'other', 'mpv.exe')
await link(own, other).catch(() => copyFile(own, other))
const rate = 44100, seconds = 60
const wav = Buffer.alloc(44 + rate * 2 * seconds)
wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8)
wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22); wav.writeUInt32LE(rate, 24)
wav.writeUInt32LE(rate * 2, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34)
wav.write('data', 36); wav.writeUInt32LE(rate * 2 * seconds, 40)
const tune = join(root, '测试 - 引擎.wav')
await writeFile(tune, wav)

async function run(first, check) {
  const args = first.flatMap(c => ['--run', JSON.stringify(c)])
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins'), ...args], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_MPV_PATH: own }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const post = async (path, body) => (await fetch(base + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const state = async () => (await fetch(base + '/api/snapshot')).json()
    const command = (cmd, args = {}) => post('/api/command', { cmd, ...args })
    const ok = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return r.snapshot }
    const set = settings => command('options', { action: { op: 'set', settings } })
    const until = async (what, test) => {
      let s
      for (let i = 0; i < 300; i++) { s = await state(); if (test(s)) return s; await sleep(50) }
      assert.fail(`${what}: ${s.status_message} ${JSON.stringify(s.playback)}`)
    }
    /** Command lines of the MPVs this program runs. */
    const lines = async () => {
      const ask = `Get-CimInstance Win32_Process -Filter "Name='mpv.exe' and ParentProcessId=${child.pid}" | ForEach-Object CommandLine`
      return (await promisify(execFile)('powershell', ['-NoProfile', '-Command', ask])).stdout.trim().split(/\r?\n/).filter(Boolean)
    }
    const mcp = async args => (await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_options', arguments: args } })).result
    await check({ state, command, ok, set, until, lines, mcp })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}

try {
  // Without an MPV the usual engine plays, and says why.
  {
    const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: join(root, 'other'), APPDATA: root, LX_MPV_PATH: join(root, 'none', 'mpv.exe') }, windowsHide: true })
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const command = async (cmd, args = {}) => (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    await command('set-volume', { volume: 0 })
    await command('import-local-paths', { paths: [tune] })
    const r = await command('activate-plugin', { plugin_id: 'audio.mpv-adapter' })
    assert.match(r.message, /内置引擎/)
    let s = r.snapshot
    for (let i = 0; i < 60 && !s.tracks.some(t => t.title.includes('引擎')); i++) { await sleep(50); s = await (await fetch(base + '/api/snapshot')).json() }
    await command('play-track', { track_id: s.tracks.find(t => t.title.includes('引擎')).id })
    for (let i = 0; i < 100 && !(s.playback.playing && s.playback.position_ms > 300); i++) { await sleep(50); s = await (await fetch(base + '/api/snapshot')).json() }
    assert.ok(s.playback.playing && s.playback.position_ms > 300, s.status_message)
    assert.match(s.playback.engine_note, /MPV/)
    child.kill(); await once(child, 'exit')
  }
  await run([], async ({ command, ok, set, until, lines, mcp }) => {
    await ok(command('set-volume', { volume: 0 }))
    await ok(set({ mpv_args: [' --ao=null ', ''] }))
    await ok(command('activate-plugin', { plugin_id: 'audio.mpv-adapter' }))
    await ok(command('import-local-paths', { paths: [tune] }))
    let s = await until('tune', s => s.tracks.some(t => t.title.includes('引擎')))
    await ok(command('play-track', { track_id: s.tracks.find(t => t.title.includes('引擎')).id }))
    await until('plays', s => s.playback.playing && s.playback.position_ms > 300)
    let [line, more] = await lines()
    assert.equal(more, undefined)
    assert.match(line, /--ao=null/)
    assert.doesNotMatch(line, /audio-exclusive|audio-samplerate|replaygain/)

    await ok(command('seek-ms', { position_ms: 20000 }))
    await until('there', s => s.playback.position_ms >= 20000)
    s = await ok(set({ mpv_pure: true, mpv_exclusive: true, mpv_rate: 96000 }))
    assert.equal(s.options.mpv_rate, 96000)
    await sleep(700)
    s = await until('goes on', s => s.playback.playing && s.playback.position_ms > 20300)
    assert.ok(s.playback.position_ms < 26000, String(s.playback.position_ms))
    ;[line, more] = await lines()
    assert.equal(more, undefined, 'the old one is gone')
    for (const arg of ['--replaygain=no', '--audio-exclusive=yes', '--audio-samplerate=96000', '--ao=null']) assert.ok(line.includes(arg), arg)

    // A pause outlasts the change.
    await ok(command('toggle-play'))
    await until('paused', s => !s.playback.playing)
    await ok(set({ mpv_rate: 0 }))
    await sleep(900)
    s = await until('still paused', s => s.playback.position_ms >= 20000)
    assert.equal(s.playback.playing, false)
    await ok(command('toggle-play'))
    await until('plays again', s => s.playback.playing && s.playback.position_ms > 20500)
    console.log('settings reach MPV, the song goes on')

    for (const bad of ['--script=a.lua', '--ao=pcm', '--log-file=a', 'x', '--input-ipc-server=a']) assert.equal((await set({ mpv_args: [bad] })).ok, false, bad)
    const r = await set({ mpv_path: other })
    assert.equal(r.ok, false)
    assert.match(r.error, /窗口/)
    assert.equal((await mcp({ op: 'set', settings: { mpv_path: other } })).isError, true)
    assert.match((await mcp({ op: 'status' })).content[0].text, /"mpv_path":\s*""/)
    console.log('nobody from afar chooses the program')
  })
  await run([{ cmd: 'options', action: { op: 'set', settings: { mpv_path: other } } }], async ({ command, state, ok, until, lines }) => {
    let s = await state()
    assert.equal(s.options.mpv_path, other)
    await ok(command('toggle-play'))
    s = await until('plays', s => s.playback.playing && s.playback.position_ms > 200)
    const [line] = await lines()
    assert.ok(line.toLowerCase().includes('other\\mpv.exe'), line)
    console.log('plays with another MPV')
  })
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
}
