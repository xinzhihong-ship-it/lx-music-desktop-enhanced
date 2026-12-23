// Downloads end to end: a song through a custom source, tags, cover and lyrics, naming, pause and
// resume, restart, conversion, settings that make no sense, plugins switched off, MCP.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, readdir, rm, stat, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins'), music = join(root, '我的 音乐')
await mkdir(plugins)

// Five seconds of a tone, 48 kHz, 16 bit, stereo.
const bytes = 48000 * 4 * 5
const wav = Buffer.alloc(44 + bytes)
wav.write('RIFF', 0); wav.writeUInt32LE(36 + bytes, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16)
wav.writeUInt16LE(1, 20); wav.writeUInt16LE(2, 22); wav.writeUInt32LE(48000, 24); wav.writeUInt32LE(192000, 28)
wav.writeUInt16LE(4, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(bytes, 40)
for (let i = 0; i < bytes / 2; i++) wav.writeInt16LE(Math.round(8000 * Math.sin((i >> 1) / 20)), 44 + i * 2)

let base = '', slow = false, broken = 0, most = 0, now = 0
const ranges = []
const server = createServer(async (req, res) => {
  if (req.url === '/index.js') {
    return res.end(`/**\n * @name 下载源\n */
const { EVENT_NAMES, on, send } = lx
on(EVENT_NAMES.request, async ({ source, info }) => '${base}/song/' + source + '/' + info.type)
send(EVENT_NAMES.inited, { sources: { wy: { type: 'music', actions: ['musicUrl'], qualitys: ['128k', '320k', 'flac'] } } })`)
  }
  if (broken > 0) { broken--; res.statusCode = 403; return res.end() }
  most = Math.max(most, ++now)
  ranges.push(req.headers.range)
  const from = Number(/bytes=(\d+)-/.exec(req.headers.range || '')?.[1] || 0)
  res.writeHead(from ? 206 : 200, { 'Content-Type': 'audio/wav', ETag: '"tone"', 'Content-Length': wav.length - from, ...(from ? { 'Content-Range': `bytes ${from}-${wav.length - 1}/${wav.length}` } : {}) })
  for (let at = from; at < wav.length && !res.destroyed; at += 65536) {
    res.write(wav.subarray(at, at + 65536))
    if (slow) await sleep(150)
  }
  res.end()
  now--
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
    const load = (op, args = {}) => command('download', { action: { op, ...args } })
    const ok = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return state() }
    const until = async (what, test, seconds = 25) => {
      let s
      for (let i = 0; i < seconds * 20; i++) {
        s = await state()
        const found = test(s)
        if (found) return found === true ? s : found
        await sleep(50)
      }
      assert.fail(`${what}: ${s.status_message} ${JSON.stringify(s.downloads)} ${JSON.stringify(s.transfers.conversions)}`)
    }
    const mcp = async args => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_downloads', arguments: args } })).result.content[0].text)
    await check({ web, state, command, load, ok, until, mcp })
  } finally {
    child.kill()
    await once(child, 'exit')
  }
}
const idle = s => s.downloads.length > 0 && s.downloads.every(t => ['done', 'failed'].includes(t.state)) && s

