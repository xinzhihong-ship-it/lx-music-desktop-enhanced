// The Folia plugins of the release build against Folia's own code: its LX bridge searches, reads the
// lists and controls playback, and its Stage API receives songs, lyrics and the clock.
// Needs the Folia repository (FOLIA_REPO). Everything else is temporary; the songs are silent.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { request } from 'node:http'
import { createRequire } from 'node:module'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const repo = process.env.FOLIA_REPO || fileURLToPath(new URL('../../../folia-major', import.meta.url))
if (!existsSync(join(repo, 'electron/stageApi.cjs'))) {
  console.log('SKIPPED: set FOLIA_REPO to the Folia repository')
  process.exit(0)
}
const require = createRequire(join(repo, 'package.json'))
const { createLxmusicApiBridge } = require('./electron/lxmusic/lxmusicApiBridge.cjs')
const { createStageApi } = require('./electron/stageApi.cjs')
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const online = process.env.LX_TEST_OFFLINE !== '1'

const root = await mkdtemp(join(tmpdir(), 'lx-folia-'))
const home = join(root, 'appdata')
const appData = process.platform === 'darwin' ? join(home, 'Library', 'Application Support') : home
const linkFile = join(appData, 'lx-music-folia-link', 'connection.json')
const running = []
const until = async(hint, test, ms = 8000) => {
  const end = Date.now() + ms
  let last
  do {
    try { const value = await test(); if (value) return value } catch (error) { last = error }
    await sleep(40)
  } while (Date.now() < end)
  throw new Error(hint, { cause: last })
}
const step = name => console.log('PASS ' + name)

const wav = seconds => {
  const rate = 8000
  const data = Buffer.alloc(seconds * rate * 2)
  const head = Buffer.alloc(44)
  head.write('RIFF', 0); head.writeUInt32LE(36 + data.length, 4); head.write('WAVEfmt ', 8)
  head.writeUInt32LE(16, 16); head.writeUInt16LE(1, 20); head.writeUInt16LE(1, 22)
  head.writeUInt32LE(rate, 24); head.writeUInt32LE(rate * 2, 28); head.writeUInt16LE(2, 32); head.writeUInt16LE(16, 34)
  head.write('data', 36); head.writeUInt32LE(data.length, 40)
  return Buffer.concat([head, data])
}
const music = join(root, 'music')
await mkdir(music, { recursive: true })
await mkdir(appData, { recursive: true })
const local = async(name, seconds) => {
  const path = join(music, name + '.wav')
  await writeFile(path, wav(seconds))
  return { id: 'local_' + path, name, singer: '歌手 <测试>', source: 'local', interval: '00:' + String(seconds).padStart(2, '0'), meta: { songId: path, filePath: path, albumName: '专辑', ext: 'wav', picUrl: '' } }
}
const songs = await Promise.all([['一', 40], ['二', 40], ['三', 40], ['插播', 3], ['队列', 40]].map(a => local(...a)))
await writeFile(join(music, '一.lrc'), '[00:01.00]第一<句>\n[00:05.50]第二句\n')
await writeFile(join(music, '一.tlrc'), '[00:01.00]First line\n')
await writeFile(join(music, '一.jpg'), Buffer.from('/9j/4AAQSkZJRgABAQEASABIAAD/2wBDAP//////////////////////////////////////////////////////////////////////////////////////wAALCAABAAEBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAACf/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AVN//2Q==', 'base64'))

async function native(name) {
  const data = join(root, name)
  await mkdir(join(data, 'plugins'), { recursive: true })
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(data, 'plugins')],
    { env: { ...process.env, LX_NATIVE_DATA_DIR: data, APPDATA: appData, HOME: home }, windowsHide: true })
  running.push(child)
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async() => (await fetch(base + '/api/snapshot')).json()
  const command = async(cmd, args = {}) => {
    const reply = await (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    assert.equal(reply.ok, true, `${cmd} ${reply.error}`)
    return reply.snapshot
  }
  return { child, state, command, folia: (op, enabled) => command('folia', { action: { op, enabled } }) }
}
const connection = async() => JSON.parse(await readFile(linkFile, 'utf8'))
const raw = ({ port, token }, method, path, { headers = {}, body } = {}) => new Promise((resolve, reject) => {
  const req = request({ host: '127.0.0.1', port, path, method, headers: { Authorization: `Bearer ${token}`, ...headers } }, res => {
    let text = ''
    res.on('data', d => { text += d })
    res.on('end', () => resolve([res.statusCode, JSON.parse(text)]))
  })
  req.on('error', reject)
  req.end(body)
})
const tracks = container => Object.fromEntries(container.slice(7, -1).split(',').map(part => {
  const [name, data] = part.split(':')
  return [name, Buffer.from(data, 'base64').toString()]
}))

