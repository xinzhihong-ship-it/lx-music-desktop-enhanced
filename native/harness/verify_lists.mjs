// Playlists end to end: several songs at once, order, doubles, lists of a platform, files, restart, MCP.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { gunzipSync } from 'node:zlib'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)
const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }

async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env, windowsHide: true })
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
    await check({ web, state, command, lists, ok, fails, until, mcp })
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
    assert.equal(find(s, '待播清单').count, 2)
    s = await ok(lists('clear', { list_id: 'native:queue' }))
    assert.equal(find(s, '待播清单').count, 0)
    await fails(lists('clear', { list_id: trip.id }), /只能清空/)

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

    assert.match(JSON.stringify(await mcp({ op: 'sort', list_id: trip.id, by: 'artist' })), /重新排序/)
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
  console.log('lists: order, doubles, several songs, platform lists, files and restart are right')
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
