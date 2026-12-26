// Moving in from the original player, and settings from one computer to another, end to end.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { cp, mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { DatabaseSync } from 'node:sqlite'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { deflateSync, gunzipSync, gzipSync } from 'node:zlib'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))

// What the original leaves on a computer.
const programs = process.platform === 'darwin' ? join('Library', 'Application Support') : ''
const old = join(root, 'a', programs, 'lx-music-desktop', 'LxDatas')
await mkdir(old, { recursive: true })
const setting = {
  'common.langId': 'zh-tw', 'common.isShowAnimation': false, 'network.gitcodeMusicDatabaseUrl': 'https://a.example/db.json', 'network.gitcodeMusicAccessToken': 'index-secret',
  'tray.themeId': 2, 'player.volume': 0.35, 'player.togglePlayMethod': 'random', 'player.playQuality': 'flac24bit', 'player.isSavePlayTime': true, 'player.playErrorStrategy': 'auto',
  'player.playErrorStrategyOrder': ['quality', 'apiSource', 'next', 'platform'], 'desktopLyric.style.lyricPlayedColor': 'rgba(255, 57, 71, 1)', 'desktopLyric.direction': 'vertical',
  'download.fileName': '歌手 - 歌名', 'download.isDownloadLrc': true, 'download.lrcFormat': 'gbk', 'download.maxDownloadNum': 5, 'theme.id': 'naruto', 'player.audioVisualization': true,
  'openAPI.port': '23999', 'openAPI.enable': false, 'player.soundEffect.convolution.fileName': 'bright-hall.wav', 'player.soundEffect.convolution.mainGain': 7, 'player.soundEffect.convolution.sendGain': 21,
  'list.addMusicLocationType': 'bottom', 'search.isShowHotSearch': true, 'sync.webdav.password': 'geheim', 'common.fontSize': 18,
}
for (const [i, hz] of [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000].entries()) setting['player.soundEffect.biquadFilter.hz' + hz] = i - 4
await writeFile(join(old, 'config_v2.json'), JSON.stringify({ version: '2.1.0', setting }))
await writeFile(join(old, 'hot_key.json'), JSON.stringify({
  local: { enable: true, keys: { 'mod+arrowright': { action: 'player_prev' }, f6: { action: 'player_music_love' } } },
  global: { enable: true, keys: { 'mod+alt+k': { action: 'player_toggle_play' } } },
}))
const preset = (name, v) => ({ id: name, name, ...Object.fromEntries(['31', '62', '125', '250', '500', '1000', '2000', '4000', '8000', '16000'].map(hz => ['hz' + hz, v])) })
await writeFile(join(old, 'sound_effect.json'), JSON.stringify({ eqPreset: [preset('我的曲线', 3)], convolutionPreset: [{ id: 'r', name: '我的房间', source: 's3_r1_bd.wav', mainGain: 12, sendGain: 4 }] }))
const script = name => `/**\n * @name ${name}\n * @version 1\n */\nlx.send(lx.EVENT_NAMES.inited, { sources: { kw: { type: 'music', actions: ['musicUrl'], qualitys: ['128k'] } } })`
await writeFile(join(old, 'user_api.json'), JSON.stringify({ userApis: [{ id: 'a', name: '旧音源', script: 'gz_' + deflateSync(script('旧音源')).toString('base64') }, { id: 'b', name: '文本音源', script: script('文本音源') }] }))
const db = new DatabaseSync(join(old, 'lx.data.db'))
db.exec(`CREATE TABLE my_list(id TEXT,name TEXT,source TEXT,sourceListId TEXT,position INTEGER,locationUpdateTime INTEGER);
CREATE TABLE my_list_music_info(id TEXT,listId TEXT,name TEXT,singer TEXT,source TEXT,interval TEXT,meta TEXT);
CREATE TABLE my_list_music_info_order(listId TEXT,musicInfoId TEXT,"order" INTEGER);
CREATE TABLE lyric(id TEXT,source TEXT,type TEXT,text TEXT);
CREATE TABLE dislike_list(type TEXT,content TEXT,meta TEXT);
INSERT INTO my_list VALUES('userlist_1','跑步',NULL,NULL,0,NULL);
INSERT INTO dislike_list VALUES('music','丁@某',NULL)`)
const add = db.prepare('INSERT INTO my_list_music_info VALUES(?,?,?,?,?,?,?)'), order = db.prepare('INSERT INTO my_list_music_info_order VALUES(?,?,?)')
db.exec('BEGIN')
for (let i = 0; i < 3000; i++) { add.run('kw_' + i, 'userlist_1', '歌' + i, '人', 'kw', '03:00', JSON.stringify({ songId: String(i), albumName: '专辑, "一"' })); order.run('userlist_1', 'kw_' + i, 2999 - i) }
add.run('kw_1', 'love', '歌1', '人', 'kw', '03:00', '{"songId":"1"}'); order.run('love', 'kw_1', 0)
db.prepare('INSERT INTO lyric VALUES(?,?,?,?)').run('kw_1', 'edited', 'lyric', Buffer.from('[00:01.00]改过').toString('base64'))
db.exec('COMMIT')
db.close()

