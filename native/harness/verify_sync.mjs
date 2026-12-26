// Device sync of the release build against the sync code of the original application, in both roles.
// Everything runs on this computer with temporary data.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer as createHttp } from 'node:http'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const running = []
const until = async(hint, test, ms = 15000) => {
  const end = Date.now() + ms
  let value
  do {
    if ((value = await test())) return value
    await sleep(60)
  } while (Date.now() < end)
  assert.fail(hint)
}
const freePort = async() => {
  const server = createServer().listen(0, '127.0.0.1')
  await once(server, 'listening')
  const { port } = server.address()
  server.close()
  await once(server, 'close')
  return port
}
const song = (name, source = 'wy') => ({
  id: `${source}_${name}`, name, singer: '歌手', source, interval: '03:20',
  meta: { songId: name, albumName: '专辑「一」', picUrl: null, qualitys: [{ type: '320k', size: '8.1M' }], _qualitys: { '320k': { size: '8.1M' } }, albumId: 7 },
})
const ids = songs => songs.map(s => s.id)

async function original(root) {
  const child = spawn(process.execPath, [fileURLToPath(new URL('./tests/original_sync_host.mjs', import.meta.url)), root], { windowsHide: true, env: { ...process.env, COMPUTERNAME: '原版电脑' } })
  running.push(child)
  let problems = ''
  child.stderr.on('data', d => { problems += d })
  const waiting = new Map()
  const events = []
  createInterface({ input: child.stdout }).on('line', line => {
    const message = JSON.parse(line)
    if (message.event) return events.push(message)
    const [done, failed] = waiting.get(message.id)
    message.error ? failed(new Error(message.error)) : done(message.value)
  })
  let count = 0
  const run = (name, ...args) => new Promise((done, failed) => {
    waiting.set(++count, [done, failed])
    child.stdin.write(JSON.stringify({ id: count, run: name, args }) + '\n')
  })
  await until('original starts: ' + problems, () => events.some(e => e.event === 'ready'))
  const shape = async() => {
    const { lists, rules } = await run('data')
    return { default: ids(lists.defaultList), love: ids(lists.loveList), user: lists.userList.map(l => [l.id, l.name, ids(l.list)]), rules }
  }
  return { run, shape, events, problems: () => problems }
}
async function native(root) {
  await mkdir(join(root, 'plugins'), { recursive: true })
  const start = async() => {
    const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')],
      { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, COMPUTERNAME: '原生电脑' }, windowsHide: true })
    running.push(child)
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    return [child, line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]]
  }
  let [child, base] = await start()
  const state = async() => (await fetch(base + '/api/snapshot')).json()
  const command = async(cmd, args = {}, ok = true) => {
    const reply = await (await fetch(base + '/api/command', {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }),
    })).json()
    assert.equal(reply.ok, ok, `${cmd} ${JSON.stringify(args)} ${reply.error}`)
    return reply.snapshot
  }
  const sync = (op, args = {}, ok = true) => command('sync', { action: { op, ...args } }, ok)
  const shape = () => {
    const db = new DatabaseSync(join(root, 'library.sqlite'), { readOnly: true, timeout: 5000 })
    try {
      const songs = id => db.prepare('SELECT song,info FROM tracks WHERE album=? ORDER BY seq').all(id)
        .map(r => { const source = JSON.parse(r.song).source; return r.info ? JSON.parse(r.info).id : source.Online.id })
      const lists = db.prepare("SELECT id,name FROM albums WHERE id NOT IN ('favorites','history','queue','default') ORDER BY position").all()
      const rules = db.prepare("SELECT value FROM preferences WHERE key='dislike_rules'").get()?.value ?? ''
      return { default: songs('default'), love: songs('favorites'), user: lists.map(l => [l.id, l.name, songs(l.id)]), rules }
    } finally { db.close() }
  }
  const restart = async() => {
    child.kill()
    await once(child, 'exit')
    ;[child, base] = await start()
  }
  const track = async name => (await state()).tracks.find(t => t.title === name)?.id
  const stop = async() => { child.kill(); await once(child, 'exit') }
  return { state, command, sync, shape, restart, track, stop, start: async() => { [child, base] = await start() } }
}
const same = (hint, a, b, extra = () => true) => until(hint, async() => {
  const [x, y] = [await a.shape(), await b.shape()]
  same.last = 'equal, but not as expected: ' + JSON.stringify({ rules: x.rules, ...x }).slice(0, 1500)
  try { assert.deepEqual(x, y) } catch (error) { same.last = error.message; return false }
  return extra(x)
}).catch(error => { throw new Error(hint + '\n' + (error.message === hint ? same.last : error.message) + (process.env.LX_HOST_LOG ? '\n' + [a, b].map(x => x.problems?.() ?? '').join('').slice(-9000) : '')) })

