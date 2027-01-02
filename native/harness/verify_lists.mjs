// Playlists end to end: several songs at once, order, doubles, lists of a platform, files, restart, MCP.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { gunzipSync } from 'node:zlib'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)
const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }

async function run(check, home = root, more = {}) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(home, 'plugins')], { env: { ...env, LX_NATIVE_DATA_DIR: home, APPDATA: home, ...more }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async() => (await fetch(web + '/api/snapshot')).json()
    const post = async(path, body) => (await fetch(web + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const command = (cmd, args = {}) => post('/api/command', { cmd, ...args })
    const lists = (op, args = {}) => command('lists', { action: { op, ...args } })
    const ok = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return r.snapshot }
    const fails = async(promise, text) => { const r = await promise; assert.equal(r.ok, false); assert.match(r.error, text) }
    const until = async(what, test, seconds = 20) => {
      let s
      for (let i = 0; i < seconds * 20; i++) { s = await state(); if (test(s)) return s; await sleep(50) }
      assert.fail(`${what}: ${s.status_message}`)
    }
    const mcp = async args => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_lists', arguments: args } })).result.content[0].text)
    const tool = async(name, args) => { const r = await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }); return r.error?.message ?? r.result.content[0].text }
    await check({ web, state, command, lists, ok, fails, until, mcp, tool, post })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}
const song = (id, name, singer, interval, album = '') => ({ id: `wy_${id}`, name, singer, interval, source: 'wy', meta: { songId: id, albumName: album, picUrl: null } })
const songs = [
  song(1, '晴天', '周杰伦', '04:29'), song(2, 'Track 10', 'b', '03:00'), song(3, '爱在西元前', '周杰伦', '03:54'),
  song(4, 'track 9', 'a', '1:00:03'), song(5, '晴天 (Live)', '周杰伦、阿信', '05:00'),
]
const names = s => s.tracks.map(t => t.title)
const id = n => `id:wy_${n}`
const find = (s, name) => s.playlists.find(l => l.name === name)

