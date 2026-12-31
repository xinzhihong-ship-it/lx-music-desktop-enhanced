// What macOS shows of the player and what it hands to it: the card with the media keys, the menu bar, the
// Dock, shortcuts, the window, staying awake, the full screen start, and VST3 plugins in their own program.
// Without sound; nothing here moves the mouse. LX_VST3_HOST_PATH is the VST3 program (else beside the player).
import assert from 'node:assert/strict'
import { execFile, spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { promisify } from 'node:util'

if (process.platform !== 'darwin') {
  console.log('only on a Mac')
  process.exit()
}
const run = promisify(execFile)
const root = await mkdtemp(join(tmpdir(), 'lx-check-')), music = join(root, 'music'), shots = join(root, 'shots')
for (const d of [join(root, 'plugins'), music, shots]) await mkdir(d)
const bytes = 176400 * 40, wav = Buffer.alloc(44 + bytes)
wav.write('RIFF', 0); wav.writeUInt32LE(36 + bytes, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(2, 22)
wav.writeUInt32LE(44100, 24); wav.writeUInt32LE(176400, 28); wav.writeUInt16LE(4, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(bytes, 40)
for (let i = 0; i < bytes; i += 2) wav.writeInt16LE(Math.round(6000 * Math.sin((i >> 2) / 16)), 44 + i)
const songs = ['第一首', '第二首'].map(n => join(music, `测试 - ${n}.wav`))
for (const s of songs) await writeFile(s, wav)
await writeFile(join(root, 'a.lrc'), '[00:01.00]清晨的风吹过安静的街道\n[00:20.00]最后一行')

const free = async () => { const s = createServer().listen(0, '127.0.0.1'); await once(s, 'listening'); const { port } = s.address(); s.close(); return port }
let app, ended, base
const start = async () => {
  base = `http://127.0.0.1:${await free()}`
  ended = null
  app = spawn(process.env.LX_TEST_EXE, ['--app', '--bind', base.slice(7), '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, LX_NULL_AUDIO: '1', LX_OVERLAY_SHOTS: shots, LX_SONG_FILES: 'lxcheck' }, stdio: ['ignore', 'inherit', 'inherit'] })
  app.on('exit', (code, signal) => { ended = [code, signal] })
  for (let i = 0; ; i++) {
    try { await fetch(base + '/health'); break } catch (e) { if (i > 100 || ended) throw e; await sleep(100) }
  }
}
const stop = async () => { if (!ended) { const gone = once(app, 'exit'); app.kill(); await gone } }
const state = async () => (await fetch(base + '/api/snapshot')).json()
const cmd = async (cmd, args = {}) => {
  const r = await (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  assert.equal(r.ok, true, `${cmd} ${r.error}`)
  return r.snapshot
}
const until = async (what, test, seconds = 12) => {
  for (let i = 0; i < seconds * 16; i++) { const s = await state(); if (test(s)) return s; await sleep(60) }
  assert.fail(what)
}
const options = settings => cmd('options', { action: { op: 'set', settings } })
const keys = action => cmd('hotkeys', { action })
let count = 0
/** What the system has been told, after one step like `key next`. */
const system = async (step = '') => {
  const name = 's' + count++
  await writeFile(join(shots, 'want'), `${name} ${step}`)
  for (let i = 0; i < 120; i++) {
    assert.equal(ended, null, `the program ended at ${step}`)
    try { return JSON.parse(await readFile(join(shots, name + '.json'), 'utf8')).system } catch { await sleep(60) }
  }
  assert.fail(`no answer to ${step}`)
}
const awake = async () => (await run('pgrep', ['-P', String(app.pid), 'caffeinate']).catch(() => ({ stdout: '' }))).stdout.trim() !== ''
const failed = [], SKIP = Symbol('skip')
const part = async (what, test) => {
  if (process.env.LX_ONLY && process.env.LX_ONLY !== what) return
  try { if (await test() !== SKIP) console.log('ok', what) } catch (e) { failed.push(what); console.log('FAILED', what, e.message, String(e.stack).match(/verify_mac_system.mjs:\d+/)?.[0]) }
}

try {
  await start()
  await cmd('set-volume', { volume: 0 })
  await cmd('import-local-paths', { paths: songs })
  await cmd('play-track', { track_id: 'path:' + songs[0] })
  await until('playing', s => s.playback.playing && !s.playback.loading)
  await cmd('lyric-finder', { action: { op: 'import', path: join(root, 'a.lrc') } })
  await until('lyrics', s => s.lyrics_lines.length === 2)
  let now, title

  await part('card and Dock', async () => {
    // The card in the Control Centre.
    now = await system()
    assert.deepEqual([now.card.on, now.card.rate, now.card.answers], [true, 1, true])
    title = (await state()).playback.current_track.title
    assert.equal(now.card.title, title)
    await cmd('toggle-play')
    assert.equal((await system()).card.rate, 0)
    await cmd('seek-ms', { position_ms: 20000 })
    now = await system()
    assert.ok(Math.abs(now.card.at - 20) < 1, `the card follows, ${now.card.at}`)
    assert.equal(now.dock, 50)
    await options({ media_card: false, taskbar_progress: false })
    now = await system()
    assert.deepEqual([now.card.on, now.dock], [false, null])
    await options({ media_card: true, taskbar_progress: true })
  })
  await part('menu bar', async () => {
    // The menu bar.
    assert.ok(now.bar.icon && now.bar.entries >= 15 && now.bar.song.includes(title) && !now.bar.line)
    await options({ menu_lyric: true })
    await cmd('seek-ms', { position_ms: 3000 })
    now = await system()
    assert.equal(now.bar.line.trim(), '清晨的风吹过安静的街道', JSON.stringify([now, (await state()).lyrics_lines, (await state()).playback.position_ms]))
    await options({ menu_bar: false, menu_lyric: false })
    assert.equal((await system()).bar, null)
    await options({ menu_bar: true })
  })
  await part('shortcuts', async () => {
    // Shortcuts. One that surely nobody has.
    await keys({ op: 'enable', scope: 'global', on: true })
    await keys({ op: 'set', scope: 'global', action: 'toggle-play', key: 'ctrl+alt+shift+win+f19' })
    now = await system()
    const ours = now.keys.find(k => k[1] === 'ctrl+alt+shift+win+f19')
    assert.ok(ours?.[2], JSON.stringify(now.keys))
    console.log('refused by the system:', now.keys.filter(k => !k[2]).map(k => k[1]).join(' ') || 'none')
    await system('key toggle-play')
    await until('the key plays', s => s.playback.playing)
    await system('key next')
    await until('the key goes on', s => s.playback.current_track.title !== title)
    await keys({ op: 'enable', scope: 'global', on: false })
    assert.deepEqual((await system()).keys, [])
  })
  await part('awake', async () => {
    await until('playing', s => s.playback.playing)
    await sleep(1500)
    assert.equal(await awake(), true, 'awake while it plays')
    await options({ keep_awake: false })
    await sleep(1500)
    assert.equal(await awake(), false, 'may sleep when that is off')
  })
  await part('window', async () => {
    // The window, as the page and the shortcuts ask for it.
    const go = what => fetch(`${base}/api/window?do=${what}`, { method: 'POST' })
    // For checks the program starts without its window.
    for (const seen of [true, false, true]) {
      await go('toggle-hide')
      assert.equal((await system()).window.seen, seen)
    }
  })
  await part('VST3', async () => {
    // VST3: finds what is installed, adds one and sends the (muted) music through it.
    await cmd('activate-plugin', { plugin_id: 'audio.rust-native' })
    if (!(await state()).effects.enabled) await cmd('toggle-plugin', { plugin_id: 'dsp.vst3-bridge' })
    await cmd('vst3', { action: { op: 'scan', full: true } })
    await sleep(400)
    let s = await until('the scan ends', s => !s.effects.scanning, 100)
    const good = s.effects.plugins.filter(p => !p.error), bad = s.effects.plugins.filter(p => p.error)
    console.log(`VST3: ${good.length} usable, ${bad.length} not`, s.effects.error || '', [...new Set(bad.map(p => p.error))].join(' | '))
    if (good.length) {
      await cmd('vst3', { action: { op: 'add', path: good[0].path } })
      s = await until('it is loaded', s => s.effects.slots.length === 1 && !s.effects.loading, 30)
      if (!s.playback.playing) await cmd('toggle-play')
      s = await until('sound goes through it', s => s.effects.active, 15)
      const before = s.playback.position_ms
      await sleep(1500)
      s = await state()
      assert.ok(s.playback.position_ms > before && !s.effects.error, s.effects.error)
      console.log(`through one: ${s.effects.sample_rate} Hz, ${s.effects.latency_ms} ms`)
      await cmd('vst3', { action: { op: 'remove', id: s.effects.slots[0].id } })
    }
  })
  await part('no title bar', async () => {
    await fetch(`${base}/api/window?do=`, { method: 'POST' })
    await sleep(3000)
    const { top } = await system()
    // The page fills the window, and gets what is pressed at its top. The buttons of macOS lie on it.
    assert.deepEqual(top.page.slice(2), top.size)
    assert.deepEqual([...new Set(top.hits)], ['LXMusicPage'], JSON.stringify(top))
    assert.equal(top.lights.length, 3)
    for (const [i, [x, y]] of top.lights.entries()) assert.ok(Math.abs(y - 23) <= 2 && x > 20 + 14 * i && x < 32 + 26 * i, JSON.stringify(top.lights))
    assert.ok(top.on_lights.every(n => n !== 'LXMusicPage'), JSON.stringify(top.on_lights))
    // An empty place moves the window, a button there does what it does.
    await system('press 150 40')
    assert.equal((await system()).top.taken, top.taken + 1)
    const before = (await state()).playback.playing
    const places = [[302, 28], [302, 12]]
    for (const [i, at] of places.entries()) {
      await system('press ' + at.join(' '))
      await until(`the play button at ${at}`, s => s.playback.playing === (i % 2 === 0 ? !before : before), 4)
    }
    assert.equal((await system()).top.taken, top.taken + 1)
    // Another size: they stay where they are.
    await system('size 900 640')
    const small = (await system()).top
    assert.deepEqual([small.size, small.lights], [[900, 640], top.lights])
  })
  await part('songs from the Finder', async () => {
    const bundle = process.env.LX_TEST_EXE.match(/^(.*\.app)\/Contents\/MacOS\//)?.[1]
    if (!bundle) { console.log('NOT CHECKED songs from the Finder: the program lies in no app'); return SKIP }
    await cmd('play-track', { track_id: 'path:' + songs[1] }).catch(() => {})
    await run('open', ['-g', '-a', bundle, songs[1], songs[0]])
    await until('both songs, the first plays', s => s.playback.playing && s.playback.current_track?.id === 'path:' + songs[0] && s.tracks.length === 2)
    // 打开方式 in the Finder names this app for every kind of song, also while the switch is off.
    const kinds = ['mp3', 'flac', 'wav', 'm4a', 'ogg', 'aac', 'opus']
    for (const k of kinds) await writeFile(join(root, 'kind.' + k), 'x')
    const offered = JSON.parse((await run('osascript', ['-l', 'JavaScript', '-e', `ObjC.import('AppKit'); const all = {}; for (const k of ${JSON.stringify(kinds)}) { const l = $.NSWorkspace.sharedWorkspace.URLsForApplicationsToOpenURL($.NSURL.fileURLWithPath(${JSON.stringify(root)} + '/kind.' + k)); all[k] = false; for (let i = 0; i < l.count; i++) if (ObjC.unwrap($.NSBundle.bundleWithURL(l.objectAtIndex(i)).bundleIdentifier) === 'lx.music.native') all[k] = true } JSON.stringify(all)`])).stdout)
    assert.deepEqual(offered, Object.fromEntries(kinds.map(k => [k, true])))
    // Who opens them: asked with an ending of nobody, so the choices of the user stay as they are.
    const odd = join(root, 'a.lxcheck')
    await writeFile(odd, 'x')
    const opener = async () => (await run('osascript', ['-l', 'JavaScript', '-e', `ObjC.import('AppKit'); const u = $.NSWorkspace.sharedWorkspace.URLForApplicationToOpenURL($.NSURL.fileURLWithPath(${JSON.stringify(odd)})); u.isNil() ? '' : ObjC.unwrap($.NSBundle.bundleWithURL(u).bundleIdentifier) || ''`])).stdout.trim()
    const before = await opener()
    await options({ files: true }); await sleep(1500)
    assert.equal(await opener(), 'lx.music.native')
    await options({ files: false }); await sleep(1500)
    const after = await opener()
    console.log(`opened by: before ${before || 'nobody'}, after ${after || 'nobody'}`)
    assert.notEqual(after, 'lx.music.native')
    if (before) assert.equal(after, before, 'given back to the one before')
  })
  await part('full screen', async () => {
    // macOS gives no program the whole screen while the screen is locked.
    if ((await run('ioreg', ['-n', 'Root', '-d1', '-a'])).stdout.match(/CGSSessionScreenIsLocked<\/key>\s*<true/)) { console.log('NOT CHECKED full screen: the screen is locked'); return SKIP }
    // Next time over the whole screen, with the lyrics.
    await options({ start_full: true })
    await stop()
    await start()
    await sleep(3500)
    assert.equal((await system()).window.full, true)
  })
  assert.deepEqual(failed, [])
} finally {
  await stop()
  await rm(root, { recursive: true, force: true })
}
