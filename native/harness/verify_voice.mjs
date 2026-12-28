// Karaoke without the singer: VST3 plugins that take the voice out, of every kind, and what comes out of the player.
// The plugins are made up, see tests/vst3_host.mjs, so the result is known to the sample.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { chmod, mkdir, mkdtemp, readFile, rm, stat, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-voice-')), plugins = join(root, 'plugins'), effects = join(root, 'effects')
await mkdir(plugins)
await mkdir(effects)
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const script = fileURLToPath(new URL('./tests/vst3_host.mjs', import.meta.url)), windows = process.platform === 'win32'
const host = join(root, windows ? 'host.cmd' : 'host.sh')
await writeFile(host, windows ? `@"${process.execPath}" "${script}" %*\r\n` : `#!/bin/sh\nexec "${process.execPath}" "${script}" "$@"\n`)
await chmod(host, 0o755)
for (const name of ['Vocal Remover', 'Stem Isolator', 'Vocal Killer', 'Tap', 'Broken']) await writeFile(join(effects, name + '.vst3'), 'x')

// A voice in the middle over a bass, half a second for each word, after two seconds of nothing. See the host for the levels.
const tune = [60, 60, 67, 67, 69, 69, 67, 65, 65, 64, 64, 62, 62, 60, 67, 67, 65, 65, 64, 64], RATE = 22050, BASS = 98
const count = RATE * (2 + tune.length / 2 + 4), sound = Buffer.alloc(44 + count * 4)
sound.write('RIFF', 0); sound.writeUInt32LE(36 + count * 4, 4); sound.write('WAVEfmt ', 8); sound.writeUInt32LE(16, 16); sound.writeUInt16LE(1, 20); sound.writeUInt16LE(2, 22)
sound.writeUInt32LE(RATE, 24); sound.writeUInt32LE(RATE * 4, 28); sound.writeUInt16LE(4, 32); sound.writeUInt16LE(16, 34); sound.write('data', 36); sound.writeUInt32LE(count * 4, 40)
let turn = 0
for (let i = 0; i < count; i++) {
  const t = i / RATE, n = Math.floor((t - 2) * 2), into = (t - 2) * 2 - n, bass = Math.sin(t * 2 * Math.PI * BASS) * 0.12
  let voice = 0
  if (n >= 0 && n < tune.length) {
    turn += 440 * 2 ** ((tune[n] - 69) / 12) / RATE
    for (let k = 1; k < 9; k++) voice += Math.sin(turn * k * 2 * Math.PI) / k * 0.22
    voice *= Math.min(1, into * 14, (1 - into) * 14)
  }
  sound.writeInt16LE(Math.round((voice + bass) * 20000), 44 + i * 4); sound.writeInt16LE(Math.round((voice + bass * 0.4) * 20000), 46 + i * 4)
}
const song = join(root, '歌.wav')
await writeFile(song, sound)
const time = ms => `${String(Math.floor(ms / 60000)).padStart(2, '0')}:${String(Math.floor(ms / 1000) % 60).padStart(2, '0')}.${String(ms % 1000).padStart(3, '0')}`
const words = '一二三四五六七八九十甲乙丙丁戊己庚辛壬癸'
const row = (from, to) => `[${time(2000 + from * 500)}]` + [...words.slice(from, to)].map((w, i) => `<${time(2000 + (from + i) * 500)}>${w}`).join('') + `<${time(2000 + to * 500)}>`
await writeFile(join(root, '歌.lrc'), `${row(0, 10)}\n${row(10, 20)}`)

/// What the last plugin of the rack heard: how strong the voice and the bass are, and how late the song came.
const heard = async () => {
  const file = join(effects, 'tap.f32'), raw = await readFile(file), rate = +await readFile(file + '.rate', 'utf8')
  const all = new Float32Array(new Uint8Array(raw).buffer.slice(0, raw.length - raw.length % 8))
  const tone = (hz, from, len) => {
    let re = 0, im = 0
    const a = Math.round(from * rate), n = Math.round(len * rate)
    assert.ok((a + n) * 2 <= all.length, 'heard enough')
    for (let i = a; i < a + n; i++) { const w = .5 - .5 * Math.cos(2 * Math.PI * (i - a) / n), turn = 2 * Math.PI * hz * i / rate; re += all[i * 2] * w * Math.sin(turn); im += all[i * 2] * w * Math.cos(turn) }
    return { level: 4 * Math.hypot(re, im) / n, ms: -Math.atan2(im, re) / 2 / Math.PI / hz * 1000 }
  }
  const scale = 20000 / 32768, bass = tone(BASS, .5, 3), voice = tone(440 * 2 ** ((67 - 69) / 12), 3.1, .8)
  return { voice: voice.level / 0.22 / scale, bass: bass.level / 0.12 / scale, late: bass.ms }
}

