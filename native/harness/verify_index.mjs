// The user's own songs in a JSON list on a server, end to end: search, playing, lyrics, cover, download, limits.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readFile, rm } from 'node:fs/promises'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import zlib from 'node:zlib'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)

const rate = 44100, count = rate * 12, wav = Buffer.alloc(44 + count * 2)
wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8)
wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22); wav.writeUInt32LE(rate, 24)
wav.writeUInt32LE(rate * 2, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34)
wav.write('data', 36); wav.writeUInt32LE(count * 2, 40)
for (let i = 0; i < count; i++) wav.writeInt16LE(Math.round(Math.sin(i / 20) * 9000), 44 + i * 2)
const crc = t => { let c = ~0; for (const b of t) { c ^= b; for (let i = 0; i < 8; i++) c = c >>> 1 ^ (c & 1 ? 0xedb88320 : 0) } return ~c >>> 0 }
const chunk = (name, data) => { const b = Buffer.concat([Buffer.from(name), data]), out = Buffer.alloc(b.length + 8); out.writeUInt32BE(data.length, 0); b.copy(out, 4); out.writeUInt32BE(crc(b), b.length + 4); return out }
const head = Buffer.alloc(13); head.writeUInt32BE(8, 0); head.writeUInt32BE(8, 4); head[8] = 8; head[9] = 2
const png = Buffer.concat([Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'), chunk('IHDR', head), chunk('IDAT', zlib.deflateSync(Buffer.alloc(8 * 25))), chunk('IEND', Buffer.alloc(0))])

const asked = []
let songs
const server = http.createServer((q, r) => {
  asked.push(q.url)
  const path = decodeURIComponent(q.url.split('?')[0])
  const [type, body] = path === '/files/list.json' ? ['application/json', JSON.stringify(songs)] : path.endsWith('.wav') && !path.includes('gone') ? ['audio/wav', wav] : path.endsWith('.png') ? ['image/png', png] : path === '/bad.json' ? ['application/json', '{"a":1}'] : []
  if (!type) { r.statusCode = 404; return r.end('no') }
  const range = /bytes=(\d+)-(\d*)/.exec(q.headers.range || ''), data = Buffer.from(body)
  r.setHeader('Content-Type', type)
  if (!range) { r.setHeader('Content-Length', data.length); return r.end(data) }
  const from = +range[1], to = Math.min(range[2] ? +range[2] : data.length - 1, data.length - 1)
  r.writeHead(206, { 'Content-Range': `bytes ${from}-${to}/${data.length}`, 'Content-Length': to - from + 1 }); r.end(data.subarray(from, to + 1))
})
server.listen(0, '127.0.0.1'); await once(server, 'listening')
const site = `http://127.0.0.1:${server.address().port}`
songs = [
  { title: '晴天的索引', artist: '甲', album: '专辑一', relative_path: '甲/晴 天#1.wav', duration: 12, filesize: wav.length, format: 'wav', img: site + '/art/1.png', lyrics: '[00:00.50]第一句\n[00:03.00]第二句' },
  { filename: '乙 - 雨天.wav', duration: '12', download_url: site + '/elsewhere/rain.wav' },
  { title: '不见了', artist: '甲', relative_path: 'gone.wav', duration: 12 },
  ...Array.from({ length: 70 }, (_, i) => ({ title: `很多 ${i}`, artist: '丙', path: `many/${i}.wav`, duration: 12 })),
]

async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async() => (await fetch(web + '/api/snapshot')).json()
    const post = async(path, body) => (await fetch(web + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const command = (cmd, args = {}) => post('/api/command', { cmd, ...args })
    const ok = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return state() }
    const fails = async(promise, text) => { const r = await promise; assert.equal(r.ok, false); assert.match(r.error, text) }
    const until = async(what, test, seconds = 20) => {
      let s
      for (let i = 0; i < seconds * 10; i++) { s = await state(); if (test(s)) return s; await sleep(100) }
      assert.fail(`${what}: ${s.status_message} ${JSON.stringify([s.playback, s.search, s.downloads]).slice(0, 1500)}`)
    }
    const index = (url, token) => command('options', { action: { op: 'index', url, token } })
    const search = async(query, source = 'git') => { await ok(command('search-online', { query, source, search_lists: false })); return until('search ' + query, s => !s.catalog_loading && s.last_search_query === query) }
    await check({ web, state, command, ok, fails, until, index, search, post })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}
const platform = s => s.platforms.find(p => p.id === 'git')

try {
  await run(async({ web, state, command, ok, fails, until, index, search, post }) => {
    let s = await state()
    assert.ok(s.plugins.find(p => p.manifest.id === 'source.song-index').enabled)
    assert.equal(platform(s).enabled, false, 'no list, no platform')
    await fails(index('ftp://a/list.json'), /./)
    await fails(index('https://a.example/l.json?access_token=1'), /令牌/)
    await fails(index(site + '/files/list.json', 'secret'), /https/)

    // A token is never shown, and gone as soon as the server is another.
    s = await ok(index('https://a.example/l.json', 'top-secret'))
    assert.deepEqual([s.options.song_index, s.options.song_index_token], ['https://a.example/l.json', true])
    assert.ok(!JSON.stringify(s).includes('top-secret'))
    s = await ok(index('https://a.example/other.json'))
    assert.equal(s.options.song_index_token, true)
    s = await ok(command('options', { action: { op: 'set', settings: { song_index: 'https://evil.example/', animations: false } } }))
    assert.deepEqual([s.options.song_index, s.options.animations], ['https://a.example/other.json', false])
    s = await ok(index('https://b.example/other.json'))
    assert.equal(s.options.song_index_token, false)

    s = await ok(index(` ${site}/files/list.json `))
    assert.ok(platform(s).enabled)
    s = await search('甲 晴天')
    assert.deepEqual(s.tracks.map(t => [t.title, t.artist, t.album, t.platform_badge]), [['晴天的索引', '甲', '专辑一', '索引']])
    const [sunny] = s.tracks
    s = await search('很多')
    assert.equal(s.tracks.length, 30)
    assert.ok(s.search.more)
    await ok(command('search', { action: { op: 'more' } }))
    await until('the next page', s => s.tracks.length === 60)
    assert.equal((await search('没有这首')).tracks.length, 0)
    assert.equal(asked.filter(u => u.startsWith('/files/list.json')).length, 1, 'the list is read once')

    // Played, with what the list says about it.
    s = await search('晴天')
    await ok(command('set-volume', { volume: 0 }))
    await ok(command('play-track', { track_id: sunny.id }))
    s = await until('playing', s => s.playback.playing && s.playback.position_ms > 200)
    assert.ok(asked.some(u => decodeURIComponent(u) === '/files/甲/晴 天#1.wav'), asked.join('\n'))
    s = await until('lyrics', s => s.lyrics_lines.length === 2)
    assert.equal(s.lyrics_lines[0].text, '第一句')
    let cover
    for (let i = 0; i < 50 && cover !== 200; i++) { cover = (await fetch(`${web}/api/cover`)).status; await sleep(100) }
    assert.equal(cover, 200, 'cover')
    assert.ok(asked.includes('/art/1.png'))

    // An address of its own, and a file that is gone.
    s = await search('雨天')
    assert.equal(s.tracks[0].title, '乙 - 雨天')
    await ok(command('play-track', { track_id: s.tracks[0].id }))
    await until('playing the other', s => s.playback.playing && s.playback.current_track?.title === '乙 - 雨天' && s.playback.position_ms > 100)
    assert.ok(asked.includes('/elsewhere/rain.wav'))

    s = await search('晴天')
    await ok(command('download', { action: { op: 'add', track_ids: [s.tracks[0].id] } }))
    s = await until('downloaded', s => s.downloads[0]?.state === 'done')
    assert.ok((await readFile(s.downloads[0].path)).length >= wav.length)

    // An assistant can set it as well.
    const { result } = await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_options', arguments: { op: 'index', url: site + '/bad.json' } } })
    assert.equal(JSON.parse(result.content[0].text).options.song_index, site + '/bad.json')
    s = await search('晴')
    assert.match(s.status_message, /JSON/)
    await ok(index(site + '/files/list.json'))
  })
  await run(async({ state, command, ok, index, search }) => {
    let s = await state()
    assert.deepEqual([s.options.song_index, platform(s).enabled], [site + '/files/list.json', true])
    assert.equal((await search('晴天')).tracks.length, 1)
    s = await ok(command('toggle-plugin', { plugin_id: 'source.song-index' }))
    assert.equal(platform(s).enabled, false)
    s = await ok(index(''))
    assert.equal(s.options.song_index, '')
  })
  console.log('index ok')
} finally {
  server.close()
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