const root = await mkdtemp(join(tmpdir(), 'lx-sync-'))
const seedNative = async(app, folder) => {
  const file = join(root, folder + '.json')
  await writeFile(file, JSON.stringify({ type: 'playListPart_v2', data: { id: 'x', name: '原生歌单', list: [song('甲'), song('共有'), song('乙', 'kg'), song('丙', 'tx')] } }))
  await app.command('import-backup', { source_path: file })
  const { id } = (await app.state()).playlists.find(l => l.name === '原生歌单')
  await app.command('open-playlist', { playlist_id: id })
  for (const name of ['甲', '共有']) {
    const track = await app.track(name)
    await app.command('toggle-like', { track_id: track })
    await app.command('remove-track-from-playlist', { track_id: track })
  }
}
const seedOriginal = async app => {
  await app.run('list', 'list_music_add', 'love', [song('丁'), song('共有')], 'bottom')
  await app.run('list', 'list_create', -1, [{ id: 'userlist_o', name: '原版歌单', source: 'wy', sourceListId: '123', locationUpdateTime: null }])
  await app.run('list', 'list_music_add', 'userlist_o', Array.from({ length: 300 }, (_, i) => song('批量' + i, 'mg')), 'bottom')
  await app.run('dislike', 'dislike_music_add', [{ name: '噪音', singer: '某人' }])
}

/** Edits on both sides while connected; both must end up equal after each. */
async function live(app, old) {
  const step = async(hint, edit, extra) => { await edit(); await same(hint, app, old, extra) }
  await step('original adds', () => old.run('list', 'list_music_add', 'love', [song('新歌'), song('B站', 'bili')], 'top'), x => x.love.includes('wy_新歌'))
  await step('original moves a song', () => old.run('list', 'list_music_update_position', 'love', 1, ['wy_新歌']))
  await step('original reorders lists', () => old.run('list', 'list_update_position', 0, ['userlist_o']))
  await step('original moves between lists', () => old.run('list', 'list_music_move', 'userlist_o', 'default', [song('批量3', 'mg')], 'top'), x => x.default.includes('mg_批量3'))
  await step('original removes', () => old.run('list', 'list_music_remove', 'love', ['wy_新歌']), x => !x.love.includes('wy_新歌'))
  await step('original renames', async() => {
    const { lists } = await old.run('data')
    const { list, ...info } = lists.userList.find(l => l.id === 'userlist_o')
    await old.run('list', 'list_update', [{ ...info, name: '改名' }])
  }, x => x.user.some(l => l[1] === '改名'))
  await step('original dislikes', () => old.run('dislike', 'dislike_music_add', [{ name: 'Noise', singer: '' }]), x => x.rules.endsWith('\nnoise'))

  await step('native creates a list', () => app.command('create-playlist', { name: '原生新建' }), x => x.user.some(l => l[1] === '原生新建'))
  await app.command('open-playlist', { playlist_id: 'native:userlist_o' })
  const id = await app.track('批量5')
  await step('native likes', () => app.command('toggle-like', { track_id: id }), x => x.love.includes('mg_批量5'))
  await step('native removes a song', () => app.command('remove-track-from-playlist', { track_id: id }), x => !x.user.find(l => l[0] === 'userlist_o')[2].includes('mg_批量5'))
  await step('native renames', () => app.command('rename-playlist', { playlist_id: 'native:userlist_o', new_name: '再改名' }))
  await step('native blocks a singer', () => app.command('set-dislike-rules', { rules: '@某人\n噪音@某人' }), x => x.rules === '@某人\n噪音@某人')
  await step('original clears a list', async() => old.run('list', 'list_music_clear', [(await app.shape()).user.find(l => l[1] === '原生歌单')[0]]), x => x.user.find(l => l[1] === '原生歌单')[2].length === 0)
  await step('original deletes a list', () => old.run('list', 'list_remove', ['userlist_o']), x => !x.user.some(l => l[0] === 'userlist_o'))
  // The open list was deleted elsewhere, so the shell must have left it.
  await until('native shows another list', async() => (await app.state()).active_playlist_id === 'native:favorites')
  await Promise.all([
    old.run('list', 'list_music_add', 'default', [song('同时一')], 'bottom'),
    app.command('create-playlist', { name: '同时二' }),
  ])
  await same('edits at the same time', app, old, x => x.default.includes('wy_同时一') && x.user.some(l => l[1] === '同时二'))
  await step('original overwrites everything', async() => {
    const { lists } = await old.run('data')
    await old.run('list', 'list_data_overwrite', { ...lists, loveList: [song('只剩这首')] })
  }, x => x.love.length === 1)
}

