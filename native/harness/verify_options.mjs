// Choices about playing end to end: order of attempts, trying again, fetching the next song early,
// shuffling back, lyrics in traditional characters, and what is still there after a restart.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins'), music = join(root, 'music')
await mkdir(plugins)
await mkdir(music)
// Silence.
const silence = seconds => {
  const bytes = 16000 * seconds, wav = Buffer.alloc(44 + bytes)
  wav.write('RIFF', 0); wav.writeUInt32LE(36 + bytes, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
  wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(bytes, 40)
  return wav
}
const wav = silence(20)
// Twenty seconds of MP3 with 128 kbit/s.
const frame = Buffer.alloc(417)
frame.writeUInt32BE(0xfffb9000, 0)
const mp3 = Buffer.concat(Array(766).fill(frame))
await writeFile(join(music, '歌.wav'), silence(60))
await writeFile(join(music, '歌.lrc'), '[00:01.00]爱在西元前\n[00:05.00]听 love\n')

let base = '', asked = [], works = () => true, poor = () => false
const server = createServer((req, res) => {
  const [, kind, script, quality, id] = req.url.split('/')
  if (kind === 'script') {
    return res.end(`/**\n * @name ${script}\n */
const { EVENT_NAMES, on, send, request } = lx
on(EVENT_NAMES.request, ({ info }) => new Promise((done, fail) => {
  const place = '/${script}/' + info.type + '/' + info.musicInfo.songmid
  request('${base}/ask' + place, {}, (error, response) => error || response.statusCode !== 200 ? fail(new Error('没有')) : done('${base}/song' + place))
}))
const all = { type: 'music', actions: ['musicUrl'], qualitys: ['128k', '320k', 'flac'] }
send(EVENT_NAMES.inited, { sources: { kw: all, wy: all } })`)
  }
  if (kind === 'ask') {
    asked.push(`${script} ${quality} ${id}`)
    res.statusCode = works(script, quality, id) ? 200 : 404
    return res.end('{}')
  }
  const file = poor(script, quality, id) ? mp3 : wav
  res.writeHead(200, { 'Content-Type': file === mp3 ? 'audio/mpeg' : 'audio/wav', 'Content-Length': file.length })
  res.end(file)
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
base = `http://127.0.0.1:${server.address().port}`

const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }
async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async () => (await fetch(web + '/api/snapshot')).json()
    const post = async (path, body) => (await fetch(web + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const command = (cmd, args = {}) => post('/api/command', { cmd, ...args })
    const ok = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return r.snapshot }
    const set = settings => command('options', { action: { op: 'set', settings } })
    const until = async (what, test, seconds = 20) => {
      let s
      for (let i = 0; i < seconds * 20; i++) { s = await state(); if (test(s)) return s; await sleep(50) }
      assert.fail(`${what}: ${s.status_message} | ${asked.join(', ')} | ${JSON.stringify(s.playback.current_track)} ${s.playback.position_ms}`)
    }
    const mcp = async args => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_options', arguments: args } })).result.content[0].text)
    await check({ web, state, command, ok, set, until, mcp })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}
const song = n => ({ id: `kw_${n}`, name: `曲${n}`, singer: '人', interval: '00:20', source: 'kw', meta: { songId: n, albumName: '', picUrl: null, qualitys: [], _qualitys: { '128k': {}, '320k': {}, flac: {} } } })
const id = n => `id:kw_${n}`
const plays = n => s => s.playback.playing && !s.playback.loading && s.playback.current_track?.id === id(n)

try {
  await run(async ({ web, state, command, ok, set, until, mcp }) => {
    let s = await state()
    assert.deepEqual([s.options.steps, s.options.retries, s.options.keep_awake, s.options.window], [['script', 'quality', 'platform'], 1, true, null])
    for (const bad of [{ steps: ['next'] }, { what: 1 }, { retries: 'x' }]) assert.equal((await set(bad)).ok, false)
    await ok(command('set-volume', { volume: 0 }))
    for (const name of ['A', 'B']) await ok(command('import-lx-source-online', { url: `${base}/script/${name}` }))
    await until('scripts', s => s.sources.scripts.length === 2 && s.sources.scripts.every(x => x.phase === 'ready'))
    await ok(command('set-active-lx-source', { source_id: 'auto' }))
    const names = (await state()).sources.scripts.map(x => x.name)
    const [A, B] = names
    const file = { type: 'playListPart_v2', data: { id: 'x', name: '测试', list: [1, 2, 3, 4, 5].map(song) } }
    s = (await (await fetch(web + '/api/import-list', { method: 'POST', body: JSON.stringify(file) })).json()).snapshot
    const list = s.playlists.find(l => l.name === '测试').id
    s = await ok(command('open-playlist', { playlist_id: list }))
    assert.equal(s.tracks[0].platform_badge, '酷我')
    await ok(command('set-auto-skip-on-error', { enabled: false }))
    await ok(command('set-preferred-quality', { quality: 'flac' }))
    await ok(command('set-playback-mode', { index: 1 }))

    // Which source and quality come first.
    const tries = async (n, steps, works_) => {
      await ok(set({ steps, retries: 0, prepare_next: false }))
      works = works_
      asked = []
      await ok(command('play-track', { track_id: id(n) }))
    }
    const last = script => (s, q) => s === script && q === '128k'
    await tries(1, ['script', 'quality'], last(B))
    s = await until('song 1', plays(1))
    assert.deepEqual(asked, [`${A} flac 1`, `${B} flac 1`, `${A} 320k 1`, `${B} 320k 1`, `${A} 128k 1`, `${B} 128k 1`])
    await tries(2, ['quality', 'script'], last(B))
    s = await until('song 2', plays(2))
    assert.deepEqual(asked, [`${A} flac 2`, `${A} 320k 2`, `${A} 128k 2`, `${B} flac 2`, `${B} 320k 2`, `${B} 128k 2`])
    await tries(3, ['script'], last(B))
    s = await until('no song 3', s => !s.playback.loading && /没有/.test(s.status_message))
    assert.deepEqual(asked, [`${A} flac 3`, `${B} flac 3`])
    // Only one source is asked, and the whole song three times.
    await ok(set({ scripts: 1, steps: [], retries: 2 }))
    asked = []
    await ok(command('play-track', { track_id: id(4) }))
    s = await until('no song 4', s => asked.length >= 3 && !s.playback.loading && !/重试/.test(s.status_message))
    assert.deepEqual(asked, Array(3).fill(`${A} flac 4`))

    // A file that is less than promised only counts as none where that was chosen.
    await ok(set({ scripts: 0 }))
    works = () => true
    poor = script => script === A
    asked = []
    const strict = async (n, settings) => {
      await ok(set({ retries: 2, ...settings }))
      asked = []
      await ok(command('play-track', { track_id: id(n) }))
    }
    await strict(1, { steps: ['script', 'quality'], strict_quality: false })
    s = await until('poor song 1', plays(1))
    assert.deepEqual([asked, s.playback.quality_lowered], [[`${A} flac 1`], true])
    await strict(2, { strict_quality: true })
    s = await until('good song 2', plays(2))
    assert.deepEqual([asked, s.playback.quality_lowered], [[`${A} flac 2`, `${B} flac 2`], false])
    poor = (script, quality) => quality !== '128k'
    await strict(3, {})
    s = await until('lower song 3', plays(3))
    assert.deepEqual(asked, ['flac', '320k', '128k'].flatMap(q => [A, B].map(x => `${x} ${q} 3`)).slice(0, 5))
    poor = () => true
    await strict(4, { steps: ['script'] })
    s = await until('nothing good enough', s => /实际音质低于所选音质/.test(s.status_message))
    await sleep(300)
    assert.deepEqual(asked, [`${A} flac 4`, `${B} flac 4`])
    await strict(5, { steps: [] })
    await until('no other way', plays(5))
    poor = () => false
    await ok(set({ strict_quality: false }))

    // What was not to be had in the chosen quality is asked for again when that is chosen once more, and by itself
    // when another source comes in. The song goes on where it was.
    const free = { ...song(9), id: 'wy_9', source: 'wy' }, more = { type: 'playListPart_v2', data: { id: 'y', name: '补', list: [free] } }
    s = (await (await fetch(web + '/api/import-list', { method: 'POST', body: JSON.stringify(more) })).json()).snapshot
    await ok(command('open-playlist', { playlist_id: s.playlists.find(l => l.name === '补').id }))
    works = (script, quality) => quality === '128k'
    await ok(set({ prepare_next: false, scripts: 0, retries: 0, steps: ['script', 'quality'] }))
    await ok(command('play-track', { track_id: 'id:wy_9' }))
    await until('the low one', s => s.playback.playing && !s.playback.loading && s.playback.current_track?.id === 'id:wy_9')
    await ok(command('seek-ms', { position_ms: 6000 })); await until('further on', s => s.playback.position_ms >= 6000 && !s.playback.loading)
    works = () => true; asked = []
    await ok(command('set-preferred-quality', { quality: 'flac' }))
    // The words about the choice come before the song does.
    s = await until('asked again', s => asked.length && s.playback.playing && !s.playback.loading && s.playback.quality === '无损' && !s.playback.quality_lowered)
    assert.deepEqual(asked, [`${A} flac 9`]); assert.ok(s.playback.position_ms >= 6000, String(s.playback.position_ms))
    asked = []
    await ok(command('set-preferred-quality', { quality: 'flac' })); await sleep(300); assert.deepEqual(asked, [], 'it has that already')
    works = (script, quality) => script === 'C' || quality === '128k'
    await ok(command('play-track', { track_id: 'id:wy_9' })); await until('low again', s => asked.some(a => a.includes('128k')) && s.playback.playing && !s.playback.loading && /128K/.test(s.status_message))
    asked = []
    await ok(command('import-lx-source-online', { url: `${base}/script/C` }))
    await until('the new source is asked by itself', s => asked.includes('C flac 9') && s.playback.playing && !s.playback.loading)
    const third = (await state()).sources.scripts.find(x => x.name === 'C')
    await ok(command('toggle-plugin', { plugin_id: third.id }))
    await ok(command('set-active-lx-source', { source_id: 'auto' }))
    await ok(command('open-playlist', { playlist_id: list }))
    // The next song is there before this one ends, and is not asked for twice.
    works = () => true
    asked = []
    await ok(set({ prepare_next: true, scripts: 0, steps: ['script', 'quality'] }))
    await ok(command('play-track', { track_id: id(1) }))
    await until('next song asked for', () => asked.some(a => a.endsWith(' 2')))
    assert.equal((await state()).playback.current_track.id, id(1))
    await ok(command('seek-ms', { position_ms: 18500 }))
    s = await until('song 2 by itself', plays(2))
    assert.equal(asked.filter(a => a.endsWith(' 2')).length, 1)

    // Shuffled there and back.
    await ok(command('play-track', { track_id: id(3) }))
    await ok(command('set-playback-mode', { index: 2 }))
    const heard = [3]
    for (let i = 0; i < 4; i++) heard.push(+(await ok(command('next-track'))).playback.current_track.id.slice(6))
    assert.deepEqual([...heard].sort(), [1, 2, 3, 4, 5])
    assert.equal((await ok(command('prev-track'))).playback.current_track.id, id(heard[3]))
    assert.equal((await ok(command('prev-track'))).playback.current_track.id, id(heard[2]))
    assert.equal((await ok(command('next-track'))).playback.current_track.id, id(heard[3]))

    s = await ok(set({ show_platform: false }))
    assert.equal(s.tracks[0].platform_badge, '')
    const seen = await mcp({ op: 'set', settings: { keep_position: true, history: 3 } })
    assert.deepEqual([seen.options.keep_position, seen.options.history, seen.options.show_platform], [true, 3, false])

    await ok(command('set-volume', { volume: 3 }))
    await ok(command('set-muted', { muted: true }))
    await ok(command('play-track', { track_id: id(5) }))
    await until('song 5', plays(5))
    await ok(command('seek-ms', { position_ms: 12000 }))
    await until('there', s => s.playback.position_ms >= 12000)
    await sleep(900)
  })
  await run(async ({ web, command, state, ok, set, until }) => {
    let s = await state()
    assert.deepEqual([s.playback.current_track.id, s.active_playlist_title, s.playback.volume, s.playback.muted, s.playback.playing], [id(5), '测试', 3, true, false])
    assert.ok(s.playback.position_ms >= 12000, String(s.playback.position_ms))
    await ok(command('toggle-play'))
    s = await until('goes on', plays(5))
    assert.ok(s.playback.position_ms >= 12000, String(s.playback.position_ms))
    // The song that came from the list goes on with the list.
    await ok(command('set-playback-mode', { index: 1 }))
    assert.equal((await ok(command('next-track'))).playback.current_track.id, id(1))

    await ok(command('import-local-paths', { paths: [music] }))
    s = await until('local song', s => s.tracks.some(t => t.title === '歌'))
    await ok(command('play-track', { track_id: s.tracks.find(t => t.title === '歌').id }))
    s = await until('lyrics', s => s.lyrics_lines[0]?.text === '爱在西元前')
    // A page that already has every list gets none of them again.
    const lean = async have => (await fetch(web + '/api/snapshot?have=' + have)).json()
    let stamps, again
    // The song that just began may still enter the history between the two.
    for (let i = 0; i < 10 && again?.same.length !== Object.keys(stamps || {}).length; i++) {
      stamps = (await lean('none:0')).stamps
      again = await lean(Object.entries(stamps).map(e => e.join(':')).join(','))
    }
    assert.deepEqual(again.same, Object.keys(stamps))
    s = await ok(set({ traditional: true }))
    assert.deepEqual(s.lyrics_lines.map(l => l.text), ['愛在西元前', '聽 love'])
    s = await ok(command('options', { action: { op: 'reset' } }))
    assert.deepEqual([s.lyrics_lines[0].text, s.options.keep_position, s.options.retries], ['爱在西元前', false, 1])
  })
  console.log('options ok')
} finally {
  server.close()
  server.closeAllConnections()
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 })
}