try {
  await run(async ({ state, command, load, ok, until }) => {
    let s = await state()
    assert.equal(s.downloads_dir, join(root, 'Downloads'))
    assert.deepEqual([s.transfers.settings.parallel, s.transfers.settings.name, s.transfers.formats.length], [3, '歌名 - 歌手', 6])
    for (const bad of [{ name: '歌手' }, { folder: 'x' }, { format: 'ape' }, { nothing: 1 }]) assert.equal((await load('set', { settings: bad })).ok, false)
    s = await ok(load('set', { settings: { folder: music, name: '歌手 - 歌名', parallel: 99, tag_lyrics: true, tag_translation: true, file_lyrics: true, file_words: true } }))
    assert.deepEqual([s.downloads_dir, s.transfers.settings.parallel], [music, 6])
    await ok(load('set', { settings: { parallel: 2 } }))
    assert.equal((await load('add', { track_ids: ['nope'] })).ok, false)

    await ok(command('import-lx-source-online', { url: base + '/index.js' }))
    await until('script ready', s => s.sources.scripts[0]?.phase === 'ready')
    await ok(command('search-online', { query: '海阔天空 Beyond', source: 'wy', search_lists: false }))
    s = await until('search', s => !s.catalog_loading && s.tracks.length > 5 && s)
    const ids = s.tracks.slice(0, 5).map(t => t.id)

    // A link that has run out is asked for again.
    broken = 1
    await ok(load('add', { track_ids: [ids[0]], quality: 'flac' }))
    s = await until('first song', idle)
    const [t] = s.downloads
    assert.deepEqual([t.state, t.quality, t.progress_pct, t.note], ['done', '无损', 100, ''])
    assert.match(basename(t.path), / - 海阔天空.*\.wav$/)
    const file = await readFile(t.path)
    assert.ok(file.includes('image/jpeg') || file.includes('image/png'), 'cover')
    assert.ok(file.includes('awlrc:') && file.length > wav.length, 'lyrics')
    const lrc = await readFile(t.path.replace(/wav$/, 'lrc'))
    assert.deepEqual([...lrc.subarray(0, 3)], [0xEF, 0xBB, 0xBF])
    assert.match(lrc.toString(), /\[00:\d\d\.\d+\].*[\s\S]*\[awlrc:/)
    assert.match((await load('add', { track_ids: [ids[0]], quality: 'flac' })).error, /已经下载/)
    // The same name in another quality stands beside it.
    await ok(load('add', { track_ids: [ids[0]], quality: '320k' }))
    s = await until('other quality', idle)
    assert.equal(s.downloads.length, 2)
    assert.notEqual(s.downloads[0].path, t.path)
    assert.ok(existsSync(t.path) && existsSync(s.downloads[0].path))
    await ok(command('set-volume', { volume: 0 }))
    await ok(load('play', { id: t.id }))
    s = await until('plays the file with its lyrics', s => s.playback.playing && s.lyrics_lines.length > 5 && s)
    const parts = /\[awlrc:([^\]]+)\]/.exec(lrc)[1].split(',').map(p => p.split(':')[0])
    assert.equal(s.lyrics_lines.some(l => l.words?.length > 1), parts.includes('awlrc'), `words: ${parts}`)
    if (parts.includes('tlrc')) assert.ok(s.lyrics_lines.some(l => l.translation), 'translation')
    console.log('retry, tags, cover, lyrics, names and playing ok')

    slow = true
    ranges.length = most = 0
    await ok(load('add', { track_ids: ids.slice(1, 5), quality: 'flac' }))
    await until('two at once', s => s.downloads.filter(t => t.state === 'running' && t.progress_pct > 10).length === 2)
    await ok(load('pause'))
    s = await until('paused', s => s.downloads.filter(t => t.state === 'paused').length === 4 && s)
    await sleep(400)
    assert.equal(most, 2)
    assert.ok(s.downloads.filter(t => t.progress_pct > 10).length >= 2)
  })
  await run(async ({ state, load, ok, until, command, mcp }) => {
    let s = await state()
    assert.equal(s.downloads.filter(t => t.state === 'paused').length, 4, 'still there after a restart')
    assert.equal(s.transfers.settings.name, '歌手 - 歌名')
    slow = false
    ranges.length = 0
    await ok(load('set', { settings: { convert: true, format: 'flac', delete_source: true, skip_existing: false } }))
    await ok(load('start'))
    s = await until('resumed', idle)
    assert.ok(ranges.some(r => /^bytes=[1-9]/.test(r || '')), `goes on in the middle: ${ranges}`)
    const songs = s.downloads.filter(t => t.path.endsWith('.flac'))
    assert.ok(songs.length >= 1 && s.downloads.every(t => t.state === 'done'), JSON.stringify(s.downloads))
    const flac = await readFile(songs[0].path)
    assert.ok(flac.subarray(0, 4).toString() === 'fLaC' && flac.includes('image/') && flac.includes('LYRICS=') && flac.length < wav.length, 'converted with tags')
    assert.equal((await readdir(music)).filter(f => f.includes('lxpart')).length, 0)
    console.log('pause, restart, resume and conversion after the download ok')

    const other = join(root, '转换')
    await writeFile(join(root, 'tone.wav'), wav)
    await ok(load('convert', { files: [join(root, 'tone.wav')], folder: other, format: 'mp3', delete_source: true }))
    await ok(load('convert', { files: [songs[0].path], folder: other, format: 'alac' }))
    s = await until('conversions', s => s.transfers.conversions.length === 2 && s.transfers.conversions.every(t => t.state === 'done') && s)
    assert.ok(!existsSync(join(root, 'tone.wav')) && existsSync(songs[0].path))
    assert.ok((await stat(join(other, 'tone.mp3'))).size > 150000)
    assert.equal((await load('convert', { files: [join(root, 'gone.wav')], format: 'mp3' })).ok, false)
    await writeFile(join(root, 'bad.wav'), 'no song')
    await ok(load('convert', { files: [join(root, 'bad.wav')], format: 'flac', delete_source: true }))
    s = await until('damaged file', s => s.transfers.conversions[0].state === 'failed' && s)
    assert.ok(existsSync(join(root, 'bad.wav')), 'the source of a failed one stays')
    await ok(load('remove-conversions'))
    s = await ok(load('clear'))
    assert.deepEqual([s.downloads.length, s.transfers.conversions.length], [0, 1])
    assert.ok(existsSync(songs[0].path))
    console.log('conversions ok')

    const said = await mcp({ op: 'set', settings: { parallel: 1 } })
    assert.deepEqual([said.settings.parallel, said.folder], [1, music])
    await ok(command('toggle-plugin', { plugin_id: 'dsp.wav-converter' }))
    assert.match((await load('convert', { files: [songs[0].path], format: 'mp3' })).error, /停用/)
    s = await ok(command('toggle-plugin', { plugin_id: 'integration.downloader' }))
    assert.deepEqual(s.downloads, [])
    assert.match((await load('add')).error, /停用/)
    console.log('MCP and switched off plugins ok')
  })
} finally {
  server.close(); server.closeAllConnections()
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
}