async function nativeServes() {
  const app = await native(join(root, 'a'))
  const old = await original(join(root, 'a-original'))
  await seedNative(app, 'a')
  await seedOriginal(old)
  let snap = await app.state()
  assert.equal(snap.sync.enabled, true)
  assert.equal(snap.sync.role, 'off')
  await app.sync('serve', { enabled: true, port: 0 }, false)
  await app.sync('choose', { mode: 'cancel' }, false)
  const port = await freePort()
  await app.sync('serve', { enabled: true, port })
  snap = await until('server runs', async() => { const s = await app.state(); return s.sync.running && s })
  const host = `http://127.0.0.1:${port}`
  await assert.rejects(old.run('connect', host, snap.sync.code === '000000' ? '111111' : '000000'))
  await old.run('connect', host, snap.sync.code)
  snap = await until('choice', async() => { const s = await app.state(); return s.sync.choice && s })
  // The original asks macOS itself for the name.
  const named = process.platform === 'darwin' ? snap.sync.choice.device : '原版电脑'
  assert.ok(named); assert.deepEqual(snap.sync.choice, { device: named, kind: 'list' })
  await app.sync('choose', { mode: 'merge_local_remote' })
  await until('original is connected', async() => (await old.run('status')).status)
  await same('first merge', app, old, x => x.love.length === 3 && x.user.length === 2 && x.rules === '噪音@某人')
  await until('device listed', async() => (await app.state()).sync.devices[0]?.connected)
  await live(app, old)

  // Both change while apart; the stored key is enough to come back, without a question.
  await old.run('stop')
  await until('device left', async() => !(await app.state()).sync.devices[0].connected)
  await old.run('list', 'list_music_add', 'love', [song('离线原版')], 'top')
  await app.command('create-playlist', { name: '离线原生' })
  await old.run('connect', host)
  await same('after a break', app, old, x => x.love.includes('wy_离线原版') && x.user.some(l => l[1] === '离线原生'))
  assert.equal((await app.state()).sync.choice, null)

  const { id } = (await app.state()).sync.devices[0]
  const config = await readFile(join(root, 'a/sync/config.json'), 'utf8')
  assert.ok(JSON.parse(config).devices[id].key.startsWith('dpapi:') || process.platform !== 'win32')
  await app.sync('remove-device', { id })
  await until('removed device is cut off', async() => !(await old.run('status')).status)
  await assert.rejects(old.run('connect', host))
  await app.command('toggle-plugin', { plugin_id: 'integration.device-sync' })
  await assert.rejects(fetch(host + '/hello'))
  await app.sync('serve', { enabled: true }, false)
  console.log('native serves, original connects: ok')
}

async function originalServes() {
  const app = await native(join(root, 'b'))
  const old = await original(join(root, 'b-original'))
  await seedNative(app, 'b')
  await seedOriginal(old)
  const port = await freePort()
  await old.run('serve', port)
  await app.sync('connect', { host: 'ftp://x' }, false)
  await app.sync('connect', { host: `127.0.0.1:${port}` })
  await until('needs a code', async() => (await app.state()).sync.needs_code)
  const { code } = await old.run('status')
  await app.sync('connect', { host: `127.0.0.1:${port}`, code })
  await until('original asks', () => old.events.some(e => e.event === 'ask' && e.name === '原生电脑'))
  await old.run('choose', 'merge_remote_local')
  await until('connected', async() => { const s = (await app.state()).sync; return s.running && !s.message && s.server && (process.platform === 'darwin' || s.server === '原版电脑') })
  await same('first merge', app, old, x => x.love.length === 3 && x.user.length === 2 && x.rules === '噪音@某人')
  await live(app, old)

  // The native client comes back by itself after a restart.
  await app.stop()
  await old.run('list', 'list_music_add', 'love', [song('离线原版')], 'top')
  await app.start()
  await same('after a restart', app, old, x => x.love.includes('wy_离线原版'))
  // A copy from before the overwrite brings everything back on both sides.
  const { history } = (await app.state()).sync
  assert.ok(history.length)
  await app.sync('restore', { id: history.find(h => h.songs > 3).id })
  await same('restored', app, old, x => x.love.length > 1)
  await app.sync('disconnect')
  await until('left', async() => !(await old.run('status')).devices.length)
  console.log('original serves, native connects: ok')
}