const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LOCALAPPDATA: root, LX_VST3_HOST_PATH: host }
async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env, windowsHide: true })
  try {
    const [out] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const base = out.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async () => (await fetch(base + '/api/snapshot')).json()
    const cmd = async (name, args = {}, ok = true) => {
      const r = await (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd: name, ...args }) })).json()
      assert.equal(r.ok, ok, `${name} ${JSON.stringify(args)} ${r.error}`)
      return ok ? r.snapshot : r.error
    }
    const until = async (what, test, seconds = 30) => {
      let s
      for (const end = Date.now() + seconds * 1000; Date.now() < end;) { s = await state(); if (test(s)) return s; await sleep(60) }
      assert.fail(`${what}: ${JSON.stringify({ ...s.sing, lines: s.sing.lines.length })} ${JSON.stringify({ ...s.effects, plugins: s.effects.plugins.length })} ${s.status_message}`)
    }
    await cmd('set-volume', { volume: 0 })
    await check({
      state, cmd, until,
      sing: (op, args = {}, ok = true) => cmd('sing', { action: { op, ...args } }, ok),
      set: settings => cmd('options', { action: { op: 'set', settings } }),
      // From the start of the song, as the last plugin hears it.
      listen: async () => {
        const file = join(effects, 'tap.f32')
        await cmd('seek-ms', { position_ms: 0 })
        if (!(await state()).playback.playing) await cmd('toggle-play')
        for (const end = Date.now() + 20000; Date.now() < end; await sleep(100)) {
          const s = await state()
          if (s.playback.position_ms > 4300 && s.playback.position_ms < 9000 && (await stat(file)).size > 8 * RATE * 4) return heard()
        }
        assert.fail('nothing heard')
      },
    })
  } finally {
    const closed = once(child, 'exit')
    child.kill()
    await closed
  }
}
const near = (a, b, far, what) => assert.ok(Math.abs(a - b) <= far, `${what}: ${a} is not ${b}`)
const right = s => tune.filter((n, i) => {
  const l = s.sing.lines[Math.floor(i / 10)], w = l.words[i % 10]
  return l.notes.some(x => x.at < w.at + w.len && x.at + x.len > w.at + 100 && x.pitch === n)
}).length
const path = name => join(effects, name + '.vst3')