/** Every list of the library can be emptied; nothing but the entries goes. Names of the songs to play next. */
async function emptied() {
  const home = join(root, 'emptied')
  await mkdir(join(home, 'plugins'), { recursive: true })
  const silence = Buffer.alloc(44 + 44100 * 2 * 20)
  silence.write('RIFF', 0); silence.writeUInt32LE(silence.length - 8, 4); silence.write('WAVEfmt ', 8); silence.writeUInt32LE(16, 16); silence.writeUInt16LE(1, 20); silence.writeUInt16LE(1, 22)
  silence.writeUInt32LE(44100, 24); silence.writeUInt32LE(88200, 28); silence.writeUInt16LE(2, 32); silence.writeUInt16LE(16, 34); silence.write('data', 36); silence.writeUInt32LE(silence.length - 44, 40)
  const files = ['a.wav', 'b.wav', 'c.wav'].map(f => join(home, f))
  for (const f of files) await writeFile(f, silence)
  const sum = async f => createHash('sha256').update(await readFile(f)).digest('hex')
  const before = await Promise.all(files.map(sum))
  let kept
  await run(async({ web, state, command, lists, ok, fails, until, tool, post }) => {
    let s = await state()
    // Both are there while nothing is in them. The interface leaves them out of the sidebar.
    assert.deepEqual(s.playlists.map(l => [l.id, l.name, l.count]), [['native:favorites', '我喜欢', 0], ['native:default', '试听列表', 0], ['native:history', '最近播放', 0], ['native:queue', '下一首播放', 0]])
    await fails(command('create-playlist', { name: '下一首播放' }), /同名/)
    await ok(command('create-playlist', { name: '自建' }))
    s = await state()
    const own = find(s, '自建').id
    await fails(command('rename-playlist', { playlist_id: own, new_name: '下一首播放' }), /同名/)
    s = await ok(lists('add-files', { list_id: own, paths: files }))
    s = await ok(command('open-playlist', { playlist_id: own }))
    const ids = s.tracks.map(t => t.id)
    assert.equal(ids.length, 3)
    // Links with the old name go on.
    await ok(lists('queue', { track_ids: ids.slice(0, 1) }))
    assert.match((await state()).status_message, /已加入「下一首播放」：/)
    const old = name => command('open-link', { link: `-play=type=songList&source=myList&name=${name}` })
    for (const name of ['待播清单', '下一首播放']) { s = await ok(old(name)); assert.equal(s.active_playlist_id, 'native:queue', name) }
    await ok(command('create-playlist', { name: '待播清单' }))
    s = await state()
    const same = s.playlists.find(l => l.name === '待播清单').id
    await ok(command('open-playlist', { playlist_id: own }))
    await ok(lists('add', { list_id: same, track_ids: ids }))
    s = await ok(old('待播清单'))
    assert.equal(s.active_playlist_id, same, 'a list of the user with that name comes first')
    await ok(command('delete-playlist', { playlist_id: same }))

    // Playing takes a song out of the ones to play next, and puts it into history.
    await ok(command('open-playlist', { playlist_id: own }))
    await ok(lists('clear', { list_id: 'native:queue' }))
    await ok(command('play-track', { track_id: ids[0] }))
    await ok(lists('queue', { track_ids: [ids[2]] }))
    assert.equal(find(await state(), '下一首播放').count, 1)
    // Its page is open while it empties itself.
    await ok(command('open-playlist', { playlist_id: 'native:queue' }))
    await ok(command('next-track'))
    s = await until('the queued song plays', s => s.playback.current_track?.id === ids[2] && find(s, '下一首播放').count === 0 && s.tracks.length === 0)
    assert.equal(s.active_playlist_id, 'native:queue')
    s = await until('history knows it', s => find(s, '最近播放').count >= 1)

    // The user is told first, also by a program.
    await ok(command('open-playlist', { playlist_id: own }))
    await ok(lists('queue', { track_ids: ids.slice(0, 2) }))
    for (const [name, args] of [['lx_lists', { op: 'clear', list_id: own }], ['lx_lists', { op: 'clear', list_id: own, user_agreed: false }], ['lx_lists', { op: 'clear', list_id: own.slice(7) }]]) assert.match(await tool(name, args), /「自建」会移除 3 首歌曲.*user_agreed=true/)
    assert.match(await tool('lx_play_queue', { op: 'clear-later' }), /「下一首播放」会移除 2 首歌曲.*user_agreed=true/)
    s = await state()
    assert.deepEqual([find(s, '自建').count, find(s, '下一首播放').count], [3, 2])
    const described = await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/list' })
    assert.doesNotMatch(JSON.stringify(described).replaceAll('(once 「待播清单」)', ''), /待播|启动时自动更新/)

    // A filter hides songs, emptying takes all of them. What plays goes on, and nothing comes after it.
    await ok(lists('add', { list_id: 'native:favorites', track_ids: ids }))
    await ok(lists('add', { list_id: 'native:default', track_ids: ids }))
    await ok(lists('clear', { list_id: 'native:queue' }))
    for (const list of ['native:favorites', own, 'native:default', 'native:history']) {
      s = await ok(command('open-playlist', { playlist_id: list }))
      const first = s.tracks[0].id
      await ok(command('play-track', { track_id: first }))
      s = await until(list + ' plays', s => s.playback.current_track?.id === first && s.playback.playing)
      await ok(command('filter-current-playlist', { keyword: 'a' }))
      const others = Object.fromEntries((await state()).playlists.filter(l => l.id !== list && l.id !== 'native:history').map(l => [l.id, l.count]))
      const r = await lists('clear', { list_id: list })
      assert.equal(r.ok, true, r.error)
      s = r.snapshot
      assert.match(r.message, /^已清空「[^」]+」$/, 'nothing about a platform')
      assert.deepEqual([s.playlists.find(l => l.id === list).count, s.tracks.length, s.active_playlist_id], [0, 0, list])
      assert.deepEqual(Object.fromEntries(s.playlists.filter(l => l.id in others).map(l => [l.id, l.count])), others, 'other lists keep their songs')
      assert.deepEqual([s.playback.current_track.id, s.playback.playing], [first, true])
      for (let i = 0; i < 2; i++) await ok(command('next-track'))
      s = await state()
      assert.deepEqual([s.playback.current_track.id, s.playback.playing], [first, true], 'the song goes on, there is no next one')
      if (list !== 'native:history') await ok(command('open-playlist', { playlist_id: 'native:history' }))
      await ok(command('open-playlist', { playlist_id: 'native:favorites' }))
      if (list === 'native:favorites') await ok(lists('add-files', { list_id: list, paths: files }))
    }
    assert.match(await tool('lx_lists', { op: 'clear', list_id: 'native:favorites', user_agreed: true }), /已清空「我喜欢」/)
    s = await state()
    assert.deepEqual([find(s, '我喜欢').count, s.playlists.length], [0, 5])
    s = await ok(lists('add-files', { list_id: own, paths: files }))
    await ok(command('open-playlist', { playlist_id: own }))
    await ok(lists('queue', { track_ids: ids }))
    const all = JSON.parse(gunzipSync(Buffer.from(await (await fetch(web + '/api/export-list')).arrayBuffer())))
    assert.ok(all.data.some(l => l.name === '待播清单') && !all.data.some(l => l.name === '下一首播放'), 'backups keep the name they had')
    kept = own
  }, home, { LX_NULL_AUDIO: '1' })
  assert.deepEqual(await Promise.all(files.map(sum)), before, 'the files are as they were')
  const db = new DatabaseSync(join(home, 'library.sqlite'), { readOnly: true })
  try { assert.equal(db.prepare("SELECT name FROM albums WHERE id='queue'").get().name, '待播清单') } finally { db.close() }
  await run(async({ state }) => {
    const s = await state()
    assert.deepEqual([find(s, '下一首播放').count, s.playlists.find(l => l.id === kept).count], [3, 3])
  }, home, { LX_NULL_AUDIO: '1' })
  console.log('lists: emptying, names and files are right')
}