/** Two native computers that only share a WebDAV folder. */
async function cloud() {
  const files = new Map()
  let count = 0
  const server = createHttp((req, res) => {
    const parts = []
    req.on('data', d => parts.push(d)).on('end', () => {
      const file = files.get(req.url)
      const answer = (status, body = '') => {
        const now = files.get(req.url)
        res.writeHead(status, now ? { ETag: `"${now.tag}"` } : {}).end(body)
      }
      if (req.headers.authorization !== 'Basic ' + Buffer.from('用户:密码').toString('base64')) return answer(401)
      if (req.method === 'PROPFIND') return answer(207)
      if (req.method === 'MKCOL') return answer(405)
      if (req.method === 'GET') return file ? answer(req.headers['if-none-match'] === `"${file.tag}"` ? 304 : 200, req.headers['if-none-match'] === `"${file.tag}"` ? '' : file.body) : answer(404)
      if (req.headers['if-match'] && req.headers['if-match'] !== `"${file?.tag}"` || req.headers['if-none-match'] && file) return answer(412)
      files.set(req.url, { tag: ++count, body: Buffer.concat(parts) })
      answer(201)
    })
  }).listen(0, '127.0.0.1')
  await once(server, 'listening')
  try {
    const [a, b] = [await native(join(root, 'c')), await native(join(root, 'd'))]
    await seedNative(a, 'c')
    const act = (app, op, args = {}, ok = true) => app.command('cloud', { action: { op, ...args } }, ok)
    const settled = (app, text) => until(text, async() => { const { cloud: c } = await app.state(); return !c.busy && c.message.includes(text) })
    await act(a, 'sync', {}, false)
    const settings = { url: `http://127.0.0.1:${server.address().port}/dav`, user: '用户', path: '/LX_Music/', auto: true }
    await act(a, 'configure', { ...settings, pass: '密码' })
    await until('first upload', () => files.has('/dav/LX_Music/playlists.json'))
    // An empty computer takes everything without a question.
    await act(b, 'configure', { ...settings, pass: '密码' })
    await same('empty device', a, b, x => x.love.length === 2 && x.user.length === 1)
    await a.command('create-playlist', { name: '自动上传' })
    await until('uploaded by itself', () => files.get('/dav/LX_Music/playlists.json').body.includes('自动上传'))
    await act(b, 'sync')
    await same('second device follows', a, b, x => x.user.some(l => l[1] === '自动上传'))
    const document = JSON.parse(files.get('/dav/LX_Music/playlists.json').body)
    assert.equal(document.version, '2')
    assert.deepEqual(Object.keys(document.data).sort(), ['defaultList', 'loveList', 'tempList', 'userList'])

    const script = join(root, 'source.js')
    await writeFile(script, "/**\n * @name 云端音源\n * @version 1.0.0\n */\nglobalThis.lx && lx.on('request', () => {})\n")
    await a.command('import-lx-source-script', { path: script })
    await act(a, 'upload-sources')
    await settled(a, '已上传 1 个')
    await act(b, 'download-sources')
    await until('source installed', async() => (await b.state()).plugins.some(p => p.manifest.name.includes('云端音源')))
    const text = JSON.stringify((await a.state()).cloud) + await readFile(join(root, 'c/sync/cloud.json'), 'utf8')
    assert.ok(!text.includes('密码'))
    await a.command('toggle-plugin', { plugin_id: 'integration.webdav-sync' })
    assert.equal((await a.state()).cloud.enabled, false)
    assert.equal((await a.state()).sync.enabled, true)
    await act(a, 'sync', {}, false)
    console.log('WebDAV: ok')
  } finally { server.close() }
}

