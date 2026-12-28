// Singing along: the sheet of a song, its notes, and lyrics brought by the user.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-')), plugins = join(root, 'plugins')
await mkdir(plugins)
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))

// A voice in the middle over a bass, half a second for each word, after two seconds of nothing.
const tune = [60, 60, 67, 67, 69, 69, 67, 65, 65, 64, 64, 62, 62, 60, 67, 67, 65, 65, 64, 64], RATE = 22050
const count = RATE * (2 + tune.length / 2 + 1), sound = Buffer.alloc(44 + count * 4)
sound.write('RIFF', 0); sound.writeUInt32LE(36 + count * 4, 4); sound.write('WAVEfmt ', 8); sound.writeUInt32LE(16, 16); sound.writeUInt16LE(1, 20); sound.writeUInt16LE(2, 22)
sound.writeUInt32LE(RATE, 24); sound.writeUInt32LE(RATE * 4, 28); sound.writeUInt16LE(4, 32); sound.writeUInt16LE(16, 34); sound.write('data', 36); sound.writeUInt32LE(count * 4, 40)
let turn = 0
for (let i = 0; i < count; i++) {
  const t = i / RATE, n = Math.floor((t - 2) * 2), into = (t - 2) * 2 - n, bass = Math.sin(t * 2 * Math.PI * 98) * 0.12
  let voice = 0
  if (n >= 0 && n < tune.length) {
    turn += 440 * 2 ** ((tune[n] - 69 + 0.2 * Math.sin(t * 34)) / 12) / RATE
    for (let k = 1; k < 9; k++) voice += Math.sin(turn * k * 2 * Math.PI) / k * 0.22
    voice *= Math.min(1, into * 14, (1 - into) * 14)
  }
  sound.writeInt16LE(Math.round((voice + bass) * 20000), 44 + i * 4); sound.writeInt16LE(Math.round((voice + bass * 0.4) * 20000), 46 + i * 4)
}
const song = join(root, '歌.wav')
await writeFile(song, sound)
const time = ms => `${String(Math.floor(ms / 60000)).padStart(2, '0')}:${String(Math.floor(ms / 1000) % 60).padStart(2, '0')}.${String(ms % 1000).padStart(3, '0')}`
const words = '一二三四五六七八九十甲乙丙丁戊己庚辛壬癸'
// As other programs write the time of each word.
const line = (from, to) => `[${time(2000 + from * 500)}]` + [...words.slice(from, to)].map((w, i) => `<${time(2000 + (from + i) * 500)}>${w}`).join('') + `<${time(2000 + to * 500)}>`
await writeFile(join(root, '歌.lrc'), `[00:00.00]作词：某人\n${line(0, 10)}\n${line(10, 20)}`)
await writeFile(join(root, '另一份.lrc'), '[00:02.00]没有逐字时间的一行\n[00:07.00]第二行')

const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
try {
  const [out] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const base = out.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(base + '/api/snapshot')).json()
  const cmd = async (name, args = {}) => {
    const r = await (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd: name, ...args }) })).json()
    assert.equal(r.ok, true, `${name} ${r.error}`)
    return r.snapshot
  }
  const until = async (what, test, seconds = 30) => {
    let s
    for (const end = Date.now() + seconds * 1000; Date.now() < end;) { s = await state(); if (test(s)) return s; await sleep(60) }
    assert.fail(`${what}: ${JSON.stringify(s.sing).slice(0, 600)} ${s.status_message}`)
  }
  const set = settings => cmd('options', { action: { op: 'set', settings } })
  await cmd('set-volume', { volume: 0 })
  await cmd('import-local-paths', { paths: [song] })
  await cmd('play-track', { track_id: 'path:' + song })
  let s = await until('lyrics', s => s.lyrics_lines.length === 3)
  assert.deepEqual([s.sing.enabled, s.sing.lines.length], [true, 0], 'nothing to do while nobody sings')

  s = await set({ lyric_view: 'sing' })
  assert.equal(s.options.lyric_view, 'sing')
  s = await until('notes', s => s.sing.heard)
  const near = (a, b, far) => assert.ok(Math.abs(a - b) <= far, `${a} is not ${b}`)
  assert.equal(s.sing.lines.length, 2, 'without the credits')
  assert.equal(s.sing.by_word, true)
  assert.equal(s.lyrics_lines[1].text, words.slice(0, 10))
  s.sing.lines.forEach((l, i) => { near(l.at, 2000 + i * 5000, 150); near(l.end, 7000 + i * 5000, 150); assert.equal(l.words.length, 10) })
  const right = tune.filter((n, i) => {
    const l = s.sing.lines[Math.floor(i / 10)], w = l.words[i % 10]
    return l.notes.some(x => x.at < w.at + w.len && x.at + x.len > w.at + 100 && x.pitch === n)
  }).length
  assert.ok(right >= 18, `${right} of 20 notes`)
  console.log(`sheet with ${right} of 20 notes right`)

  // Lyrics that are moved take the notes along at once, and then get those that belong to them now.
  const first = s.sing.lines[0].notes[0].at
  s = await cmd('adjust-lyric-offset', { delta_ms: 200 })
  assert.equal(s.playback.lyric_offset_ms, 200)
  s = await until('notes along', s => s.sing.lines[0]?.notes.length && s.sing.lines[0].notes[0].at !== first, 2)
  near(s.sing.lines[0].notes[0].at, first + 200, 120)
  assert.equal(s.sing.heard, true, 'never without notes')
  await cmd('adjust-lyric-offset', { reset: true })
  await until('notes back', s => s.sing.lines[0]?.notes[0]?.at === first)
  console.log('notes move with the lyrics')

  // Another file of the user, without times of the words.
  s = await cmd('lyric-finder', { action: { op: 'import', path: join(root, '另一份.lrc') } })
  s = await until('sheet of the file', s => s.sing.lines.length === 2 && s.lyrics_lines[0]?.text.startsWith('没有') && s.sing.heard)
  assert.equal(s.lyric_finder.chosen, '另一份.lrc')
  assert.equal(s.sing.by_word, false)
  assert.ok(s.sing.lines[0].words.length >= 9 && s.sing.lines[0].notes.length > 3)
  s = await cmd('lyric-finder', { action: { op: 'write', text: '[00:03.00]拖进来的歌词', file: '拖入.lrc' } })
  s = await until('dropped lyrics', s => s.lyrics_lines[0]?.text === '拖进来的歌词' && s.sing.lines.length === 1)
  assert.equal(s.lyric_finder.chosen, '拖入.lrc')
  await cmd('lyric-finder', { action: { op: 'restore' } })
  await until('the usual lyrics', s => s.lyrics_lines.length === 3 && s.sing.lines.length === 2)
  console.log('lyrics of the user')

  await cmd('toggle-plugin', { plugin_id: 'lyrics.sing' })
  s = await until('off', s => !s.sing.enabled)
  assert.equal(s.sing.lines.length, 0)
  s = await cmd('toggle-plugin', { plugin_id: 'lyrics.sing' })
  await until('on again', s => s.sing.enabled && s.sing.heard)
  s = await set({ lyric_view: 'scroll' })
  await until('nothing kept', s => s.sing.lines.length === 0)
  console.log('switched off and on')
} finally {
  const closed = once(child, 'exit')
  child.kill()
  await closed
  await rm(root, { recursive: true, force: true })
}