/** Lists that follow a platform, which is a proxy of this script: charts of Kugou come over plain http, everything else is refused. */
/** The first page keeps to one list, whatever is opened, and songs that are tried go into it when that is wanted. */
async function atHome() {
  const home = join(root, 'home'), files = [], silence = Buffer.alloc(44 + 88200 * 20)
  await mkdir(join(home, 'plugins'), { recursive: true })
  silence.write('RIFF', 0); silence.writeUInt32LE(silence.length - 8, 4); silence.write('WAVEfmt ', 8); silence.writeUInt32LE(16, 16); silence.writeUInt16LE(1, 20); silence.writeUInt16LE(1, 22)
  silence.writeUInt32LE(44100, 24); silence.writeUInt32LE(88200, 28); silence.writeUInt16LE(2, 32); silence.writeUInt16LE(16, 34); silence.write('data', 36); silence.writeUInt32LE(silence.length - 44, 40)
  // The freshly liked song at index 20 can become the first recent song.
  // It must still be playing at restart, not advance into the waiting queue.
  const lastLiked = 20
  const short = Buffer.from(silence.subarray(0, 44 + 88200))
  short.writeUInt32LE(short.length - 8, 4); short.writeUInt32LE(short.length - 44, 40)
  for (let i = 0; i < 35; i++) { files.push(join(home, `${10 + i}.wav`)); await writeFile(files[i], i < 3 || i === lastLiked ? silence : short) }
  const see = s => [s.home.list_id, s.home.title, s.home.count, s.home.tracks.length], tried = ['native:default', '试听列表', 35, 30]
  await run(async({ state, command, lists, ok, fails, until, tool }) => {
    assert.deepEqual(see(await state()), ['native:default', '试听列表', 0, 0])
    await ok(lists('add-files', { list_id: 'native:favorites', paths: files.slice(0, 2) }))
    assert.deepEqual(see(await state()), ['native:favorites', '我喜欢', 2, 2], 'while nothing was tried')
    await ok(lists('add-files', { list_id: 'native:default', paths: files }))
    let s = await state()
    assert.deepEqual(see(s), tried)
    const [first, second] = s.home.tracks.map(t => t.id)
    await ok(command('open-playlist', { playlist_id: 'native:favorites' }))
    await ok(lists('play', { list_id: s.home.list_id, track_id: second }))
    s = await until('it plays', s => s.playback.playing)
    assert.deepEqual([s.playback.current_track.id, s.active_playlist_id, s.recent.length], [second, 'native:favorites', 1])
    await ok(command('open-playlist', { playlist_id: 'native:history' }))
    assert.deepEqual(see(await state()), tried, 'all recent songs are open')
    // Songs of the first page that are not in the open list.
    const last = s.home.tracks[lastLiked].id
    await fails(command('play-track', { track_id: last }), /未在当前列表/)
    await ok(lists('queue', { track_ids: [first, last] }))
    s = await ok(command('toggle-like', { track_id: last }))
    assert.deepEqual([s.home.tracks[lastLiked].liked, find(s, '我喜欢').count, find(s, '下一首播放').count], [true, 3, 2])
    const hidden = s.home.tracks[25].id
    s = await ok(command('toggle-dislike', { track_id: hidden }))
    assert.deepEqual(see(s), tried, 'the next one comes up for a hidden one'); assert.ok(!s.home.tracks.some(t => t.id === hidden))
    await ok(command('play-all', { shuffle: false, list_id: 'native:favorites' }))
    s = await until('the other list', s => s.playback.playing && s.playback.list.id === 'native:favorites')
    assert.deepEqual([s.playback.current_track.id, s.playback.list.len], [last, 3], 'the song liked last is the first')
    assert.equal(s.active_playlist_id, 'native:history')
    await fails(command('play-all', { list_id: 'chart:1' }), /不存在/)
    await fails(command('play-all', { list_id: 'native:gone' }), /歌单不存在/)
    await tool('lx_play_queue', { op: 'play-all', list_id: 'native:default' })
    s = await until('the list of the AI', s => s.playback.playing && s.playback.current_track.id === s.home.tracks[0].id)

    // A song of a platform.
    const page = async(n, title) => { await ok(command('ui', { action: { op: 'songs', title, songs: [song(n, title, '甲', '03:00')] } })); return until(title, s => s.active_playlist_title === title && s.tracks.length === 1) }
    s = await page(71, '没有要求'); assert.equal(s.options.keep_tried, false)
    await command('play-track', { track_id: id(71) }); assert.equal((await state()).home.count, 35, 'not asked for')
    await ok(command('options', { action: { op: 'set', settings: { keep_tried: true } } }))
    await page(72, '试听一下'); assert.equal((await state()).home.count, 35, 'opening is not playing')
    await command('play-track', { track_id: id(72) })
    s = await until('it is kept', s => s.home.count === 36); assert.ok(s.home.tracks.some(t => t.id === id(72)))
    await command('play-track', { track_id: id(72) }); assert.equal((await state()).home.count, 36, 'once')
    await ok(command('open-playlist', { playlist_id: 'native:favorites' }))
    await command('play-track', { track_id: (await state()).tracks[0].id }); assert.equal((await state()).home.count, 36, 'own songs are in the library')
    await until('the liked song is in history', s => s.recent[0]?.id === last && s.playback.playing)
    await ok(lists('play', { list_id: 'native:history', track_id: last }))
    await until('the history song is still playing', s => s.playback.playing && s.playback.list.id === 'native:history'
      && s.playback.current_track.id === last && s.playback.position_ms >= 1200)
  }, home, { LX_NULL_AUDIO: '1' })
  await run(async({ state, command, ok, fails }) => {
    let s = await state()
    assert.deepEqual([s.active_playlist_id, s.home.list_id, s.home.count, s.options.keep_tried], ['native:history', 'native:default', 36, true], 'the last song came from the recent ones')
    s = await ok(command('toggle-plugin', { plugin_id: 'library.native-sqlite' }))
    assert.deepEqual(see(await state()), ['', '', 0, 0])
    await fails(command('play-all', { list_id: 'native:default' }), /曲库插件已停用/)
  }, home, { LX_NULL_AUDIO: '1' })
}
async function followed() {
  const home = join(root, 'followed')
  await mkdir(join(home, 'plugins'), { recursive: true })
  const asked = [], strange = []
  let sent = [1, 2, 3, 4, 5], delay = 0, status = 200, twins = false
  const item = i => ({ hash: 'H' + i, audio_id: i, songname: 'P' + (twins && i === 2 ? 1 : i), singername: '甲', album_name: 'x', album_id: '1', duration: 200, filesize: 1000 })
  const fake = createServer(async(req, res) => {
    if (!req.url.includes('/rank/song')) { strange.push(req.method + ' ' + req.url); res.writeHead(502); return res.end() }
    asked.push([req.method, new URL(req.url).searchParams.get('rankid')])
    const [songs, code] = [sent, status]
    await sleep(delay)
    res.writeHead(code, { 'Content-Type': 'application/json' })
    res.end(code === 200 ? JSON.stringify({ data: { total: songs.length, info: songs.map(item) } }) : 'no')
  })
  fake.on('connect', (req, socket) => socket.end('HTTP/1.1 502 no\r\n\r\n'))
  fake.listen(0, '127.0.0.1')
  await once(fake, 'listening')
  const more = { LX_NULL_AUDIO: '1', LX_PROXY: '127.0.0.1:' + fake.address().port }
  const stopped = /已停止和平台同步，想恢复可在菜单里重新勾选/
  const list = (s, name = '榜单') => find(s, name)
  const mark = (s, name) => [list(s, name).count, list(s, name).follow]
  const still = s => !s.playlists.some(l => l.updating)
  let id, second
  /** What has to hold after a start: nobody asks the platform and nothing comes back. */
  const quiet = async count => {
    const before = asked.length
    await run(async({ state }) => {
      await sleep(6500)
      assert.deepEqual([asked.length, mark(await state())], [before, [count, false]], 'it stays as the user left it')
    }, home, more)
  }
  try {
    await run(async({ web, state, command, lists, ok, fails, until, mcp, tool, post }) => {
      const chart = (name, board) => post('/api/import-list', { type: 'playListPart_v2', data: { name, source: 'kg', sourceListId: `board__kg__${board}`, list: [song(90, '旧歌', '乙', '03:00'), song(91, '旧歌二', '乙', '03:00')] } })
      let r = await chart('榜单', 8888)
      assert.equal(r.ok, true, r.error)
      r = await chart('榜单二', 6666)
      id = list(r.snapshot).id; second = list(r.snapshot, '榜单二').id
      let s = await state()
      assert.deepEqual(mark(s), [2, false], 'off by default')
      const settled = async(what = 'it ended') => { await sleep(60); return until(what, still) }
      const tick = (on = true, l = id) => ok(lists('follow', { list_id: l, on }))
      const ids = async() => (await ok(command('open-playlist', { playlist_id: id }))).tracks.map(t => t.id)

      // It does not follow, so nothing is said about it.
      r = await lists('remove', { track_ids: (await ids()).slice(0, 1) })
      assert.doesNotMatch(r.message, /同步/)

      // What goes wrong is told, the mark stays and no song is lost.
      const old = await ids()
      const wrong = async(prepare, why) => {
        await prepare()
        await tick()
        s = await until('the reason is told', s => /更新失败/.test(s.status_message))
        await settled()
        s = await state()
        assert.match(list(s).failed, why)
        assert.deepEqual([mark(s), await ids()], [[1, true], old])
      }
      await wrong(() => { status = 500 }, /./)
      await wrong(() => { status = 200; sent = [] }, /榜单暂不可用/)
      await wrong(() => ok(command('toggle-plugin', { plugin_id: 'source.kugou-public' })), /酷狗.*已停用/)
      await ok(command('toggle-plugin', { plugin_id: 'source.kugou-public' }))

      // Ticked: read at once.
      sent = [1, 2, 3, 4, 5]
      let before = asked.length
      const began = performance.now()
      r = await lists('follow', { list_id: id, on: true })
      assert.match(r.message, /歌单内容会和平台一致/)
      s = await until('the list is like the platform', s => list(s).count === 5, 3)
      assert.ok(performance.now() - began < 3000)
      s = await until('it is told', s => /已更新「榜单」，共 5 首/.test(s.status_message))
      assert.deepEqual([asked.length - before, mark(s), list(s).failed], [1, [5, true], undefined])

      // By hand, ticked or not: once, and the mark stays as it is.
      for (const on of [true, false]) {
        await tick(on); await settled()
        sent = on ? [1, 2, 3, 4, 5, 6] : [1, 2, 3, 4, 5]
        before = asked.length
        await ok(lists('update', { list_id: id }))
        s = await until('updated by hand', s => list(s).count === sent.length && still(s))
        assert.deepEqual([asked.length - before, list(s).follow], [1, on])
      }

      // Every way out of the list ends it, and the player says so.
      const out = async(what, act, left) => {
        await tick(); s = await until('there again', s => list(s).count === 5 && still(s))
        await ok(command('open-playlist', { playlist_id: id }))
        const r = await act((await state()).tracks.map(t => t.id))
        assert.equal(r.ok, true, `${what}: ${r.error}`)
        assert.match(r.message, stopped, what)
        assert.deepEqual(mark(r.snapshot), [left, false], what)
      }
      await out('one song', t => command('remove-track-from-playlist', { track_id: t[0] }), 4)
      await out('several', t => lists('remove', { track_ids: t.slice(0, 3) }), 2)
      await out('moved away', t => lists('add', { list_id: 'native:favorites', track_ids: [t[1]], move: true }), 4)
      await out('put out', t => lists('put', { list_id: id, track_id: t[2], on: false }), 4)
      await out('put elsewhere', t => lists('place', { track_ids: [t[4]], before: t[0] }), 5)
      await out('sorted', () => lists('sort', { list_id: id, by: 'name', order: 'down' }), 5)
      await out('emptied', () => lists('clear', { list_id: id }), 0)
      await tick(); await until('there again', s => list(s).count === 5 && still(s))
      assert.match(JSON.stringify(await mcp({ op: 'clear', list_id: id, user_agreed: true })), stopped)
      assert.deepEqual(mark(await state()), [0, false])
      // From the page that shows songs it has twice.
      twins = true
      await tick(); await until('there again', s => list(s).count === 5 && still(s))
      twins = false
      s = await ok(lists('doubles', { list_id: id }))
      assert.equal(s.tracks.length, 2)
      r = await lists('remove', { track_ids: [s.tracks[1].id] })
      assert.match(r.message, stopped)
      assert.deepEqual(mark(r.snapshot), [4, false])

      // Taken out while the platform is slow to answer: ticked, and by hand.
      for (const how of ['tick', 'hand']) for (const all of [true, false]) {
        delay = 0; await tick(); await until('there again', s => list(s).count === 5 && still(s))
        const t = await ids()
        if (how === 'hand') await tick(false)
        delay = 1500
        await ok(how === 'tick' ? lists('follow', { list_id: id, on: true }) : lists('update', { list_id: id }))
        await sleep(400)
        assert.equal(list(await state()).updating, true)
        r = await (all ? lists('clear', { list_id: id }) : lists('remove', { track_ids: t.slice(0, 1) }))
        assert.equal(r.ok, true, r.error)
        s = await settled()
        await sleep(200)
        assert.deepEqual(mark(await state()), [all ? 0 : 4, false], `${how}, ${all ? 'all' : 'one'}: the late answer is not written`)
      }
      // Unticked while it is on its way.
      await tick(); await sleep(300); await tick(false); await settled()
      assert.deepEqual(mark(await state()), [4, false])
      // Emptied and ticked again at once: the old answer does not count, the new one does.
      await tick(); await sleep(300)
      await ok(lists('clear', { list_id: id }))
      before = asked.length; sent = [1, 2, 3]
      await tick()
      s = await until('the songs are back', s => list(s).count > 0, 8)
      assert.deepEqual([mark(s), asked.length - before], [[3, true], 1])
      await settled()

      // One that waits its turn is emptied. The other goes on.
      delay = 1200; sent = [1, 2, 3, 4]
      await ok(lists('update'))
      await sleep(300)
      const [now, waits] = asked.at(-1)[1] === '8888' ? ['榜单', '榜单二'] : ['榜单二', '榜单']
      await ok(lists('clear', { list_id: list(await state(), waits).id }))
      s = await until('both are through', still, 10)
      assert.deepEqual([list(s, now).count, list(s, waits).count], [4, 0])
      delay = 0
      await tick(); await until('there again', s => list(s).count === 4 && still(s))
    }, home, more)

    // At a start: once, by itself.
    let before = asked.length
    sent = [1, 2, 3, 4, 5]
    await run(async({ until }) => {
      const s = await until('read at the start', s => list(s).count === 5 && still(s), 10)
      assert.deepEqual([asked.length - before, mark(s)], [1, [5, true]])
    }, home, more)
    // The platform is out of order then: the page says why, nothing pops up.
    status = 500
    await run(async({ state, until, lists, ok }) => {
      let s = await until('the reason stands at the list', s => list(s).failed, 10)
      assert.deepEqual(mark(s), [5, true])
      assert.doesNotMatch(s.status_message || '', /更新失败/)
      status = 200
      await ok(lists('update', { list_id: id }))
      s = await until('it works again', s => still(s) && !list(s).failed, 10)
      assert.deepEqual(mark(s), [5, true])
    }, home, more)
    // Emptied while the update of the start is on its way.
    delay = 2500
    await run(async({ state, until, lists, ok }) => {
      await until('the start asks', s => list(s).updating, 10)
      await ok(lists('clear', { list_id: id }))
      await until('it ended', still, 10)
      assert.deepEqual(mark(await state()), [0, false])
    }, home, more)
    delay = 0
    await quiet(0)
    await run(async({ until, lists, ok, command }) => {
      await ok(lists('follow', { list_id: id, on: true }))
      await until('the songs are back', s => list(s).count === 5 && list(s).follow && still(s), 5)
      const t = (await ok(command('open-playlist', { playlist_id: id }))).tracks.map(t => t.id)
      await ok(lists('remove', { track_ids: t.slice(0, 2) }))
    }, home, more)
    await quiet(3)
    assert.deepEqual([...new Set(asked.map(a => a[0]))], ['GET'], 'the platform is only read')
    assert.deepEqual(strange.filter(a => !a.startsWith('GET')), [])
    console.log('lists: following a platform starts at once, ends when songs go and never brings them back')
  } finally {
    fake.closeAllConnections()
    fake.close()
  }
}

