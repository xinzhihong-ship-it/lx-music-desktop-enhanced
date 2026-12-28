// Lyrics for a stream: the settings of the window and the page for the browser source.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-')), song = join(root, '歌.wav')
const wav = Buffer.alloc(44 + 8000 * 2 * 30)
wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40)
await writeFile(song, wav)
await writeFile(song.replace('.wav', '.lrc'), '[00:06.000]第一句\n[00:09.000]第二句\n[00:20.000]第三句\n[00:24.000]\n')
await mkdir(join(root, 'plugins'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NULL_AUDIO: '1', LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const command = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const live = async (query = '') => (await fetch(web + '/api/live?' + query)).json()
  const page = await fetch(web + '/live')
  assert.match(page.headers.get('content-type'), /text\/html/)
  const text = await page.text()
  assert.match(text, /background: transparent/)
  assert.match(text, /const Sing = /, 'draws like the page for singing along')
  let s = await live()
  assert.deepEqual([!!s.title, s.lines, s.playing], [true, [], false])

  assert.equal((await command('import-local-paths', { paths: [song] })).ok, true)
  const track = (await (await fetch(web + '/api/snapshot')).json()).tracks[0]
  assert.equal((await command('play-track', { track_id: track.id })).ok, true)
  for (let n = 0; n < 60 && !(s = await live()).lines.length; n++) await new Promise(done => setTimeout(done, 100))
  assert.deepEqual(s.lines.map(l => l.text), ['第一句', '第二句', '第三句'])
  assert.ok(s.lines.every(l => l.words.length && l.end > l.at && Buffer.from(l.text).subarray(l.words[0].from, l.words.at(-1).to).toString() === l.text))
  assert.ok(s.lines[1].end < 15000, 'the pause before the third line stays one')
  // Lyrics come once, the place in the song every time.
  const again = await live('have=' + s.key)
  assert.equal(again.lines, undefined)
  assert.ok(again.at >= s.at)
  assert.equal((await live('locale=en-US')).soon, s.soon)
  assert.equal((await command('activate-plugin', { plugin_id: 'language.en-us' })).ok, true)
  assert.doesNotMatch((await live()).soon, /[\u4e00-\u9fff]/)

  const set = settings => command('desktop-lyric', { action: { op: 'set', settings } })
  assert.equal((await set({ mode: 'live', backdrop: '#00FF00', size: 60, font: '宋体' })).ok, true)
  for (let n = 0; ; n++) {
    const sheet = (await (await fetch(web + '/api/snapshot')).json()).sing
    // The song is silent, so only the lines are there; asking for the page is what brings them.
    if (sheet.lines.length === 3) break
    assert.ok(n < 50, 'the sheet for singing along')
    await live(); await new Promise(done => setTimeout(done, 100))
  }
  s = await live('have=' + s.key)
  assert.equal(s.size, 60)
  assert.match(s.font, /^"宋体"/)
  await command('options', { action: { op: 'set', settings: { sing_words: 150, sing_band: 900 } } })
  s = await live('have=' + s.key)
  assert.deepEqual([s.words, s.tall], [150, 200], 'sizes of the words and the bars, within reason')
  for (const bad of [{ mode: 'stage' }, { backdrop: 'green' }]) assert.equal((await set(bad)).ok, false)
  const now = (await (await fetch(web + '/api/snapshot')).json()).desktop_lyric
  assert.deepEqual([now.mode, now.backdrop], ['live', '#00FF00'])
  console.log('live lyrics: page, lyrics once, language, settings')
} finally { child.kill(); await once(child, 'exit'); await rm(root, { recursive: true, force: true }) }
