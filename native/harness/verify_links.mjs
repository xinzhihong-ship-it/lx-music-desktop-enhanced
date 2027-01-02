// Links and start options end to end: searching, playing, playlists, the player, the start options,
// and the proxy that everything outside this network goes through.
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
const silence = seconds => {
  const bytes = 16000 * seconds, wav = Buffer.alloc(44 + bytes)
  wav.write('RIFF', 0); wav.writeUInt32LE(36 + bytes, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
  wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(bytes, 40)
  return wav
}
for (const n of ['a', 'b', 'c']) await writeFile(join(music, n + '.wav'), silence(60))

// A custom source, and a proxy that notes who is asked for and refuses.
const asked = [], through = []
const server = createServer((req, res) => {
  if (req.url === '/script') {
    return res.end(`/**\n * @name A\n */
const { EVENT_NAMES, on, send } = lx
on(EVENT_NAMES.request, async ({ info }) => { if (!info.musicInfo.hash) throw new Error('no hash'); return '${base}/song/' + info.musicInfo.hash + '/' + info.type })
send(EVENT_NAMES.inited, { sources: { kg: { type: 'music', actions: ['musicUrl'], qualitys: ['128k', '320k'] } } })`)
  }
  asked.push(req.url)
  const wav = silence(20)
  res.writeHead(200, { 'Content-Type': 'audio/wav', 'Content-Length': wav.length })
  res.end(wav)
})
const proxy = createServer((req, res) => { through.push(req.url); res.writeHead(502); res.end() })
proxy.on('connect', (req, socket) => { through.push(req.url); socket.on('error', () => {}); socket.end('HTTP/1.1 502 Bad Gateway\r\n\r\n') })
for (const s of [server, proxy]) { s.listen(0, '127.0.0.1'); await once(s, 'listening') }
const base = `http://127.0.0.1:${server.address().port}`, proxyAt = `127.0.0.1:${proxy.address().port}`

const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }
async function run(args, check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins, ...args], { env, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async () => (await fetch(web + '/api/snapshot')).json()
    const post = async (path, body) => (await fetch(web + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const command = (cmd, args = {}) => post('/api/command', { cmd, ...args })
    const ok = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return r.snapshot }
    const open = link => command('open-link', { link })
    const until = async (what, test, seconds = 25) => {
      let s
      for (let i = 0; i < seconds * 20; i++) { s = await state(); if (test(s)) return s; await sleep(50) }
      assert.fail(`${what}: ${s.status_message} | ${asked.join(', ')} | ${JSON.stringify(s.playback.current_track)}`)
    }
    const mcp = async (name, args) => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } })).result.content[0].text)
    await check({ state, command, ok, open, until, mcp })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}
const data = v => '?data=' + encodeURIComponent(JSON.stringify(v))
const shown = title => s => s.playback.playing && !s.playback.loading && s.playback.current_track?.title === title