try {
  await run(async({ web, state, command, lists, ok, fails, until, mcp }) => {
    // A list the original wrote, which knows its platform. The address is no playlist, so updating fails without the network.
    const file = { type: 'playListPart_v2', data: { id: 'x', name: '旅行', source: 'wy', sourceListId: 'https://example.com/playlist/7', list: songs } }
    const sent = await (await fetch(web + '/api/import-list', { method: 'POST', body: JSON.stringify(file) })).json()
    assert.equal(sent.ok, true, sent.error)
    const trip = find(sent.snapshot, '旅行')
    assert.deepEqual([trip.platform, trip.count, trip.follow, trip.page], ['wy', 5, false, 'https://example.com/playlist/7'])
    let s = await ok(command('open-playlist', { playlist_id: trip.id }))
    assert.equal(s.tracks[0].page, 'https://music.163.com/#/song?id=1')
    // Playing a list leaves the screen alone. Without a sound the song still counts as chosen.
    await fails(lists('play', { list_id: 'native:history' }), /没有歌曲/)
    await fails(lists('play', { list_id: trip.id, track_id: 'id:wy_99' }), /没有这首歌/)
    s = await ok(lists('play', { list_id: trip.id, track_id: id(3) }))
    assert.deepEqual([s.playback.current_track.id, s.active_playlist_id, s.recent.length], [id(3), trip.id, 0])

    // Order.
    assert.deepEqual(names(await ok(lists('sort', { list_id: trip.id, by: 'name' }))), ['track 9', 'Track 10', '爱在西元前', '晴天', '晴天 (Live)'])
    assert.deepEqual(names(await ok(lists('sort', { list_id: trip.id, by: 'duration', order: 'down' }))), ['track 9', '晴天 (Live)', '晴天', '爱在西元前', 'Track 10'])
    assert.deepEqual(names(await ok(lists('place', { track_ids: [id(2), id(1)], position: 2 }))), ['track 9', 'Track 10', '晴天', '晴天 (Live)', '爱在西元前'])
    const mixed = await ok(lists('sort', { list_id: trip.id, order: 'random' }))
    assert.deepEqual(names(mixed).sort(), names(s).sort())
    await fails(lists('sort', { list_id: trip.id, by: 'size' }), /只能按/)
    await fails(lists('place', { track_ids: [id(2)], position: 0 }), /从 1 开始/)
    // Beside another song, which stays right while a filter hides some. What is wrong changes nothing.
    const order = async() => (await ok(command('filter-current-playlist', { keyword: '' }))).tracks.map(t => t.id)
    await ok(lists('place', { track_ids: [1, 2, 3, 4, 5].map(id), position: 1 }))
    await ok(lists('place', { track_ids: [id(5), id(2)], after: id(3) }))
    assert.deepEqual(await order(), [1, 3, 5, 2, 4].map(id))
    await ok(lists('place', { track_ids: [id(4)], before: id(1) }))
    assert.deepEqual(await order(), [4, 1, 3, 5, 2].map(id))
    await ok(command('filter-current-playlist', { keyword: '晴天' }))
    const seen = (await state()).tracks.map(t => t.id)
    assert.equal(seen.length, 2)
    await ok(lists('place', { track_ids: [seen[1]], before: seen[0] }))
    assert.deepEqual((await state()).tracks.map(t => t.id), [seen[1], seen[0]])
    const now = await order()
    assert.equal(now.indexOf(seen[1]) + 1, now.indexOf(seen[0]))
    for (const [args, why] of [[{ before: id(1), after: id(2) }, /只能填一个/], [{ position: 1, after: id(2) }, /只能填一个/], [{}, /只能填一个/], [{ after: 'id:wy_99' }, /已不在这个歌单里/], [{ after: id(3) }, /已不在这个歌单里/]]) await fails(lists('place', { track_ids: [id(3)], ...args }), why)
    await fails(lists('place', { track_ids: [], after: id(2) }), /要移动的歌曲/)
    assert.deepEqual(await order(), now)
    await ok(command('open-playlist', { playlist_id: 'native:history' }))
    await ok(command('open-playlist', { playlist_id: trip.id }))
    await fails(lists('sort', { list_id: 'native:none' }), /没有这个歌单/)

    // Doubles, removed from the page that shows them.
    s = await ok(lists('doubles', { list_id: trip.id }))
    assert.deepEqual([names(s).sort(), s.active_playlist_id], [['晴天', '晴天 (Live)'], 'doubles:' + trip.id.slice(7)])
    s = await ok(lists('remove', { track_ids: [id(5)] }))
    assert.equal(s.tracks.length, 0)
    s = await ok(command('open-playlist', { playlist_id: trip.id }))
    assert.equal(s.tracks.length, 4)

    // Several songs to other lists.
    s = await ok(lists('add', { new_list: '路上', track_ids: [id(1), id(3)] }))
    assert.deepEqual([find(s, '路上').count, s.active_playlist_id], [2, trip.id])
    s = await ok(lists('add', { list_id: 'native:favorites', track_ids: [id(1), id(4)], move: true }))
    assert.deepEqual([names(s).sort(), find(s, '我喜欢').count], [['Track 10', '爱在西元前'], 2])
    await fails(lists('add', { new_list: '路上', track_ids: [id(3)] }), /同名/)
    s = await ok(lists('queue', { track_ids: [id(2), id(3)] }))
    assert.equal(find(s, '下一首播放').count, 2)
    s = await ok(lists('clear', { list_id: 'native:queue' }))
    assert.equal(find(s, '下一首播放').count, 0)
    for (const id of ['account:1:2', 'chart:kg:8888', 'songlist:wy:1', 'doubles:favorites']) await fails(lists('clear', { list_id: id }), /只能清空本地歌单/)
    await fails(lists('clear', { list_id: 'native:none' }), /没有这个歌单/)

    // The library page: the liked songs come first, nothing else is there but lists of the user, and a list has the picture of its first song.
    assert.deepEqual([s.playlists[0].id, s.playlists.filter(l => !l.id.startsWith('native:'))], ['native:favorites', []])

    // The playing song goes into lists and out of them while another list is on screen.
    s = await ok(lists('play', { list_id: 'native:favorites', track_id: id(4) }).then(async r => r.ok ? r : command('play-track', { track_id: id(4) })))
    const kept = s => s.playback.kept_in.filter(l => l !== 'native:default').sort()
    s = await until('it is the playing one', s => s.playback.current_track?.id === id(4))
    assert.deepEqual(kept(s), ['native:favorites', trip.id].sort().filter(l => l === 'native:favorites' || names(s).includes('track 9')))
    const other = find(s, '路上').id
    s = await ok(lists('put', { list_id: other, track_id: id(4), on: true }))
    assert.ok(kept(s).includes(other) && /路上/.test(s.status_message), s.status_message)
    s = await ok(lists('put', { list_id: 'native:favorites', track_id: id(4), on: false }))
    assert.ok(!kept(s).includes('native:favorites') && s.playback.current_track.liked === false)
    s = await ok(lists('put', { list_id: 'native:favorites', track_id: id(4), on: true }))
    s = await ok(lists('put', { list_id: other, track_id: id(4), on: false }))
    assert.ok(!kept(s).includes(other) && s.playback.current_track.liked)
    await fails(lists('put', { list_id: 'native:history', track_id: id(4), on: true }), /自己的歌单/)

    // New songs above or below.
    s = await ok(lists('add', { list_id: find(s, '路上').id, track_ids: [id(2)] }))
    s = await ok(command('open-playlist', { playlist_id: find(s, '路上').id }))
    assert.equal(names(s)[0], 'Track 10')
    s = await ok(lists('add-first', { on: false }))
    assert.equal(s.lists.add_first, false)
    await ok(command('open-playlist', { playlist_id: 'native:favorites' }))
    await ok(lists('add', { list_id: find(s, '路上').id, track_ids: [id(4)] }))
    s = await ok(command('open-playlist', { playlist_id: find(s, '路上').id }))
    assert.equal(names(s).at(-1), 'track 9')

    // Lists among each other. The list on screen follows changes from elsewhere.
    s = await ok(lists('arrange', { list_id: s.active_playlist_id, position: 1 }))
    assert.deepEqual(s.playlists.filter(l => l.removable).map(l => l.name), ['路上', '旅行'])
    await ok(command('toggle-like', { track_id: id(3) }))
    s = await ok(command('open-playlist', { playlist_id: 'native:favorites' }))
    assert.ok(names(s).includes('爱在西元前'))
    s = await ok(command('toggle-like', { track_id: id(3) }))
    s = await until('the song leaves the page', s => !names(s).includes('爱在西元前'))

    // Lists of a platform.
    await fails(lists('follow', { list_id: find(s, '路上').id, on: true }), /不是从平台/)
    s = await ok(lists('follow', { list_id: trip.id, on: true }))
    assert.equal(find(s, '旅行').follow, true)
    await ok(lists('update', { list_id: trip.id }))
    s = await until('the failure is told', s => /更新失败/.test(s.status_message))
    assert.deepEqual([find(s, '旅行').count, find(s, '旅行').updating, find(s, '旅行').updated], [2, false, 0])
    await ok(command('toggle-plugin', { plugin_id: 'source.netease-public' }))
    await fails(lists('update', { list_id: trip.id }), /已停用/)
    await ok(command('toggle-plugin', { plugin_id: 'source.netease-public' }))

    // Blocking several at once.
    await ok(command('open-playlist', { playlist_id: trip.id }))
    s = await ok(lists('dislike', { track_ids: [id(2), id(3)] }))
    assert.deepEqual([s.tracks.length, s.dislike_rules.split('\n').length], [0, 2])
    await ok(command('clear-dislikes'))

    // Files, for the original and back.
    const target = join(root, '旅行.lxmc')
    await ok(lists('export', { list_id: trip.id, path: target }))
    const out = JSON.parse(gunzipSync(await readFile(target)))
    assert.deepEqual([out.type, out.data.name, out.data.source, out.data.sourceListId, out.data.list.length], ['playListPart_v2', '旅行', 'wy', 'https://example.com/playlist/7', 2])
    await fails(lists('export', { list_id: trip.id, path: target }), /./)
    const got = await fetch(`${web}/api/export-list?id=${encodeURIComponent(trip.id)}`)
    assert.match(got.headers.get('content-disposition'), /%E6%97%85/)
    assert.equal(JSON.parse(gunzipSync(Buffer.from(await got.arrayBuffer()))).data.list.length, 2)
    const all = JSON.parse(gunzipSync(Buffer.from(await (await fetch(web + '/api/export-list')).arrayBuffer())))
    assert.equal(all.data.find(l => l.name === '旅行').sourceListId, 'https://example.com/playlist/7')
    // Larger than what other requests may send.
    const big = { type: 'playListPart_v2', data: { name: '很多', list: Array.from({ length: 9000 }, (_, i) => song(1000 + i, `歌曲 ${i}`, '歌手', '03:00', '一张名字很长的专辑'.repeat(3))) } }
    assert.ok(Buffer.byteLength(JSON.stringify(big)) > 1.1e6)
    s = await (await fetch(web + '/api/import-list', { method: 'POST', body: JSON.stringify(big) })).json()
    assert.equal(find(s.snapshot, '很多')?.count, 9000, s.error)
    let start = performance.now()
    await ok(lists('sort', { list_id: find(s.snapshot, '很多').id, by: 'name', order: 'down' }))
    assert.ok(performance.now() - start < 6000, 'sorting 9000 songs takes too long')
    const bad = await (await fetch(web + '/api/import-list', { method: 'POST', body: 'nonsense' })).json()
    assert.equal(bad.ok, false)
    await writeFile(join(root, 'a.wav'), Buffer.from('RIFF'))
    s = await ok(lists('add-files', { list_id: trip.id, paths: [join(root, 'a.wav')] }))
    assert.equal(find(s, '旅行').count, 3)

    assert.match(JSON.stringify(await mcp({ op: 'sort', list_id: trip.id, by: 'artist' })), /重新排序.*已停止和平台同步/)
    assert.equal(find(await state(), '旅行').follow, false)
    await ok(lists('follow', { list_id: trip.id, on: true }))
    await ok(command('toggle-plugin', { plugin_id: 'library.native-sqlite' }))
    await fails(lists('sort', { list_id: trip.id }), /已停用/)
    await ok(command('toggle-plugin', { plugin_id: 'library.native-sqlite' }))
  })
  // After a restart the list is read again by itself; nothing was lost by the failure.
  await run(async({ state, until, lists, ok }) => {
    let s = await state()
    assert.deepEqual([find(s, '旅行').follow, s.lists.add_first, s.playlists.filter(l => l.removable).map(l => l.name)], [true, false, ['路上', '旅行', '很多']])
    s = await until('it was tried', s => s.playlists.some(l => l.updating), 8).catch(state)
    s = await until('it ended', s => !s.playlists.some(l => l.updating))
    assert.equal(find(s, '旅行').count, 3)
    assert.doesNotMatch(s.status_message || '', /更新失败/)
    s = await ok(lists('follow', { list_id: find(s, '旅行').id, on: false }))
    assert.equal(find(s, '旅行').follow, false)
  })
  await emptied()
  await followed()
  await atHome()
  console.log('lists: order, doubles, several songs, platform lists, files and restart are right')
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