async function run(home, check) {
  const plugins = join(home, 'plugins')
  await mkdir(plugins, { recursive: true })
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: join(home, 'data'), APPDATA: home, HOME: home }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async () => (await fetch(web + '/api/snapshot')).json()
    const send = async body => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    await check({ web, state, send })
  } finally {
    child.kill()
    await once(child, 'exit').catch(() => {})
  }
}
async function until(state, what, test) {
  let s
  for (let i = 0; i < 100; i++) { s = await state(); if (test(s)) return s; await new Promise(d => setTimeout(d, 100)) }
  assert.fail(`${what}: ${s.status_message}`)
}
// The original's `mod` is the command key on a Mac.
const mod = process.platform === 'darwin' ? 'win' : 'ctrl'
const same = (s, name) => {
  assert.equal(s.playback.volume, 35, name)
  assert.equal(s.playback.mode, '随机播放')
  assert.equal(s.playback.preferred_quality, 'hires')
  assert.deepEqual([s.options.keep_position, s.options.steps, s.options.hot_search], [true, ['quality', 'script'], true])
  assert.equal(s.options.tray_icon, 'black')
  assert.equal(s.language.base, 'zh-tw')
  assert.deepEqual([s.options.animations, s.options.song_index, s.options.song_index_token], [false, 'https://a.example/db.json', name !== 'other computer'])
  assert.deepEqual([s.desktop_lyric.played, s.desktop_lyric.vertical], ['#FF3947', true])
  assert.deepEqual([s.transfers.settings.name, s.transfers.settings.file_lyrics, s.transfers.settings.gbk, s.transfers.settings.parallel], ['歌手 - 歌名', true, true, 5])
  assert.equal(s.appearance.active, 'theme.lx-leaf')
  assert.equal(s.layout.font_size, 18)
  assert.equal(s.lists.add_first, false)
  assert.equal(s.plugins.find(p => p.manifest.id === 'lyrics.visualizer').enabled, true)
  assert.deepEqual(s.sound.equalizer.bands, [-4, -3, -2, -1, 0, 1, 2, 3, 4, 5])
  assert.ok(s.sound.equalizer.curves.some(c => c.own && c.name === '我的曲线' && c.bands[0] === 3))
  assert.ok(s.sound.rooms.list.some(r => r.own && r.name === '我的房间' && r.dry === 120 && r.wet === 40))
  assert.deepEqual([s.sound.rooms.active, s.sound.rooms.dry, s.sound.rooms.wet], ['bright_hall', 70, 210])
  const key = (action, scope) => s.hotkeys.list.find(h => h.action === action)[scope]
  assert.deepEqual([key('prev', 'local'), key('next', 'local'), key('love', 'local'), key('toggle-play', 'global'), key('volume-up', 'global')], [mod + '+right', '', 'f6', mod === 'win' ? 'alt+win+k' : 'ctrl+alt+k', ''])
  assert.equal(s.hotkeys.global_on, true)
}
const saved = join(root, 'settings.json')
try {
  await run(join(root, 'a'), async ({ web, state, send }) => {
    // The lists come in by themselves, among the own ones.
    let s = await until(state, 'merged', s => /合并/.test(s.status_message ?? ''))
    console.log(s.status_message)
    assert.match(s.status_message, /2 个歌单、3001 首歌曲/)
    assert.ok(s.original_dir.endsWith('LxDatas'))
    assert.equal(s.playlists.find(l => l.name === '跑步').count, 3000)
    assert.equal(s.playlists.find(l => l.id === 'native:favorites').count, 1)
    assert.ok(!s.playlists.some(l => /旧库/.test(l.name) || l.id.startsWith('legacy:')))
    assert.equal(s.playback.volume, 70, 'settings only when asked')
    const started = Date.now()
    let r = await send({ cmd: 'moving', action: { op: 'original' } })
    assert.ok(r.ok, r.error)
    console.log(r.message, Date.now() - started, 'ms')
    assert.match(r.message, / 0 首新歌曲/)
    assert.doesNotMatch(r.message, /跳过/)
    s = await state()
    same(s, 'moved in')
    const run = s.playlists.find(l => l.name === '跑步')
    assert.equal(run.count, 3000)
    assert.equal(s.playlists.find(l => l.id === 'native:favorites').count, 1)
    assert.match(s.dislike_rules, /丁@某/)
    for (let i = 0; i < 40 && s.plugins.filter(p => /旧音源|文本音源/.test(p.manifest.name)).length < 2; i++) { await new Promise(d => setTimeout(d, 100)); s = await state() }
    assert.equal(s.plugins.filter(p => /旧音源|文本音源/.test(p.manifest.name)).length, 2)
    // Again: nothing twice.
    r = await send({ cmd: 'moving', action: { op: 'original', parts: ['lists', 'sources', 'effects', 'lyrics'] } })
    assert.match(r.message, /0 首新歌曲/)
    s = await state()
    assert.equal(s.plugins.filter(p => /旧音源|文本音源/.test(p.manifest.name)).length, 2)
    assert.equal(s.sound.equalizer.curves.filter(c => c.own).length, 1)
    assert.equal((await send({ cmd: 'moving', action: { op: 'original', parts: ['x'] } })).ok, false)
    assert.equal((await send({ cmd: 'moving', action: { op: 'original', folder: root } })).ok, false)
    // Order and table.
    await send({ cmd: 'open-playlist', playlist_id: run.id })
    assert.equal((await state()).tracks[0].title, '歌2999')
    const table = await (await fetch(`${web}/api/export-list?id=${encodeURIComponent(run.id)}&kind=csv`)).text()
    const lines = table.trim().split('\r\n')
    assert.equal(lines.length, 3001)
    assert.equal(lines[1], '歌2999,人,"专辑, ""一"""')
    const text = await (await fetch(web + '/api/export-list?kind=txt')).text()
    assert.match(text, /歌5 {2}人 {2}专辑/)
    // The settings of this program.
    await send({ cmd: 'options', action: { op: 'set', settings: { api_on: false, api_port: 23998, window: [10, 20, 900, 700, 0] } } })
    const answer = await fetch(web + '/api/export-list?what=settings&kind=json')
    const file = Buffer.from(await answer.arrayBuffer())
    await writeFile(saved, file)
    const doc = JSON.parse(file)
    assert.equal(doc.type, 'lxNativeSetting')
    for (const key of ['window', 'mpv_path', 'api_on', 'api_lan']) assert.equal(key in doc.data.options, false, key)
    assert.doesNotMatch(file.toString(), /geheim|password|cookie|token/i)
  })
  // Once is enough: what is deleted here stays deleted.
  await run(join(root, 'a'), async ({ state, send }) => {
    const list = (await state()).playlists.find(l => l.name === '跑步')
    assert.equal((await send({ cmd: 'delete-playlist', playlist_id: list.id })).ok, true)
  })
  await run(join(root, 'a'), async ({ state }) => {
    await new Promise(d => setTimeout(d, 1500))
    assert.ok(!(await state()).playlists.some(l => l.name === '跑步'))
  })
  // Only with the plugin.
  const c = join(root, 'c'), plugin = 'library.legacy-lxdb-ro'
  await run(c, async ({ send }) => assert.equal((await send({ cmd: 'toggle-plugin', plugin_id: plugin })).ok, true))
  await cp(old, join(c, programs, 'lx-music-desktop', 'LxDatas'), { recursive: true })
  await run(c, async ({ state, send }) => {
    await new Promise(d => setTimeout(d, 1500))
    let s = await state()
    assert.equal(s.plugins.find(p => p.manifest.id === plugin).enabled, false)
    assert.ok(!s.playlists.some(l => l.name === '跑步'))
    await send({ cmd: 'toggle-plugin', plugin_id: plugin })
    s = await until(state, 'merged later', s => s.playlists.some(l => l.name === '跑步' && l.count === 3000))
  })
  await run(join(root, 'b'), async ({ web, state, send }) => {
    assert.equal((await state()).original_dir, '')
    assert.equal((await send({ cmd: 'moving', action: { op: 'original' } })).ok, false)
    const up = async body => (await fetch(web + '/api/import-list', { method: 'POST', body })).json()
    let r = await up(await readFile(saved))
    assert.ok(r.ok, r.error)
    console.log(r.message)
    let s = await state()
    same(s, 'other computer')
    assert.equal(s.options.api_port, 23998)
    // A file of the original with everything: lists and settings, but no doors open.
    const all = { type: 'allData_v2', setting: { 'player.volume': 0.5, 'openAPI.enable': true, 'openAPI.bindLan': true, 'openAPI.port': '23997' }, playList: [{ id: 'love', name: '收藏', list: [{ id: 'kw_9', name: '九', singer: '', source: 'kw', interval: null, meta: { songId: '9' } }] }] }
    r = await up(gzipSync(JSON.stringify(JSON.stringify(all))))
    assert.ok(r.ok, r.error)
    s = await state()
    assert.deepEqual([s.playback.volume, s.options.api_port, s.options.api_on, s.options.api_lan], [50, 23997, false, false])
    assert.ok(s.playlists.some(l => l.name === '收藏' && l.count === 1))
    assert.equal((await up('{"type":"setting_v2","data":{"player.volume":0.1}}')).ok, true)
    assert.equal((await state()).playback.volume, 10)
    assert.equal((await up('nothing')).ok, false)
    const lxmc = gunzipSync(Buffer.from(await (await fetch(web + '/api/export-list')).arrayBuffer()))
    assert.equal(JSON.parse(lxmc).type, 'playList_v2')
    const target = join(root, 'list.csv')
    assert.equal((await send({ cmd: 'export-backup', target_path: target })).ok, true)
    assert.ok(existsSync(target))
  })
  console.log('moving ok')
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