try {
  await run([music], async ({ state, command, ok, open, until, mcp }) => {
    await ok(command('set-volume', { volume: 0 }))
    await ok(command('import-lx-source-online', { url: base + '/script' }))
    await until('script', s => s.sources.scripts[0]?.phase === 'ready')

    // Everything in the link itself, in the form older programs send.
    const song = { source: 'kg', name: '链接 &amp; 歌', singer: '人', songmid: 77, hash: 'ABCD', albumName: '', interval: '00:20', types: [{ type: '320k', size: '1M' }, { type: '128k', size: '1M' }] }
    await ok(open('lxmusic://music/play' + data(song)))
    let s = await until('song of the link', shown('链接 & 歌'))
    assert.ok(asked.some(u => u.startsWith('/song/ABCD/')), asked.join())

    // The player.
    await ok(open('lxmusic://player/pause'))
    await until('paused', s => !s.playback.playing)
    await ok(open('lxmusic://player/pause'))
    await ok(open('lxmusic://player/play'))
    await until('plays', s => s.playback.playing)
    await ok(open('lxmusic://player/collect'))
    s = await ok(open('lxmusic://player/collect'))
    assert.equal(s.playlists.find(l => l.id === 'native:favorites').count, 1)
    s = await ok(open('lxmusic://player/uncollect'))
    assert.equal(s.playlists.find(l => l.id === 'native:favorites').count, 0)

    // One of the own lists, from the second song on.
    s = await ok(command('lists', { action: { op: 'add-files', list_id: 'native:default', paths: [music] } }))
    const own = s.playlists.find(l => l.count === 3)
    await ok(open(`-play=type=songList&source=myList&name=${own.name}&index=2`))
    await until('second song', s => s.playback.playing && s.playback.current_track.title === s.tracks[1]?.title && s.tracks.length === 3)
    await ok(open('lxmusic://player/skipNext'))
    await until('third song', s => s.playback.current_track.title === s.tracks[2].title)

    for (const bad of ['http://a/', 'lxmusic://x/y', 'lxmusic://music/play' + data({ ...song, source: 'xx' }), 'lxmusic://songlist/open/kw', '-play=type=songList&source=myList&name=没有']) {
      const r = await open(bad)
      assert.equal(r.ok, false, bad)
      assert.ok(r.error.length > 4, r.error)
    }
    await ok(command('toggle-plugin', { plugin_id: 'integration.links' }))
    assert.match((await open('lxmusic://player/pause')).error, /停用/)
    await ok(command('toggle-plugin', { plugin_id: 'integration.links' }))
    console.log('songs, lists and the player')

    // From the platforms.
    await mcp('lx_open_link', { link: 'lxmusic://music/search/kw/' + encodeURIComponent('孤勇者') })
    s = await until('search', s => !s.catalog_loading && s.tracks.length > 5 && s.last_search_query === '孤勇者')
    assert.equal(s.last_search_source, 'kw')
    await ok(open('lxmusic://songlist/play/kw/1082685104/2'))
    s = await until('online list', s => !s.catalog_loading && s.tracks.length > 2 && s.active_playlist_id.startsWith('shared:kw'))
    assert.equal(s.playback.current_track.title, s.tracks[2].title)
    // Something else opened meanwhile: the list does not start to play.
    await ok(open('lxmusic://songlist/play/kw/1082685104/3'))
    await ok(command('open-playlist', { playlist_id: own.id }))
    await sleep(2500)
    assert.notEqual((await state()).playback.current_track.title, s.tracks[3].title)
    await ok(open('lxmusic://music/searchPlay' + data({ name: '孤勇者', singer: '陈奕迅', playLater: true })))
    await until('later', s => s.playback.queue_count === 1 || s.playlists.find(l => l.id === 'native:queue')?.count === 1)
    await ok(open('lxmusic://music/searchPlay/' + encodeURIComponent('孤勇者-陈奕迅')))
    await until('found song', s => s.playback.current_track?.title.includes('孤勇者'))
    console.log('searches and lists of the platforms')

    // The proxy.
    const set = settings => command('options', { action: { op: 'set', settings } })
    assert.equal((await set({ proxy_on: true })).ok, false)
    assert.equal((await set({ proxy: 'socks5://127.0.0.1:1' })).ok, false)
    s = await ok(set({ proxy: `http://${proxyAt}/`, proxy_on: true }))
    assert.equal(s.options.proxy, proxyAt)
    await ok(open('lxmusic://music/search/kw/x'))
    await until('refused', s => !s.catalog_loading)
    assert.ok(through.length > 0 && through.every(u => !u.includes('127.0.0.1')), through.join())
    // What is on this computer is asked directly.
    asked.length = 0
    await ok(open('lxmusic://music/play' + data({ ...song, name: '近', hash: 'EF01', songmid: 78 })))
    await until('song next door', shown('近'))
    assert.ok(asked.length && through.every(u => !u.includes(base.slice(7))))
    await ok(set({ proxy_on: false }))
    // Something may still be on its way.
    await sleep(700)
    through.length = 0
    await ok(open('lxmusic://music/search/kw/' + encodeURIComponent('晴天')))
    await until('direct again', s => !s.catalog_loading && s.tracks.length > 5)
    assert.equal(through.length, 0)
    console.log('proxy')
  })
  // Both as start options.
  await run(['-search=晴天', '-proxy-server=http://' + proxyAt], async ({ until }) => {
    await until('search at the start', s => !s.catalog_loading && s.last_search_query === '晴天')
    assert.ok(through.length > 0)
    console.log('start options')
  })
} finally {
  server.close(); proxy.close(); server.closeAllConnections(); proxy.closeAllConnections()
  await rm(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
}