try {
  await run(async ({ state, cmd, until, sing, set, listen }) => {
    await cmd('import-local-paths', { paths: [song] })
    await cmd('play-track', { track_id: 'path:' + song })
    await until('lyrics', s => s.lyrics_lines.length === 2)
    assert.equal((await state()).sing.voice.enabled, true)
    await set({ lyric_view: 'sing', keep_position: false })
    await until('notes of the mix', s => s.sing.heard)
    assert.match(await sing('voice', { on: true }, false), /先选择/)
    assert.match(await sing('plugin', { path: path('Vocal Remover') }, false), /扫描/, 'only what a scan found')
    await cmd('vst3', { action: { op: 'add-folder', path: effects } })
    let s = await until('scan', s => !s.effects.scanning && s.effects.plugins.length >= 5, 90)
    assert.equal(s.sing.voice.path, '', 'none is chosen for the user')
    assert.match(await sing('plugin', { path: path('Broken') }, false), /扫描/)
    await cmd('vst3', { action: { op: 'add', path: path('Tap') } })
    await until('the rack', s => s.effects.active)
    let h = await listen()
    near(h.voice, 1, .1, 'voice of the song'); near(h.bass, 1, .05, 'bass'); near(h.late, 0, 1, 'start')
    console.log('the song itself is heard', h)

    // One that leaves the band when its switch is on, and is late as it says.
    await sing('plugin', { path: path('Vocal Remover') })
    s = await until('clean notes', s => s.sing.voice.clean && s.sing.voice.playing)
    assert.deepEqual([s.sing.voice.on, s.sing.voice.name, s.sing.voice.found, s.sing.voice.trouble], [true, 'Vocal Remover', 'band', false])
    near(s.sing.voice.latency_ms, 2000 / RATE * 1000, 1, 'its delay')
    assert.ok(right(s) >= 19, `${right(s)} of 20 notes`)
    h = await listen()
    near(h.voice, 0, .02, 'no voice'); near(h.bass, 1, .05, 'the band stays'); near(h.late, 0, 1, 'the delay is made up for')
    console.log('band', h, `${right(s)} of 20 notes`)

    // One that leaves the voice, and does not say how late it is.
    await sing('plugin', { path: path('Stem Isolator') })
    s = await until('the other kind', s => s.sing.voice.clean && s.sing.voice.playing && s.sing.voice.name === 'Stem Isolator')
    assert.equal(s.sing.voice.found, 'voice')
    near(s.sing.voice.latency_ms, 3000 / RATE * 1000, 1.5, 'the delay it kept quiet about')
    assert.ok(right(s) >= 19, `${right(s)} of 20 notes`)
    h = await listen()
    near(h.voice, 0, .06, 'no voice'); near(h.bass, 1, .06, 'the band stays'); near(h.late, 0, 1.5, 'the delay is made up for')
    console.log('voice', h, `${right(s)} of 20 notes`, s.sing.voice.latency_ms)

    // One that does nothing: the user is told, and the song goes on with the notes heard from the mix.
    await sing('plugin', { path: path('Vocal Killer') })
    s = await until('told about it', s => s.sing.voice.trouble)
    assert.match(s.sing.voice.state, /没有去掉人声/)
    assert.equal(s.sing.voice.clean, false)
    assert.ok(right(s) >= 18, 'the notes of the mix stay')
    console.log('useless one:', s.sing.voice.state)

    await sing('plugin', { path: path('Vocal Remover') })
    await until('back', s => s.sing.voice.clean && s.sing.voice.playing)
    // What the user sets in the window of the plugin is heard, listened to again, and kept.
    await sing('editor')
    s = await until('the voice let in by hand', s => s.sing.voice.trouble)
    h = await listen()
    near(h.voice, 1, .1, 'as the plugin gives it'); near(h.late, 0, 1, 'start')
    await sing('editor')
    s = await until('taken out by hand', s => s.sing.voice.clean && s.sing.voice.playing)
    assert.ok(right(s) >= 19, `${right(s)} of 20 notes`)
    console.log('follows the window of the plugin')
    await sing('voice', { on: false })
    await until('off', s => !s.sing.voice.playing)
    h = await listen()
    near(h.voice, 1, .1, 'the singer is back'); near(h.late, 0, 1, 'start')
    await sing('voice', { on: true })
    await until('on', s => s.sing.voice.clean && s.sing.voice.playing)
    // Only karaoke needs it. Elsewhere the song stays whole.
    await set({ lyric_view: 'scroll' })
    await until('left alone', s => !s.sing.voice.playing && s.sing.voice.on)
    h = await listen()
    near(h.voice, 1, .1, 'the whole song on other pages')
    await set({ lyric_view: 'sing' })
    await until('goes on when karaoke is back', s => s.sing.voice.playing)
    await cmd('toggle-plugin', { plugin_id: 'dsp.vst3-bridge' })
    await until('no plugins', s => !s.sing.voice.enabled)
    assert.match(await sing('voice', { on: true }, false), /插件中心/)
    await cmd('toggle-plugin', { plugin_id: 'dsp.vst3-bridge' })
    console.log('switched off and on')
  })
  await run(async ({ cmd, until, sing, set }) => {
    await cmd('play-track', { track_id: 'path:' + song })
    await set({ lyric_view: 'sing' })
    const s = await until('the choice', s => s.sing.voice.name === 'Vocal Remover')
    assert.deepEqual([s.sing.voice.on, s.sing.voice.found], [false, 'band'], 'the choice is kept, singing starts with the whole song')
    await sing('voice', { on: true })
    await until('works at once', s => s.sing.voice.playing && s.sing.voice.clean)
    console.log('kept over a restart')
  })
} finally {
  for (let i = 0; i < 20; i++, await sleep(250)) try { await rm(root, { recursive: true, force: true }); break } catch {}
}
