// The bars on the lyrics page: they follow the tone that plays, rest without sound, end with the plugin.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-bars-'))
await mkdir(join(root, 'plugins'))
await mkdir(join(root, 'music'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
// Ten seconds of 200 Hz, then 4000 Hz.
const rate = 44100, seconds = 20
const wav = Buffer.alloc(44 + rate * 2 * seconds)
wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8)
wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22); wav.writeUInt32LE(rate, 24)
wav.writeUInt32LE(rate * 2, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34)
wav.write('data', 36); wav.writeUInt32LE(rate * 2 * seconds, 40)
for (let i = 0; i < rate * seconds; i++) wav.writeInt16LE(Math.round(Math.sin(i / rate * 2 * Math.PI * (i < rate * 10 ? 200 : 4000)) * 12000), 44 + i * 2)
await writeFile(join(root, 'music', '测试 - 频谱.wav'), wav)

const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins'), join(root, 'music')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const cmd = async (cmd, args = {}) => {
    const r = await (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    assert.equal(r.ok, true, r.error)
    return r.snapshot
  }
  /** The bars seen within some time. */
  const watch = async ms => {
    const stop = new AbortController(), seen = []
    const r = await fetch(base + '/api/spectrum', { signal: stop.signal })
    assert.match(r.headers.get('content-type'), /event-stream/)
    setTimeout(() => stop.abort(), ms)
    let text = ''
    try { for await (const part of r.body) text += Buffer.from(part) } catch {}
    for (const m of text.matchAll(/^data: (.*)$/gm)) seen.push(JSON.parse(m[1]))
    return seen
  }
  const top = bars => bars.indexOf(Math.max(...bars))

  await cmd('set-volume', { volume: 0 })
  const on = s => s.plugins.find(p => p.manifest.id === 'lyrics.visualizer').enabled
  const first = await (await fetch(base + '/api/snapshot')).json()
  if (on(first)) await cmd('toggle-plugin', { plugin_id: 'lyrics.visualizer' })
  assert.deepEqual(await watch(300), [[]], 'plugin off')
  assert.equal(on(await cmd('toggle-plugin', { plugin_id: 'lyrics.visualizer' })), true)
  assert.ok((await watch(300)).at(-1).every(v => v === 0), 'silence')

  let s = await cmd('open-playlist', { playlist_id: first.playlists.find(l => l.count === 1)?.id ?? first.active_playlist_id })
  await cmd('play-track', { track_id: s.tracks[0].id })
  for (let i = 0; i < 100 && !(s.playback.playing && s.playback.position_ms > 300); i++) { await sleep(50); s = await (await fetch(base + '/api/snapshot')).json() }
  const low = await watch(1500)
  assert.ok(low.length > 5, `${low.length} pictures`)
  await cmd('seek-ms', { position_ms: 11000 })
  await sleep(500)
  const high = await watch(1200)
  assert.equal(low.at(-1).length, 48)
  assert.ok(Math.max(...low.at(-1)) > 40, low.at(-1).join())
  assert.ok(Math.abs(top(low.at(-1)) - 12) <= 1 && Math.abs(top(high.at(-1)) - 37) <= 1, `${top(low.at(-1))} ${top(high.at(-1))}`)
  console.log('follows the music, also with the volume at zero')

  await cmd('toggle-play')
  const rest = await watch(1800)
  assert.ok(Math.max(...rest.at(-1)) === 0, rest.at(-1).join())
  console.log('rests without sound')
} finally {
  child.kill()
  if (child.exitCode === null) await once(child, 'exit')
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