/** Custom sources between two native computers. Both keep what they removed or prefer. */
async function sources() {
  const [a, b] = [await native(join(root, 'e')), await native(join(root, 'f'))]
  const add = async(app, folder, name, version, more = '') => {
    const file = join(root, `${folder}-${name}.js`)
    await writeFile(file, `/**\n * @name ${name}\n * @version ${version}\n */\n// ${more}\nglobalThis.lx && lx.on('request', () => {})\n`)
    await app.command('import-lx-source-script', { path: file })
  }
  const list = async app => Object.fromEntries((await app.state()).plugins.filter(p => p.manifest.id.startsWith('user.source.')).map(p => [p.manifest.name, p.manifest.version]))
  const has = (hint, app, want) => until(hint, async() => { try { assert.deepEqual(await list(app), want); return true } catch { return false } }).catch(async() => assert.deepEqual(await list(app), want, hint))
  await add(a, 'e', '甲音源', '1.0.0', 'key-of-the-user')
  await add(a, 'e', '共有音源', '1.9.0')
  await add(b, 'f', '共有音源', '1.10.0')
  await add(b, 'f', '乙音源', '2.0.0')
  const first = (await b.state()).active_lx_source
  const port = await freePort()
  await a.sync('serve', { enabled: true, port })
  const { code } = (await until('server runs', async() => { const s = await a.state(); return s.sync.running && s })).sync
  await b.sync('connect', { host: `127.0.0.1:${port}`, code })
  const all = { 甲音源: '1.0.0', 共有音源: '1.10.0', 乙音源: '2.0.0' }
  await has('a gets what it lacks', a, all).catch(async error => {
    for (const app of [a, b]) { const s = await app.state(); console.error(s.status_message, JSON.stringify({ ...s.sync, qr: '' })) }
    throw error
  })
  await has('b gets what it lacks', b, all)
  const said = await b.state()
  assert.equal(said.active_lx_source, first, 'the preferred source stays')
  assert.deepEqual(said.sync.kinds, ['dislike', 'list', 'source', 'settings'])
  assert.equal(said.sync.message, '')

  // Removed on one computer only, and it does not come back.
  const gone = (await a.state()).plugins.find(p => p.manifest.name === '乙音源').manifest.id
  await a.command('remove-user-plugin', { plugin_id: gone })
  await add(a, 'e', '甲音源', '1.0.1', 'key-of-the-user')
  await has('an update follows', b, { ...all, 甲音源: '1.0.1' })
  await sleep(3000)
  await has('it stays removed', a, { 甲音源: '1.0.1', 共有音源: '1.10.0' })
  await b.sync('share', { kind: 'source', enabled: false })
  await add(a, 'e', '丙音源', '1.0.0')
  await sleep(4000)
  await has('nothing moves while it is off', b, { ...all, 甲音源: '1.0.1' })
  await b.sync('share', { kind: 'source', enabled: true })
  await has('on again', b, { ...all, 甲音源: '1.0.1', 丙音源: '1.0.0' })
  // Plugins only when both want them, and not the one that was left out. A theme arrives, but is not put on.
  const theme = (id, name) => writeFile(join(root, 'e/plugins/themes', id + '.plugin.json'), JSON.stringify({ id: 'user.theme.' + id, name, version: '1.0.0', group: 'theme', runtime: 'declarative-file', author: 'x', description: '主题', provides: ['ui.theme'], permissions: [{ kind: 'pure' }], platforms: ['web'], editable: true, config: { accent: '#123456' } }))
  await mkdir(join(root, 'e/plugins/themes'), { recursive: true })
  await theme('sea', '海蓝'); await theme('own', '不分享')
  await a.command('reload-user-plugins')
  await a.sync('pick', { one: 'plugin:user.theme.own', enabled: false })
  await a.sync('share', { kind: 'plugin', enabled: true })
  await a.sync('share', { kind: 'songs', enabled: true }, false)
  await sleep(2500)
  const themes = async() => (await b.state()).plugins.filter(p => /^user\.theme\.(sea|own)$/.test(p.manifest.id)).map(p => [p.manifest.name, p.active])
  assert.deepEqual(await themes(), [])
  await b.sync('share', { kind: 'plugin', enabled: true })
  await until('the theme', async() => (await themes()).length)
  await sleep(2500)
  assert.deepEqual(await themes(), [['海蓝', false]])
  await a.sync('pick', { one: 'plugin:user.theme.own', enabled: true })
  await until('the other theme', async() => (await themes()).length === 2)
  console.log('custom sources and plugins: ok')
}

try {
  const results = await Promise.allSettled([nativeServes(), originalServes(), cloud(), sources()])
  for (const r of results) if (r.status === 'rejected') console.error(r.reason)
  assert.ok(results.every(r => r.status === 'fulfilled'))
  assert.ok((await readdir(root)).length)
} finally {
  for (const child of running) child.kill()
  await sleep(300)
  await rm(root, { recursive: true, force: true, maxRetries: 5 })
}
