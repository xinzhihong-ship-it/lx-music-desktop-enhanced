// Soda Music end to end with its real pages: search, charts, links, playing, words, comments, members only, off.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const command = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const ok = async (cmd, args) => { const r = await command(cmd, args); assert.equal(r.ok, true, r.error); return state() }
  const until = async (what, test, seconds = 25) => {
    let s
    for (let i = 0; i < seconds * 5; i++) { s = await state(); if (test(s)) return s; await sleep(200) }
    assert.fail(`${what}: ${s.status_message} ${JSON.stringify([s.playback, s.active_playlist_title, s.tracks.slice(0, 2)]).slice(0, 1500)}`)
  }
  const plugin = 'source.soda-public'
  const loaded = async (what, cmd, args) => { await ok(cmd, args); return until(what, s => !s.catalog_loading && s.tracks.length && s.tracks.every(t => t.platform === 'qs')) }

  let s = await ok('set-volume', { volume: 0 })
  assert.ok(s.plugins.find(p => p.manifest.id === plugin).enabled)
  assert.deepEqual(s.platforms.filter(p => p.id === 'qs').map(p => [p.label, p.short, p.enabled]), [['汽水音乐', '汽水', true]])
  assert.equal(s.charts.filter(c => c.source === 'qs').length, 4)

  s = await loaded('search', 'search-online', { query: '稻香', source: 'qs' })
  assert.ok(s.tracks.length > 20)
  assert.equal(s.tracks[0].platform_badge, '汽水')
  assert.match(s.tracks[0].page, /^https:\/\/music\.douyin\.com\/qishui\/share\/track\?track_id=\d+$/)
  const free = s.tracks.filter(t => !t.playable_hint)
  assert.ok(free.length)
  await ok('play-track', { track_id: free[0].id })
  s = await until('playing', s => s.playback.playing && s.playback.position_ms > 500)
  assert.equal(s.playback.current_track.id, free[0].id)
  assert.ok(Math.abs(s.playback.duration_sec - free[0].duration_sec) < 3, 'the whole song')
  s = await until('words', s => s.lyrics_lines.some(l => l.words?.length))
  let cover
  for (let i = 0; i < 50 && cover !== 200; i++) { cover = (await fetch(`${web}/api/cover`)).status; await sleep(100) }
  assert.equal(cover, 200, 'cover')
  console.log('played', free[0].title, s.playback.quality_text ?? '', s.lyrics_lines.length, 'lines')

  await ok('enqueue-download', { track_id: free[0].id })
  s = await until('download', s => s.downloads.some(d => /完成|done|finished/i.test(d.status ?? d.state ?? '')), 40)
  console.log('downloaded', JSON.stringify(s.downloads[0]).slice(0, 300))

  const chart = s.charts.find(c => c.source === 'qs' && c.name === '热歌榜')
  s = await loaded('chart', 'open-chart', { source: 'qs', name: chart.name, chart_id: chart.id })
  assert.equal(s.tracks.length, 50)
  assert.ok(s.tracks.some(t => t.playable_hint === '会员歌曲'))

  s = await loaded('playlist', 'search-online', { query: '分享歌单 https://music.douyin.com/qishui/share/playlist?playlist_id=7434803282197954611 来自汽水音乐', source: 'all' })
  assert.match(s.active_playlist_title, /日语经典/)
  await ok('save-current-to-playlist', {})
  s = await until('saved list', s => s.playlists.some(l => /日语经典/.test(l.name) && l.count === s.tracks.length))
  console.log('playlist', s.tracks.length)

  // Playlists: the square and the search. Their numbers do not fit into a number of the page, so they are text.
  const plaza = (op, args) => ok('plaza', { action: { op, ...args } })
  await plaza('open', { source: 'qs' })
  s = await until('the square', s => s.plaza.source === 'qs' && !s.plaza.loading && s.plaza.lists.length)
  const square = s.plaza.lists[0]
  assert.match(String(square.id), /^\d{15,}$/)
  s = await loaded('a list of the square', 'open-songlist', { source: 'qs', name: square.name, playlist_id: square.id })
  assert.equal(s.active_playlist_id, 'songlist:qs:' + square.id)
  await ok('search-online', { source: 'qs', query: '周杰伦', search_lists: true })
  s = await until('playlist search', s => !s.catalog_loading && s.search_songlists.length && s.search_songlists.every(l => l.source === 'qs'))
  const found = s.search_songlists[0]
  s = await loaded('a list that was found', 'open-songlist', { source: 'qs', name: found.name, playlist_id: found.id })
  console.log('square', square.name, 'search', found.name, s.tracks.length, 'songs')

  // A song for members: never the preview, and the reason when nothing else can help.
  for (const p of s.plugins.filter(p => /^source\..*-public$/.test(p.manifest.id) && p.manifest.id !== plugin && p.enabled)) await ok('toggle-plugin', { plugin_id: p.manifest.id })
  s = await loaded('song link', 'import-online-playlist', { input: 'https://music.douyin.com/qishui/share/track?track_id=6863011758265600002' })
  assert.deepEqual([s.tracks.length, s.tracks[0].title, s.tracks[0].playable_hint], [1, '群青', '会员歌曲'])
  await ok('play-track', { track_id: s.tracks[0].id })
  s = await until('the reason', s => /秒试听（会员歌曲）/.test(JSON.stringify([s.status_message, s.playback])))
  console.log(s.status_message)
  s = await until('translation', s => s.lyrics_lines.some(l => l.translation))
  assert.ok(s.lyrics_lines.filter(l => l.translation).length > 30)
  await ok('comments', { action: { op: 'open' } })
  s = await until('comments', s => s.comments.hot.list.length === 20)
  await ok('comments', { action: { op: 'more', hot: true } }).catch(() => {})
  await ok('toggle-plugin', { plugin_id: 'source.netease-public' })
  await ok('toggle-plugin', { plugin_id: 'source.kuwo-public' })

  // Off means off.
  s = await ok('toggle-plugin', { plugin_id: plugin })
  assert.equal(s.platforms.find(p => p.id === 'qs').enabled, false)
  assert.equal(s.charts.filter(c => c.source === 'qs').length, 0)
  assert.match((await command('search-online', { query: '稻香', source: 'qs' })).error, /汽水音乐插件已停用/)
  assert.match((await command('import-online-playlist', { input: 'qs:7434803282197954611' })).error, /汽水音乐插件已停用/)
  console.log('soda ok')
} finally {
  child.kill()
  if (child.exitCode === null) await once(child, 'exit')
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
