// Videos: a local film with picture, switching between picture and sound, qualities, errors.
import assert from 'node:assert/strict'
import { spawn, execFileSync } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readFile, writeFile, rm } from 'node:fs/promises'
import { existsSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const here = path => fileURLToPath(new URL(path, import.meta.url))
const ffmpeg = here('../../node_modules/@ffmpeg-installer/win32-x64/ffmpeg.exe')
if (!existsSync(ffmpeg) || !existsSync(here('./target/release/bin/mpv.exe'))) {
  console.log('skipped: needs ffmpeg from node_modules and target/release/bin/mpv.exe')
  process.exit(0)
}
const root = await mkdtemp(join(tmpdir(), 'lx-video-'))
const plugins = join(root, 'plugins')
await mkdir(plugins)
const film = join(root, '测试 影片;1.mp4')
execFileSync(ffmpeg, ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=size=640x360:rate=25', '-f', 'lavfi', '-i', 'sine=frequency=330', '-t', '30', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', film])
const start = async (output) => {
  const child = spawn(here('./target/release/lx-harness.exe'), ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_VIDEO_OUTPUT: output }, windowsHide: true })
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(`${base}/api/snapshot`)).json()
  const send = async (cmd, args = {}) => (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const command = async (cmd, args) => {
    const r = await send(cmd, args)
    assert.equal(r.ok, true, `${cmd} ${r.error}`)
    return r.snapshot
  }
  const until = async (test, hint) => {
    for (let i = 0; i < 100; i++) {
      const s = await state()
      if (test(s)) return s
      await sleep(100)
    }
    const s = await state(); assert.fail(`${hint}: ${s.status_message} ${JSON.stringify(s.video)} ${JSON.stringify(s.playback)}`)
  }
  const mcp = async args => JSON.parse((await (await fetch(base + '/mcp', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_video', arguments: args } }) })).json()).result.content[0].text)
  return { child, base, state, send, command, until, mcp }
}
let app
try {
  app = await start('null')
  let { state, send, command, until, mcp } = app
  let s = await state()
  assert.deepEqual([s.video.enabled, s.video.ready, s.video.on, s.video.available], [true, true, false, false])
  await command('set-volume', { volume: 0 })
  await command('import-local-paths', { paths: [film] })
  s = await until(s => s.tracks[0]?.title.includes('影片'), 'import')
  const id = s.tracks[0].id

  // Sound only at first, by MPV because of the container.
  await command('play-track', { track_id: id })
  s = await until(s => s.playback.playing && s.playback.position_ms > 600, 'sound')
  assert.deepEqual([s.video.available, s.video.showing], [true, false])
  assert.equal(s.playback.duration_sec, 30)

  // Picture from the same place.
  await command('seek', { position_sec: 12 })
  await until(s => s.playback.position_ms >= 12000, 'seek')
  await command('video', { action: { op: 'show', on: true } })
  s = await until(s => s.video.showing && s.playback.playing && s.video.width === 640, 'picture')
  assert.equal(s.video.height, 360)
  assert.ok(s.playback.position_ms >= 11500 && s.playback.position_ms < 16000, `goes on at ${s.playback.position_ms}`)
  await command('seek', { position_sec: 20 })
  await until(s => s.playback.position_ms >= 20000 && s.playback.position_ms < 23000, 'seek in the picture')
  await command('toggle-play')
  await until(s => !s.playback.playing, 'pause')

  // A pause stays a pause.
  await command('video', { action: { op: 'show', on: false } })
  s = await until(s => !s.video.showing && !s.playback.loading && s.playback.position_ms >= 19500, 'back to sound')
  await sleep(700)
  s = await state()
  assert.equal(s.playback.playing, false)
  assert.ok(s.playback.position_ms < 23000)
  await command('toggle-play')
  await until(s => s.playback.playing, 'resume')

  // Quality is remembered, nonsense refused.
  assert.equal((await command('video', { action: { op: 'quality', quality: '720p60' } })).video.wanted, '720p60')
  assert.match((await send('video', { action: { op: 'quality', quality: '9000p' } })).error, /画质/)
  assert.equal((await mcp({ op: 'show', on: true })).on, true)
  await until(s => s.video.showing, 'picture by MCP')

  // Without the plugin only the sound goes on.
  await command('toggle-plugin', { plugin_id: 'integration.video-stage' })
  s = await until(s => !s.video.enabled && !s.video.showing && s.playback.playing, 'plugin off')
  assert.match((await send('video', { action: { op: 'show', on: true } })).error, /停用/)
  await command('toggle-plugin', { plugin_id: 'integration.video-stage' })
  await until(s => s.video.showing, 'plugin on')

  // The end of a film is the end of a song.
  await command('set-playback-mode', { index: 4 })
  await command('seek', { position_sec: 29 })
  await until(s => !s.playback.playing, 'end')

  // A broken film tells why and does not hang.
  const broken = join(root, 'broken.mkv')
  await writeFile(broken, Buffer.alloc(5000, 7))
  await command('import-local-paths', { paths: [broken] })
  s = await until(s => s.tracks[0]?.title.includes('broken'), 'import')
  await command('play-track', { track_id: s.tracks[0].id })
  s = await until(s => /MPV|视频/.test(s.status_message || '') && !s.playback.playing, 'broken film')
  console.log('broken film:', s.status_message)
  app.child.kill()
  await once(app.child, 'exit')

  // Next start: the quality is back. Without a window the picture goes to the page, the sound goes on.
  app = await start('')
  s = await app.state()
  assert.deepEqual([s.video.ready, s.video.wanted, s.video.on], [false, '720p60', false])
  await app.command('set-volume', { volume: 0 })
  await app.command('import-local-paths', { paths: [film] })
  s = await app.until(s => s.tracks.some(t => t.title.includes('影片')), 'import')
  const song = s.tracks.find(t => t.title.includes('影片')).id
  await app.command('play-track', { track_id: song })
  await app.until(s => s.playback.playing && s.playback.position_ms > 500, 'sound')
  const part = range => fetch(`${app.base}/api/film?song=${encodeURIComponent(song)}`, { headers: { Range: range } })
  assert.equal((await part('bytes=0-9')).status, 404)
  s = await app.command('video', { action: { op: 'show', on: true } })
  assert.deepEqual([s.video.on, s.video.available, s.video.showing, s.playback.playing], [true, true, false, true])
  const bytes = await readFile(film), piece = await part('bytes=1000-1999')
  assert.deepEqual([piece.status, piece.headers.get('content-type'), piece.headers.get('content-range')], [206, 'video/mp4', `bytes 1000-1999/${bytes.length}`])
  assert.ok(Buffer.from(await piece.arrayBuffer()).equals(bytes.subarray(1000, 2000)))
  assert.equal((await fetch(app.base + '/api/film?song=other')).status, 404)
  console.log('video verified')
} finally {
  app?.child.kill()
  await sleep(500)
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }).catch(() => {})
}
