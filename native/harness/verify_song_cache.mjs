// Songs of a platform that were played stay on the device when the user wants that: they play again without their
// platform, the oldest go first, and nothing is left when it is switched off. LX_BROWSER names another browser, LX_SHOTS
// a folder for pictures.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)
// Silence of twenty seconds.
const bytes = 320000, wav = Buffer.alloc(44 + bytes)
wav.write('RIFF', 0); wav.writeUInt32LE(36 + bytes, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(bytes, 40)

let base = '', asked = [], works = true
const server = createServer((req, res) => {
  const [, kind, quality, id] = req.url.split('/')
  if (kind === 'script') {
    return res.end(`/**\n * @name A\n */
const { EVENT_NAMES, on, send, request } = lx
on(EVENT_NAMES.request, ({ info }) => new Promise((done, fail) => {
  const place = '/' + info.type + '/' + info.musicInfo.songmid
  request('${base}/ask' + place, {}, (error, response) => error || response.statusCode !== 200 ? fail(new Error('没有')) : done('${base}/song' + place))
}))
const all = { type: 'music', actions: ['musicUrl'], qualitys: ['128k', '320k', 'flac'] }
send(EVENT_NAMES.inited, { sources: { kw: all } })`)
  }
  if (kind === 'ask') {
    asked.push(`${quality} ${id}`)
    res.statusCode = works ? 200 : 404
    return res.end('{}')
  }
  res.writeHead(200, { 'Content-Type': 'audio/wav', 'Content-Length': wav.length })
  res.end(wav)
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
base = `http://127.0.0.1:${server.address().port}`

async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async () => (await fetch(web + '/api/snapshot')).json()
    const post = async (path, body) => (await fetch(web + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const ok = async (cmd, args = {}) => { const r = await post('/api/command', { cmd, ...args }); assert.equal(r.ok, true, r.error); return r.snapshot }
    const set = settings => ok('options', { action: { op: 'set', settings } })
    const until = async (what, test, seconds = 20) => {
      let s
      for (let i = 0; i < seconds * 20; i++) { s = await state(); if (test(s)) return s; await sleep(50) }
      assert.fail(`${what}: ${s.status_message} | ${asked.join(', ')} | ${JSON.stringify(s.kept_songs)}`)
    }
    const mcp = async args => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_options', arguments: args } })).result.content[0].text)
    const play = async n => {
      await ok('play-track', { track_id: `id:kw_${n}` })
      return until(`plays ${n}`, s => s.playback.playing && !s.playback.loading && s.playback.current_track?.id === `id:kw_${n}`)
    }
    await check({ web, state, ok, set, until, mcp, play })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}
const song = n => ({ id: `kw_${n}`, name: `曲${n}`, singer: '人', interval: '00:20', source: 'kw', meta: { songId: n, albumName: '', picUrl: null, qualitys: [], _qualitys: { '128k': {}, '320k': {}, flac: {} } } })
const files = async () => (await readdir(join(root, 'song-cache')).catch(() => [])).filter(f => f.endsWith('.audio')).length

try {
  await run(async ({ web, state, ok, set, until, mcp, play }) => {
    let s = await state()
    assert.deepEqual([s.options.song_cache, s.kept_songs], [0, { bytes: 0, songs: 0 }], 'nobody asked for it')
    await ok('set-volume', { volume: 0 })
    await ok('import-lx-source-online', { url: `${base}/script/A` })
    await until('the source', s => s.sources.scripts[0]?.phase === 'ready')
    const file = { type: 'playListPart_v2', data: { id: 'x', name: '测试', list: [1, 2, 3, 4, 5].map(song) } }
    s = (await (await fetch(web + '/api/import-list', { method: 'POST', body: JSON.stringify(file) })).json()).snapshot
    await ok('open-playlist', { playlist_id: s.playlists.find(l => l.name === '测试').id })
    await ok('set-auto-skip-on-error', { enabled: false })
    await ok('set-preferred-quality', { quality: '320k' })
    await set({ steps: [], retries: 0, prepare_next: false })
    await play(1)
    await sleep(500)
    assert.deepEqual([await files(), (await state()).kept_songs.songs], [0, 0])

    // Three songs of 320 KB each stay, and play when the source has nothing.
    await set({ song_cache: 1 })
    for (const n of [1, 2, 3]) {
      await play(n)
      await until(`keeps ${n}`, s => s.kept_songs.songs === n)
      await sleep(30)
    }
    assert.deepEqual((await state()).kept_songs, { bytes: wav.length * 3, songs: 3 })
    works = false
    asked = []
    for (const n of [2, 1, 3, 1]) await play(n)
    assert.deepEqual(asked, [], 'nobody was asked')
    await ok('seek', { position_sec: 15 })
    await until('goes on from there', s => s.playback.position_ms > 15200 && s.playback.position_ms < 19000)
    await ok('set-preferred-quality', { quality: 'flac' })
    await ok('play-track', { track_id: 'id:kw_2' })
    await until('another quality is asked for', () => asked.includes('flac 2'))
    await ok('set-preferred-quality', { quality: '320k' })

    // A fourth is one too many: the one heard longest ago goes.
    for (const n of [2, 3, 1]) await play(n)
    works = true
    await play(4)
    await until('the fourth', () => asked.includes('320k 4'))
    await sleep(500)
    assert.deepEqual([(await state()).kept_songs.songs, await files()], [3, 3])
    works = false
    asked = []
    await play(3)
    await play(1)
    assert.deepEqual(asked, [])
    await ok('play-track', { track_id: 'id:kw_2' })
    await until('it is gone', () => asked.includes('320k 2'))
    console.log('kept, played without the source, oldest first: ok')
  })
  await run(async ({ state, ok, set, until, mcp, play }) => {
    // Still there after a restart; the plugin decides.
    await until('counted', s => s.kept_songs.songs === 3)
    await until('the list', s => s.tracks.length === 5)
    asked = []
    await play(1)
    assert.deepEqual(asked, [])
    await ok('toggle-plugin', { plugin_id: 'library.song-cache' })
    await ok('play-track', { track_id: 'id:kw_3' })
    await until('not used when it is off', () => asked.includes('320k 3'))
    await ok('toggle-plugin', { plugin_id: 'library.song-cache' })
    // The playing one goes on when all are taken away.
    asked = []
    await play(1)
    let r = await mcp({ op: 'empty-songs' })
    assert.deepEqual([r.kept_songs, await files()], [{ bytes: 0, songs: 0 }, 0], JSON.stringify(r).slice(0, 300))
    await ok('seek', { position_sec: 12 })
    await until('plays on', s => s.playback.playing && s.playback.position_ms > 12300)
    // Also when its file is opened again, as another output device does.
    const { audio_devices: all } = await state()
    if (all.length) {
      await ok('set-audio-device', { device: all[0] })
      await until('on the device', s => s.playback.playing && !s.playback.loading && s.playback.current_track?.id === 'id:kw_1' && s.playback.position_ms > 13500)
      assert.doesNotMatch((await state()).status_message ?? '', /播放提示|放不了/, 'the song was opened again')
      assert.deepEqual(asked, [], 'it was not fetched again')
    }
    works = true
    await play(5)
    await until('keeps again', s => s.kept_songs.songs === 1)
    await writeFile(join(root, 'song-cache', 'mine.audio'), 'x')
    await set({ song_cache: 0 })
    assert.deepEqual([(await state()).kept_songs.songs, await readdir(join(root, 'song-cache'))], [0, ['mine.audio']], 'only its own files')
    console.log('restart, switched off, emptied: ok')
  })
  // Chosen and emptied in the settings, on a computer and on a phone.
  await run(async ({ web, state, ok, until, play }) => {
    const chrome = [process.env.LX_BROWSER, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p))
    assert.ok(chrome, 'this check needs a browser')
    const browser = spawn(chrome, ['--headless', '--disable-gpu', '--no-sandbox', '--use-mock-keychain', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${join(root, 'browser')}`, '--window-size=1200,900', '--no-first-run', 'about:blank'], { windowsHide: true, stdio: 'ignore' })
    try {
      let at, tab
      for (let i = 0; i < 150 && !at; i++) { at = await readFile(join(root, 'browser', 'DevToolsActivePort'), 'utf8').then(t => 'http://127.0.0.1:' + t.split('\n')[0].trim(), () => ''); if (!at) await sleep(100) }
      for (let i = 0; i < 50 && !tab; i++) { tab = await fetch(at + '/json').then(r => r.json()).then(l => l.find(t => t.type === 'page'), () => null); if (!tab) await sleep(100) }
      const socket = new WebSocket(tab.webSocketDebuggerUrl); await once(socket, 'open')
      let id = 0; const waits = new Map(), errors = []
      socket.onmessage = e => { const m = JSON.parse(e.data); if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text); waits.get(m.id)?.(m); waits.delete(m.id) }
      const send = (method, params = {}) => new Promise(done => { waits.set(++id, done); socket.send(JSON.stringify({ id, method, params })) })
      const page = async code => { const { result } = await send('Runtime.evaluate', { expression: `(async () => ${code})()`, awaitPromise: true, returnByValue: true }); assert.ok(!result.exceptionDetails, `${code}: ${result.exceptionDetails?.exception?.description}`); return result.result.value }
      const shows = async (what, code) => { for (let i = 0; i < 100; i++) { if (await page(code)) return; await sleep(100) } assert.fail(what) }
      const row = name => `[...document.querySelectorAll('.s-row')].find(r => (r.querySelector('span') || {}).textContent === '${name}')`
      const shot = async name => { if (process.env.LX_SHOTS) await writeFile(join(process.env.LX_SHOTS, name + '.png'), Buffer.from((await send('Page.captureScreenshot')).result.data, 'base64')) }
      await ok('activate-plugin', { plugin_id: 'language.zh-cn' })
      await send('Runtime.enable')
      works = true
      for (const [name, width, mobile] of [['computer', 1200, false], ['phone', 390, true]]) {
        await send('Emulation.setDeviceMetricsOverride', { width, height: 850, deviceScaleFactor: mobile ? 2 : 1, mobile })
        await page(`{ window.before = true }`)
        await send('Page.navigate', { url: web })
        await shows('the page', `!window.before && typeof snap === 'object' && !!snap && typeof setPage === 'function'`)
        await page(`{ settingsTab = 'play'; setPage('settings') }`)
        await shows('the choice', `!!${row('歌曲缓存')}`)
        assert.equal(await page(`!!${row('已缓存的歌曲')}`), false, 'nothing to empty yet')
        await page(`(s => { s.value = '2000'; s.dispatchEvent(new Event('change', { bubbles: true })) })(${row('歌曲缓存')}.querySelector('select'))`)
        await until('chosen', s => s.options.song_cache === 2000)
        for (const n of mobile ? [3, 4] : [1, 2]) { await play(n); await sleep(300) }
        await shows('what is kept', `!!${row('已缓存的歌曲')} && ${row('已缓存的歌曲')}.querySelector('small').textContent === '2 首 · 640 KB'`)
        await page(`${row('已缓存的歌曲')}.scrollIntoView({ block: 'center' })`)
        await sleep(400)
        await shot('song-cache-' + name)
        assert.ok(await page(`document.documentElement.scrollWidth <= innerWidth`), 'nothing sticks out')
        await page(`${row('已缓存的歌曲')}.querySelector('button').click()`)
        await until('emptied', s => s.kept_songs.songs === 0)
        await shows('the button goes', `!${row('已缓存的歌曲')}`)
        await ok('options', { action: { op: 'set', settings: { song_cache: 0 } } })
      }
      await ok('toggle-plugin', { plugin_id: 'library.song-cache' })
      await shows('no plugin, no choice', `!${row('歌曲缓存')}`)
      assert.deepEqual(errors, [])
      console.log('settings on a computer and a phone: ok')
    } finally {
      browser.kill()
      if (browser.exitCode === null) await once(browser, 'exit')
    }
  })
} finally {
  server.close()
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }).catch(() => {})
}
