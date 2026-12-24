// Lyrics above the desktop and the lyrics island on a Mac: every way to show them, their places and levels.
// Nothing here moves the mouse. LX_KEEP_SHOTS is a folder for the pictures.
import assert from 'node:assert/strict'
import { execFile, spawn } from 'node:child_process'
import { once } from 'node:events'
import { cp, mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { promisify } from 'node:util'

if (process.platform !== 'darwin') {
  console.log('only on a Mac')
  process.exit()
}
const root = await mkdtemp(join(tmpdir(), 'lx-check-')), music = join(root, 'music'), shots = join(root, 'shots')
for (const d of [join(root, 'plugins'), music, shots]) await mkdir(d)
const bytes = 16000 * 60, wav = Buffer.alloc(44 + bytes)
wav.write('RIFF', 0); wav.writeUInt32LE(36 + bytes, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(bytes, 40)
const song = join(music, '测试 - 第一首.wav')
await writeFile(song, wav)
// Ten letters in four seconds, then a line with another alphabet.
const words = (text, each) => [...text].map((c, i) => `<${i * each},${each}>${c}`).join('')
await writeFile(join(root, 'a.lrc'), `[00:02.00]${words('清晨的风吹过安静的街道', 1000)}\n[00:14.00]${words('Hello 世界 good morning', 500)}\n[00:30.00]最后一行`)
await writeFile(join(root, 'a.tlrc'), '[00:02.00]The morning wind crosses the quiet street\n[00:14.00]你好 world 早上好')

const s = createServer().listen(0, '127.0.0.1')
await once(s, 'listening')
const base = `http://127.0.0.1:${s.address().port}`
s.close()
const exe = process.env.LX_TEST_EXE
const app = spawn(exe, ['--app', '--bind', base.slice(7), '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, LX_NULL_AUDIO: '1', LX_OVERLAY_SHOTS: shots }, stdio: ['ignore', 'inherit', 'inherit'] })
let ended = null
app.on('exit', (code, signal) => { ended = [code, signal] })
try {
  for (let i = 0; ; i++) {
    try { await fetch(base + '/health'); break } catch (e) { if (i > 100 || ended) throw e; await sleep(100) }
  }
  const state = async () => (await fetch(base + '/api/snapshot')).json()
  const cmd = async (cmd, args = {}) => {
    const r = await (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    assert.equal(r.ok, true, `${cmd} ${r.error}`)
    return r.snapshot
  }
  const until = async (what, test) => {
    for (let i = 0; i < 200; i++) { const s = await state(); if (test(s)) return s; await sleep(60) }
    assert.fail(what)
  }
  const lyric = settings => cmd('desktop-lyric', { action: { op: 'set', settings } })
  const shot = async (name, hover = '') => {
    await writeFile(join(shots, 'want'), `${name} ${hover}`)
    for (let i = 0; i < 100; i++) {
      assert.equal(ended, null, `the program ended at ${name}`)
      try { const { system, ...windows } = JSON.parse(await readFile(join(shots, name + '.json'), 'utf8')); return windows } catch { await sleep(60) }
    }
    assert.fail(name)
  }
  /** Seconds of processor time and kilobytes of memory. */
  const spent = async () => {
    const [time, memory] = (await promisify(execFile)('ps', ['-o', 'time=,rss=', '-p', String(app.pid)])).stdout.trim().split(/\s+/)
    return [time.split(':').reduce((sum, part) => sum * 60 + +part, 0), +memory]
  }
  await cmd('set-volume', { volume: 0 })
  await cmd('import-local-paths', { paths: [song] })
  await cmd('play-track', { track_id: 'path:' + song })
  await until('playing', s => s.playback.playing && !s.playback.loading)
  assert.deepEqual(Object.keys(await shot('nothing')), ['screens'])
  // Before any lyrics the title stands there.
  await cmd('desktop-lyric', { action: { op: 'show', on: true } })
  await shot('title')
  await cmd('lyric-finder', { action: { op: 'import', path: join(root, 'a.lrc') } })
  await until('lyrics', s => s.lyrics_lines.length === 3 && s.lyrics_lines[0].words.length > 5)
  await cmd('toggle-play')
  await until('paused', s => !s.playback.playing)
  await lyric({ pause_fade: false })
  const at = position_ms => cmd('seek-ms', { position_ms })

  await at(7500)
  const first = await shot('double')
  const { all, free } = first.screens[0], [x, y, w, h] = first.desk.frame
  assert.ok(first.desk.visible && !first.desk.key && !first.desk.through)
  assert.deepEqual([w, first.desk.level], [760, 25])
  assert.ok(Math.abs(x + w / 2 - all[0] - all[2] / 2) <= 1 && y + h <= free[1] + free[3], 'below the middle, above the Dock')
  await lyric({ mode: 'single' })
  assert.ok((await shot('single')).desk.frame[3] < h)
  await lyric({ mode: 'translation', played: '#FF8A3D' })
  await shot('translation', 'hover')
  for (const mode of ['flow', 'steps', 'tilt', 'live']) {
    await lyric({ mode })
    await shot(mode)
  }
  await at(19000)
  await lyric({ mode: 'double', vertical: true, played: '' })
  const tall = (await shot('vertical', 'hover')).desk.frame
  assert.ok(tall[3] === 760 || tall[3] === all[3], 'runs down')
  assert.ok(tall[0] > all[0] + all[2] / 2, 'on the right')
  for (const mode of ['flow', 'steps', 'tilt', 'live']) {
    await lyric({ mode })
    const [, , wide, long] = (await shot('vertical-' + mode)).desk.frame
    assert.ok(long > wide, mode + ' runs down')
  }
  // The buttons stand towards the middle of the screen, so the lyrics reach its edges. Most of the window is on
  // this screen: there may be others beside it.
  await lyric({ mode: 'double', place: [Math.round(all[0] + all[2] - 90), Math.round(all[1] + 40)] })
  const right = (await shot('right-edge', 'hover')).desk.frame
  assert.equal(right[0] + right[2], all[0] + all[2])
  await lyric({ place: [Math.round(all[0] - 40), Math.round(all[1] + 40)] })
  assert.equal((await shot('left-edge', 'hover')).desk.frame[0], all[0])
  await lyric({ vertical: false, size: 48, width: 500, locked: true, on_top: false, fullscreen_hide: false, place: [40, -60] })
  const locked = (await shot('locked', 'hover')).desk
  assert.deepEqual([locked.through, locked.level, locked.frame.slice(0, 3)], [true, 0, [40, 0, 500]])
  assert.notEqual(locked.spaces, first.desk.spaces)
  await lyric({ inside: false, on_top: true, raise: true, place: [40, 60], opacity: 40 })
  assert.equal((await shot('seethrough')).desk.level, 101)
  await cmd('desktop-lyric', { action: { op: 'reset' } })
  assert.deepEqual((await shot('reset', 'hover')).desk.frame, first.desk.frame)

  // A button says what it does once the mouse has rested on it, in the language of the interface.
  const rested = await shot('hint', 'desk 260 18')
  assert.ok(rested.hint.visible && rested.hint.through && !rested.hint.key, 'the hint is there')
  assert.ok(rested.hint.frame[1] + rested.hint.frame[3] <= y, 'above the buttons')
  await cmd('activate-plugin', { plugin_id: 'language.en-us' })
  assert.ok((await shot('hint-en', 'desk 260 18')).hint.visible)
  // 播放 and Play are as wide as each other.
  assert.ok(!(await readFile(join(shots, 'hint-hint.png'))).equals(await readFile(join(shots, 'hint-en-hint.png'))), 'in English now')
  await cmd('activate-plugin', { plugin_id: 'language.zh-cn' })
  assert.equal((await shot('no-hint', 'desk 60 110')).hint, undefined)
  // The mouse is only told to be there: buttons, moving, and pulling one end.
  await shot('press', 'desk 260 18 0 0')
  await until('the button plays', s => s.playback.playing)
  await shot('press2', 'desk 260 18 0 0')
  await until('the button pauses', s => !s.playback.playing)
  const moved = await shot('moved', 'desk 380 100 60 -200')
  assert.deepEqual(moved.desk.frame, [x + 60, y - 200, w, h])
  assert.deepEqual((await state()).desktop_lyric.place, [x + 60, y - 200])
  assert.deepEqual((await shot('shorter', 'desk 757 100 -160 0')).desk.frame, [x + 60, y - 200, w - 160, h])
  assert.deepEqual((await shot('longer', 'desk 2 100 -40 0')).desk.frame, [x + 20, y - 200, w - 120, h])
  assert.equal((await state()).desktop_lyric.width, w - 120)
  // Carried to the top, the buttons come below the lyrics.
  await shot('top', `desk 100 100 0 ${-Math.round(all[3])}`)
  assert.equal((await shot('top2', 'hover')).desk.frame[1], all[1])
  await lyric({ place: [x + 20, y - 200] })
  await shot('lock', `desk ${(w - 120) / 2 + 90} 18 0 0`)
  assert.equal((await state()).desktop_lyric.locked, true)
  await cmd('desktop-lyric', { action: { op: 'reset' } })
  await cmd('desktop-lyric', { action: { op: 'show', on: false } })

  // Only the island.
  await cmd('toggle-plugin', { plugin_id: 'lyrics.island' })
  const small = await shot('capsule')
  assert.deepEqual(Object.keys(small), ['island', 'screens'])
  assert.equal(small.island.level, 26)
  // On the screen with the mouse, wherever that is now.
  assert.ok(small.screens.some(s => Math.abs(small.island.frame[0] + small.island.frame[2] / 2 - s.all[0] - s.all[2] / 2) <= 1 && small.island.frame[1] === (s.notch ? s.free[1] + 4 - 14 : s.all[1])), 'top centre of a screen')
  await cmd('options', { action: { op: 'set', settings: { island_open: true } } })
  await shot('opened')
  await cmd('options', { action: { op: 'set', settings: { island_place: [Math.round(all[0] + 400), all[1] + 300] } } })
  await cmd('toggle-play')
  const away = await shot('floating', 'hover')
  assert.equal(away.island.frame[1], all[1] + 300 - 14)
  await until('plays', s => s.playback.playing)
  await shot('pause', 'island 244 164 0 0')
  await until('its button pauses', s => !s.playback.playing)
  await shot('seek', 'island 244 136 82 0')
  assert.ok(Math.abs((await state()).playback.position_ms - 45000) < 700, 'three quarters of the song')
  await shot('carried', 'island 200 30 150 40')
  assert.deepEqual((await state()).options.island_place, [Math.round(all[0] + 550), all[1] + 340])
  await shot('docked', `island 200 30 ${Math.round(all[2] / 2 - 550 + 30)} -320`)
  assert.equal((await state()).options.island_place, null)
  await cmd('options', { action: { op: 'set', settings: { island_open: false } } })
  await cmd('toggle-play')
  // What each of them costs while a song plays.
  const cost = async what => {
    await at(2500)
    await sleep(700)
    const [used] = await spent()
    await sleep(3000)
    const [now, memory] = await spent()
    console.log(`${what}: ${((now - used) / 3 * 100).toFixed(1)}% of a core, ${Math.round(memory / 1024)} MB`)
  }
  await cost('island')
  await cmd('desktop-lyric', { action: { op: 'show', on: true } })
  await cost('both')
  await cmd('toggle-plugin', { plugin_id: 'lyrics.island' })
  await cost('lyrics')
  await cmd('desktop-lyric', { action: { op: 'show', on: false } })
  await cost('none')
  assert.deepEqual(Object.keys(await shot('gone')), ['screens'])
  console.log('lyrics above the desktop and the island')
} finally {
  if (process.env.LX_KEEP_SHOTS) await cp(shots, process.env.LX_KEEP_SHOTS, { recursive: true })
  if (!ended) {
    const gone = once(app, 'exit')
    app.kill()
    await gone
  }
  await rm(root, { recursive: true, force: true })
}