const store = () => {
  const values = new Map()
  return { get: k => values.get(k), has: k => values.has(k), set: (k, v) => values.set(k, v), delete: k => values.delete(k) }
}
const quiet = { info() {}, warn(...a) { console.warn(...a) } }
let bridge
try {
  const app = await native('one')
  await until('connection file', connection)
  const link = await connection()
  assert.equal(link.native, true)
  assert.equal(link.pid, app.child.pid)
  assert.equal((await app.state()).folia.link.state, 'waiting')

  // Nothing but a program with the token gets in.
  assert.equal((await raw({ ...link, token: 'x' }, 'GET', '/status'))[0], 401)
  assert.equal((await raw(link, 'GET', '/status', { headers: { Origin: 'http://localhost' } }))[0], 403)
  assert.equal((await raw(link, 'GET', '/status', { headers: { Host: 'example.com' } }))[0], 403)
  assert.equal((await raw(link, 'POST', '/rpc', { body: '{' }))[0], 400)
  assert.equal((await raw(link, 'POST', '/rpc', { body: '{"op":"nothing"}' }))[0], 404)
  assert.equal((await raw(link, 'GET', '/status', { headers: { 'X-LX-Client': 'native' } }))[1].ok, true)
  step('only programs with the token may ask')

  const events = []
  const state = () => events.filter(e => e.type === 'state').at(-1)?.data
  const make = () => createLxmusicApiBridge({ store: store(), linkFilePaths: [linkFile], onEvent: e => events.push(e), eventsRetryMs: 300, ...quiet })
  bridge = make()
  const ask = async(op, params) => {
    const answer = await bridge.request(op, params)
    assert.equal(answer.ok, true, `${op} ${JSON.stringify(answer.error)}`)
    return answer.data
  }
  await ask('link')
  await until('first event', state)
  await until('connected', async() => (await app.state()).folia.link.state === 'connected')
  const info = await ask('info')
  assert.deepEqual(info.qualities.map(q => q.id), ['128k', '320k', 'flac', 'hires', 'atmos', 'atmos_plus', 'master'])
  assert.ok(info.sources.some(s => s.id === 'wy' && s.search && s.songList))
  step('Folia connects and reads what is available')

  // Lists.
  await ask('listAdd', { listId: 'default', musicInfos: songs.slice(0, 3) })
  await ask('listAdd', { listId: 'love', musicInfos: [songs[1]] })
  const lists = await ask('lists')
  assert.deepEqual(lists.slice(0, 2).map(l => [l.id, l.kind, l.count]), [['default', 'default', 3], ['love', 'love', 1]])
  assert.deepEqual((await ask('listMusics', { listId: 'default' })).map(s => s.name), ['一', '二', '三'])
  assert.deepEqual(await ask('likedIds'), [songs[1].id])
  await until('lists event', () => events.some(e => e.type === 'lists'))
  assert.equal((await bridge.request('listAdd', { listId: 'gone', musicInfos: [songs[0]] })).error.cause, 'not-found')
  step('lists are read and changed')

  // Playback.
  await ask('play', { target: 'list', listId: 'default', musicId: songs[0].id })
  await until('plays', () => state().isPlay && state().musicId === songs[0].id)
  assert.equal(state().listId, 'default')
  assert.equal(state().durationMs, 40000)
  const first = await ask('status')
  await sleep(500)
  const passed = (await ask('status')).positionMs - first.positionMs
  assert.ok(passed > 300 && passed < 900, 'position moved ' + passed)
  await ask('control', { action: 'seek', value: 20 })
  await until('seek', () => state().positionMs >= 20000)
  await ask('control', { action: 'pause' })
  await until('pause', () => !state().isPlay)
  await ask('control', { action: 'volume', value: 0.3 })
  await ask('control', { action: 'mute', value: true })
  await ask('control', { action: 'rate', value: 1.5 })
  await ask('control', { action: 'playMode', value: 'list' })
  await until('settings', () => state().volume === 0.3 && state().mute && state().rate === 1.5 && state().playMode === 'list')
  await ask('control', { action: 'mute', value: false })
  await ask('control', { action: 'rate', value: 1 })
  await ask('control', { action: 'play' })
  await until('goes on', () => state().isPlay)
  await ask('control', { action: 'next' })
  await until('next', () => state().musicId === songs[1].id)
  await ask('control', { action: 'prev' })
  await until('previous', () => state().musicId === songs[0].id)
  step('playback follows Folia')

  // Lyrics and covers.
  const lyric = await until('lyrics', async() => (await ask('lyric', { musicInfo: songs[0] })).content)
  assert.equal(tracks(lyric).lrc, '[00:01.000]第一‹句>\n[00:05.500]第二句')
  assert.equal(tracks(lyric).tlrc, '[00:01.000]First line')
  assert.equal((await ask('lyric', { musicInfo: songs[2] })).content, null)
  assert.equal((await ask('pic', { musicInfo: songs[0] })).cover.mimeType, 'image/jpeg')
  assert.equal(await ask('pic', { musicInfo: songs[2] }), null)
  step('lyrics with translation, covers')

  // A queued song interrupts the list and the list goes on.
  await ask('play', { target: 'later', musicInfo: songs[3] })
  assert.equal(state().musicId, songs[0].id)
  assert.deepEqual((await ask('queue')).playLater.map(s => s.name), ['插播'])
  await ask('play', { target: 'later', musicInfo: songs[3], now: true })
  await until('interlude', () => state().musicId === songs[3].id && state().isTempPlay && state().listId === 'default')
  assert.deepEqual((await ask('queue')).list.map(s => s.name), ['一', '二', '三'])
  await until('list goes on', () => state().musicId === songs[1].id && !state().isTempPlay, 12000)
  step('a queued song does not change the list')

  // The list that plays changes.
  const before = state().queueRev
  await ask('listRemove', { listId: 'default', ids: [songs[1].id] })
  await until('queue revision', () => state().queueRev > before)
  assert.deepEqual((await ask('queue')).list.map(s => s.name), ['一', '三'])
  await ask('control', { action: 'next' })
  await until('song after the removed one', () => state().musicId === songs[2].id)
  await ask('play', { target: 'queue', musicInfos: [songs[4], songs[0], songs[1]], musicId: songs[0].id })
  // The answer comes only once the new list can be read.
  assert.deepEqual((await ask('queue')).list.map(s => s.name), ['队列', '一', '二'])
  await until('own queue', () => state().musicId === songs[0].id && state().listId === 'temp')
  const queue = await ask('queue')
  assert.equal(queue.tempListId, 'folia__queue')
  assert.deepEqual(queue.list.map(s => s.name), ['队列', '一', '二'])
  await ask('play', { target: 'list', listId: 'temp', musicId: songs[4].id })
  await until('song of the queue', () => state().musicId === songs[4].id)
  step('changed lists and queues made by Folia')

  if (online) {
    const work = {
      search: async() => {
        const found = await ask('search', { text: '晴天 周杰伦', source: 'all', page: 1 })
        assert.ok(found.list.length > 60 && found.maxPage > 1)
        assert.match(found.list[0].name, /晴天/)
        assert.equal(new Set(found.list.map(s => s.id)).size, found.list.length)
        const two = await ask('search', { text: '晴天 周杰伦', source: 'wy', page: 2 })
        assert.equal(two.list.length, 30)
      },
      lyrics: async() => {
        const { list } = await ask('search', { text: '晴天 周杰伦', source: 'wy', page: 1 })
        const { content } = await ask('lyric', { musicInfo: list[0] })
        assert.ok(tracks(content).lrc.length > 200)
        assert.match((await ask('pic', { musicInfo: list[0] })).coverUrl, /^https:/)
      },
      lists: async() => {
        const found = await ask('songlistSearch', { text: '钢琴', source: 'all', page: 1 })
        assert.ok(new Set(found.list.map(l => l.source)).size >= 4)
        const one = found.list.find(l => l.source === 'kw')
        const detail = await ask('songlistDetail', { text: one.id, source: 'kw', page: 1 })
        assert.ok(detail.list.length && detail.info.name && detail.total >= detail.list.length)
      },
      shared: async() => {
        const text = '分享歌单: https://music.163.com/playlist?id=3778678&uct2=1 (来自@网易云音乐)'
        const got = await ask('songlistCollect', { text })
        assert.equal(got.existed, false)
        assert.equal((await ask('songlistCollect', { text })).listId, got.listId)
        const mine = (await ask('lists')).find(l => l.id === got.listId)
        assert.ok(mine.count > 50 && mine.source === 'wy')
      },
      charts: async() => {
        const [, { data }] = await raw(link, 'POST', '/rpc', { body: JSON.stringify({ op: 'boards', params: { source: 'kw' } }) })
        assert.ok(data.list.length > 30)
        const [, page] = await raw(link, 'POST', '/rpc', { body: JSON.stringify({ op: 'boardTracks', params: { source: 'kw', id: 'kw__93', page: 1 } }) })
        assert.equal(page.data.list.length, 100)
      },
    }
    for (const [name, result] of Object.entries(Object.fromEntries(await Promise.all(Object.entries(work).map(async([k, run]) => [k, await run().catch(e => e)]))))) {
      if (result) throw new Error('online: ' + name, { cause: result })
    }
    step('search, shared playlists, charts, online lyrics')
  }

  // Two programs: the first keeps the connection, the second takes over when it is gone.
  const other = await native('two')
  await until('blocked', async() => (await other.state()).folia.link.state === 'blocked')
  assert.equal((await connection()).pid, app.child.pid)
  await other.folia('link', false)
  assert.equal((await connection()).pid, app.child.pid)
  await other.folia('link', true)
  await until('blocked again', async() => (await other.state()).folia.link.state === 'blocked')
  await app.folia('link', false)
  await until('taken over', async() => (await connection()).pid === other.child.pid)
  await until('events of the other program', () => state().musicId !== songs[4].id)
  other.child.kill()
  await once(other.child, 'exit')
  await app.folia('link', true)
  await until('back after a crash', async() => (await connection()).pid === app.child.pid)
  await until('events again', () => state().musicId === songs[4].id)
  bridge.close()
  step('two programs do not fight over Folia')

  // Stage.
  const server = createServer().listen(0, '127.0.0.1')
  await once(server, 'listening')
  const { port } = server.address()
  server.close()
  await once(server, 'close')
  const clocks = []
  const settings = store()
  settings.set('PORT', port)
  const stage = createStageApi({
    app: { getPath: () => join(root, 'folia') },
    store: settings,
    getMainWindow: () => ({ isDestroyed: () => false, webContents: { send: (name, data) => { if (name === 'stage-lyrics-clock-updated') clocks.push(data) } } }),
    stageModeEnabledSettingKey: 'ON', stageModeSourceSettingKey: 'SOURCE', stageApiTokenSettingKey: 'TOKEN', stageApiPortSettingKey: 'PORT',
    defaultStageApiPort: port, getNeteasePort: () => 1, connectionFilePath: join(appData, 'Folia', 'stage', 'connection.json'),
  })
  await stage.setStageEnabled(true)
  const session = () => stage.buildStageStatus().lyricsSession
  await app.folia('stage', true)
  await until('stage connected', async() => (await app.state()).folia.stage.state === 'connected')
  await app.command('open-playlist', { playlist_id: 'native:default' })
  const id = async name => (await app.state()).tracks.find(t => t.title === name).id
  await app.command('play-track', { track_id: await id('一') })
  await until('song on the stage', () => session()?.title === '一')
  assert.equal(session().artist, '歌手 <测试>')
  assert.equal(session().durationMs, 40000)
  assert.match(tracks(session().lyricSource.lrcContent).lrc, /第一/)
  assert.ok(session().coverUrl)
  await until('clock runs', () => session().clock?.paused === false || clocks.at(-1)?.clock.paused === false)
  const pushed = session().updatedAt
  await app.command('toggle-play')
  await until('clock stops', () => clocks.at(-1)?.clock.paused)
  await app.command('seek-ms', { position_ms: 30000 })
  await until('clock jumps', () => Math.abs(clocks.at(-1).clock.positionMs - 30000) < 300)
  await app.command('adjust-lyric-offset', { delta_ms: 500, reset: false })
  await until('lyrics move', () => tracks(session().lyricSource.lrcContent).lrc.startsWith('[00:00.500]'))
  assert.ok(session().updatedAt > pushed)
  await app.command('toggle-play')
  step('song, lyrics, cover and clock on the stage')

  // Another program takes the stage; ours comes back with the next song.
  const { token } = stage.buildStageStatus()
  assert.equal((await raw({ port, token }, 'POST', '/stage/lyrics', { headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ title: '别人的歌' }) }))[0], 200)
  await until('detached', async() => (await app.state()).folia.stage.detached)
  assert.equal(session().title, '别人的歌')
  await app.command('next-track')
  await until('back on the stage', () => session()?.title === '三')
  assert.equal(session().lyricSource ?? null, null)
  bridge = make()
  await ask('link')
  await until('stage makes room for the link', async() => (await app.state()).folia.stage.state === 'paused' && !session())
  bridge.close()
  await until('stage again', () => session()?.title === '三', 14000)
  await app.folia('stage', false)
  await until('stage emptied', () => !session())
  await stage.setStageEnabled(false)
  step('the stage is shared politely')

  await app.command('toggle-plugin', { plugin_id: 'integration.folia-link' })
  await until('file removed', () => !existsSync(linkFile))
  assert.equal((await app.state()).folia.link.enabled, false)
  step('turning the plugin off closes the connection')
  console.log('Folia: all checks passed' + (online ? '' : ' (offline)'))
} finally {
  bridge?.close()
  for (const child of running) child.kill()
  await sleep(300)
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
}
process.exit(0)
