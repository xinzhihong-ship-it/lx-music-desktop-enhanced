// The heart, adding songs to lists from everywhere, the button that floats above a list, colours as codes, a background from
// the gallery that stays while the keyboard is open, and the screen that stays on beside the lyrics. Every point is tried,
// the ones that fail are named at the end. LX_BROWSER names another browser, LX_SHOTS a folder for pictures.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { crc32, deflateSync, inflateSync } from 'node:zlib'

const root = await mkdtemp(join(tmpdir(), 'lx-handy-')), music = join(root, 'music')
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins')); await mkdir(music)
function wav(title) {
  const part = (kind, data) => { const n = Buffer.alloc(4); n.writeUInt32LE(data.length); return Buffer.concat([Buffer.from(kind), n, data, Buffer.alloc(data.length & 1)]) }
  const sound = Buffer.alloc(16); sound.writeUInt16LE(1, 0); sound.writeUInt16LE(1, 2); sound.writeUInt32LE(8000, 4); sound.writeUInt32LE(16000, 8); sound.writeUInt16LE(2, 12); sound.writeUInt16LE(16, 14)
  return part('RIFF', Buffer.concat([Buffer.from('WAVE'), part('fmt ', sound), part('LIST', Buffer.concat([Buffer.from('INFO'), part('INAM', Buffer.from(title + '\0')), part('IART', Buffer.from('甲\0'))])), part('data', Buffer.alloc(960000))]))
}
const COUNT = 60, name = n => '第' + String(n).padStart(3, '0') + '首'
for (let n = 1; n <= COUNT; n++) await writeFile(join(music, String(n).padStart(3, '0') + '.wav'), wav(name(n)))
/** A picture that is darker at its foot. */
function png(w, h, rgb) {
  const part = (kind, data) => { const n = Buffer.alloc(4), c = Buffer.alloc(4), body = Buffer.concat([Buffer.from(kind), data]); n.writeUInt32BE(data.length); c.writeUInt32BE(crc32(body)); return Buffer.concat([n, body, c]) }
  const head = Buffer.alloc(13); head.writeUInt32BE(w, 0); head.writeUInt32BE(h, 4); head[8] = 8; head[9] = 2
  const row = y => Buffer.concat([Buffer.from([0]), Buffer.alloc(w * 3, Buffer.from(rgb.map(c => Math.round(c * (1 - y / h)))))])
  return Buffer.concat([Buffer.from('89504e470d0a1a0a', 'hex'), part('IHDR', head), part('IDAT', deflateSync(Buffer.concat(Array.from({ length: h }, (_, y) => row(y))))), part('IEND', Buffer.alloc(0))])
}

const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
const web = String((await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0]).match(/http:\/\/127\.0\.0\.1:\d+/)[0]
let browser; const failed = []
const point = async (what, test) => { try { await test(); console.log('ok   ' + what) } catch (e) { failed.push(what); console.log('FAIL ' + what + ': ' + String(e.message).replace(/\s+/g, ' ').slice(0, 500)) } }
try {
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const ask = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const ok = async (cmd, args) => { const r = await ask(cmd, args); assert.equal(r.ok, true, `${cmd}: ${r.error}`); return r }
  const soon = async (what, test) => { let s; for (let i = 0; i < 60; i++) { if (test(s = await state())) return s; await sleep(100) } assert.fail(`${what}: ${s.active_playlist_id} ${s.tracks.length} ${s.status_message}`) }
  await ok('activate-plugin', { plugin_id: 'language.zh-cn' })
  await ok('import-local-paths', { paths: [music] })
  await ok('open-playlist', { playlist_id: 'local:all' })
  const s = await soon('all songs', s => s.active_playlist_id === 'local:all' && s.tracks.length === COUNT)
  const of = n => s.tracks.find(t => t.title === name(n)).id
  const own = (await ok('create-playlist', { name: '跑步' })).snapshot.playlists.find(l => l.name === '跑步').id
  const songsOf = async id => { await ok('open-playlist', { playlist_id: id }); const t = (await state()).tracks.map(t => t.title); await ok('open-playlist', { playlist_id: 'local:all' }); return t }
  // Songs of a platform play, and another list is on screen: the playlist is the only place that knows them.
  await ok('create-user-plugin', { group_id: 'integration', slug: 'mine', name: '我的平台' })
  await ok('save-user-plugin', { relative_path: 'scripts/mine.js', content: `lx.platform({ id: 'mine', name: '我的平台', async search({ text, page }) {
    return { songs: Array.from({ length: 5 }, (_, i) => ({ id: text + i, name: text + i, singer: '乙', duration: 200 })), total: 5 } } })` })
  await soon('the platform', s => s.platforms.some(p => p.id === 'mine'))

  const chrome = [process.env.LX_BROWSER, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p))
  assert.ok(chrome, 'this check needs a browser')
  browser = spawn(chrome, ['--headless', '--disable-gpu', '--no-sandbox', '--use-mock-keychain', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${join(root, 'browser')}`, '--window-size=1200,900', '--no-first-run', 'about:blank'], { windowsHide: true })
  let at; for (let i = 0; i < 150 && !at; i++) { at = await readFile(join(root, 'browser', 'DevToolsActivePort'), 'utf8').then(t => 'http://127.0.0.1:' + t.split('\n')[0].trim(), () => ''); if (!at) await sleep(100) }
  assert.ok(at, 'no browser')
  let tab; for (let i = 0; i < 50 && !tab; i++) { tab = await fetch(at + '/json').then(r => r.json()).then(l => l.find(t => t.type === 'page'), () => null); if (!tab) await sleep(100) }
  const socket = new WebSocket(tab.webSocketDebuggerUrl); await once(socket, 'open')
  let id = 0; const waits = new Map(), errors = []
  socket.onmessage = e => { const m = JSON.parse(e.data); if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text); waits.get(m.id)?.(m) }
  const call = (method, params = {}) => new Promise(r => { waits.set(++id, r); socket.send(JSON.stringify({ id, method, params })) })
  const run = async code => { const r = (await call('Runtime.evaluate', { expression: `(async()=>{${code}})()`, awaitPromise: true, returnByValue: true })).result; assert.ok(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value }
  const until = async (what, code, want) => { let got; for (let i = 0; i < 30; i++) { got = await run(code); if (want === undefined ? got : JSON.stringify(got) === JSON.stringify(want)) return got; await sleep(100) } assert.fail(`${what}: ${JSON.stringify(got)}`) }
  const shot = async name => { if (process.env.LX_SHOTS) { await mkdir(process.env.LX_SHOTS, { recursive: true }); await writeFile(join(process.env.LX_SHOTS, name + '.png'), Buffer.from((await call('Page.captureScreenshot', { format: 'png' })).result.data, 'base64')) } }
  await call('Page.enable'); await call('Runtime.enable'); await call('Emulation.setFocusEmulationEnabled', { enabled: true })
  const size = (width, height, mobile = false) => call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile })
  const open = async (width, height, mobile) => {
    await size(width, height, mobile)
    await run('window.before = true'); await call('Page.navigate', { url: web })
    await until('the page', 'return !window.before && typeof snap !== "undefined" && !!snap')
  }
  /** What is there and can be pressed, by its text or its name. */
  const KEY = (text, inside = '') => `[...document.querySelectorAll(${JSON.stringify(inside + ' button,' + inside + ' [role=menuitem]')})].findLast(b => b.offsetWidth && (b.textContent.trim() === '${text}' || b.getAttribute('aria-label') === '${text}' || b.title === '${text}'))`
  const press = async (text, inside) => { await until('the button ' + text, `return !!${KEY(text, inside)}`); await run(`${KEY(text, inside)}.click()`) }
  const away = () => run(`document.querySelectorAll('dialog[open]').forEach(d => d.close()); typeof closeMenu === 'function' && closeMenu()`)
  const liked = async () => (await state()).playback.current_track?.liked

  await open(1200, 850)
  await ok('open-playlist', { playlist_id: 'local:all' }); await soon('all songs again', s => s.active_playlist_id === 'local:all' && s.tracks.length === COUNT)
  await ok('play-track', { track_id: of(40) }); await soon('it plays', s => s.playback.current_track?.title === name(40) && s.playback.playing)
  await until('the page knows', `return (snap.playback.current_track || {}).title`, name(40))

  await point('the locate button floats at the lower right of the list', async () => {
    await run(`return openPlaylist('local:all')`); await until('the songs', 'return page === "library" && snap.tracks.length', COUNT); await run(`document.getElementById('stage').scrollTop = 0`); await sleep(300)
    const PLACE = `const b = document.querySelector('#stage .list-now').getBoundingClientRect(), v = document.getElementById('stage').getBoundingClientRect(), f = null?.getBoundingClientRect(); return [Math.round(v.right - b.right), Math.round(Math.min(v.bottom, f ? f.top : 1e9) - b.bottom), Math.round(b.width)]`
    await shot('float'); const top = await run(PLACE)
    assert.ok(top[0] >= 0 && top[0] < 60 && top[1] >= 0 && top[1] < 60 && top[2] === 40, 'at the top of the list: ' + top)
    await run(`document.getElementById('stage').scrollTop = 900`); await sleep(200)
    assert.deepEqual(await run(PLACE), top, 'it stays there')
    await run(`document.querySelector('#stage .list-now').click()`)
    await until('the song', `const row = [...document.querySelectorAll('#stage .track-row')].find(r => r.textContent.includes('${name(40)}')); if (!row) return false; const r = row.getBoundingClientRect(), v = document.getElementById('stage').getBoundingClientRect(); return r.top >= v.top && r.bottom <= v.bottom`)
  })
  await point('the heart in the player bar is for the favourites', async () => {
    assert.equal(!!await liked(), false)
    await press('喜欢', '#lcdMore'); await soon('liked', s => s.playback.current_track?.liked)
    await press('取消喜欢', '#lcdMore'); await soon('not any more', s => !s.playback.current_track?.liked)
  })
  await point('the lyrics page has a heart and a button that adds to a list', async () => {
    await run(`if (page !== 'lyrics') toggleLyricsStage()`); await until('lyrics', 'return page', 'lyrics')
    await press('喜欢', '.now'); await soon('liked', s => s.playback.current_track?.liked)
    await until('it says so', `return !!${KEY('取消喜欢', '.now')}`); await shot('lyrics')
    await press('添加到歌单', '.now'); await press('跑步'); await sleep(300); await shot('collect'); await away()
    assert.deepEqual(await songsOf(own), [name(40)])
    await run(`if (page === 'lyrics') toggleLyricsStage()`)
  })
  await point('a song in the playlist goes to a list, also one of a platform', async () => {
    await ok('search-online', { query: '歌', source: 'mine', search_lists: false })
    const found = await soon('the songs', s => s.active_playlist_id === 'search:mine:歌' && s.tracks.length === 5)
    await ok('play-track', { track_id: found.tracks[1].id })
    await run(`return openPlaylist('local:all')`)
    await until('the list of this computer', 'return snap.active_playlist_id', 'local:all')
    await run(`return showQueue(true)`); await until('the queue', `return document.querySelectorAll('#queuePanel .q-row').length`, 5)
    await run(`const r = document.querySelectorAll('#queuePanel .q-row')[3]; r.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 900, clientY: 300 }))`)
    await press('添加到歌单'); await sleep(200); await shot('queue-menu'); await press('跑步'); await sleep(300); await away()
    assert.ok((await songsOf(own)).includes('歌3'), 'not in the list: ' + (await state()).status_message)
    await run(`return showQueue(false)`)
  })
  await point('songs that only wait and songs only in 我喜欢 go to a list together', async () => {
    await ok('search-online', { query: '排', source: 'mine', search_lists: false })
    const found = await soon('the songs', s => s.active_playlist_id === 'search:mine:排' && s.tracks.length === 5), [waits, loved] = found.tracks.map(t => t.id)
    await ok('lists', { action: { op: 'queue', track_ids: [waits] } }); await ok('lists', { action: { op: 'add', list_id: 'native:favorites', track_ids: [loved] } })
    await ok('open-playlist', { playlist_id: 'local:all' }); await soon('another list', s => s.active_playlist_id === 'local:all')
    const r = await ask('lists', { action: { op: 'add', list_id: own, track_ids: [waits, loved] } }); assert.equal(r.ok, true, 'both at once: ' + r.error)
    const all = await songsOf(own); assert.ok(all.includes('排0') && all.includes('排1'), String(all))
  })
  await point('what takes songs away still asks for songs on screen', async () => {
    const r = await ask('lists', { action: { op: 'dislike', track_ids: [(await state()).playback.current_track.id.replace(/歌1/, '歌4')] } })
    assert.equal(r.ok, false); assert.match(r.error, /未找到/)
  })
  const themes = []
  await point('a colour of the theme can be typed', async () => {
    await ok('appearance', { action: { op: 'new', name: '我的' } }).then(r => themes.push(r.snapshot.appearance.active))
    await run(`setPage('settings'); typeof settingsTab !== 'undefined' && (settingsTab = 'look'); render()`).catch(() => {})
    await until('the field', `return !!document.querySelector('[data-theme-code="accent"]')`)
    await run(`document.querySelector('[data-theme-code="accent"]').scrollIntoView({ block: 'center' })`); await sleep(200); await shot('codes')
    await run(`const f = document.querySelector('[data-theme-code="accent"]'); f.focus(); f.value = '3a7'; f.dispatchEvent(new Event('change', { bubbles: true }))`)
    await soon('the colour', s => s.theme.accent.toUpperCase() === '#33AA77')
    await run(`const f = document.querySelector('[data-theme-code="accent"]'); f.focus(); f.value = '不是颜色'; f.dispatchEvent(new Event('change', { bubbles: true }))`)
    await sleep(300); assert.equal((await state()).theme.accent.toUpperCase(), '#33AA77', 'nonsense changes nothing')
  })
  await point('a picture of this device becomes the background', async () => {
    // The first connection is dead after the chooser of the system: it is tried once more.
    const pic = png(50, 80, [200, 60, 30]).toString('base64')
    await run(`const real = fetch; window.fetchWas = real; let times = 0; window.fetch = (u, o) => String(u).includes('upload-picture') && !times++ ? Promise.reject(new TypeError('gone')) : real(u, o); window.testFile = new File([Uint8Array.from(atob('${pic}'), c => c.charCodeAt(0))], 'a.png', { type: 'image/png' })`)
    await until('the button', `return !!document.querySelector('[onclick="sendPicture()"]')`)
    await run(`document.querySelector('[onclick="sendPicture()"]').click(); const d = new DataTransfer(); d.items.add(testFile); const f = fileField; f.files = d.files; f.onchange()`)
    await soon('the picture', s => s.theme.picture); await run('window.fetch = fetchWas')
    await size(360, 640, true); await run(`document.querySelector('[onclick="sendPicture()"]').scrollIntoView({ block: 'center' })`); await sleep(300); await shot('pick'); await size(1200, 850)
    const send = body => fetch(web + '/api/upload-picture?have=', { method: 'POST', body }).then(async r => r.ok ? r.json() : { ok: false, error: r.status })
    const r = await send(png(60, 90, [30, 90, 200])); assert.equal(r.ok, true, String(r.error))
    assert.match((await state()).theme.picture, /\.(png|jpg)$/)
    assert.equal((await send('text')).ok, false); assert.match((await state()).theme.picture, /\.(png|jpg)$/)
    assert.deepEqual((await readdir(tmpdir())).filter(n => n.startsWith('lx-picture-' + child.pid + '-')), [], 'nothing is left behind')
  })
  await point('the background stays as large while a keyboard is open', async () => {
    const pic = join(root, 'tall.png'); await writeFile(pic, png(60, 90, [30, 90, 200])); await ok('appearance', { action: { op: 'picture', path: pic } }); await ok('appearance', { action: { op: 'edit', theme: { dim: 0 } } })
    await call('Emulation.setUserAgentOverride', { userAgent: 'Mozilla/5.0 (Linux; Android 13; Pixel 6) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/120.0.0.0 Mobile Safari/537.36 LXMusicApp/0.1.0' })
    await open(390, 800, true); await until('the picture', `return document.documentElement.classList.contains('pictured')`)
    // The picture is darker at its foot, so a smaller one has other colours at the same place.
    const colour = async () => {
      const raw = Buffer.from((await call('Page.captureScreenshot', { format: 'png', clip: { x: 4, y: 200, width: 1, height: 1, scale: 1 } })).result.data, 'base64'), parts = []
      for (let at = 8; at < raw.length; at += raw.readUInt32BE(at) + 12) if (raw.toString('latin1', at + 4, at + 8) === 'IDAT') parts.push(raw.subarray(at + 8, at + 8 + raw.readUInt32BE(at)))
      return [...inflateSync(Buffer.concat(parts)).subarray(1, 4)]
    }
    const near = (a, b) => a.every((v, i) => Math.abs(v - b[i]) < 6)
    await sleep(300); await shot('ground'); const before = await colour(); assert.ok(before[2] > 120 && before[0] < 60, 'the picture is seen: ' + before)
    await run(`const f = document.createElement('input'); f.id = 'typed'; document.body.append(f); f.focus(); phoneEdges(0, 0, 0, 0, 320)`); await size(390, 480, true); await sleep(400); await shot('keyboard')
    assert.equal(await run('return innerHeight'), 480); const during = await colour(); assert.ok(near(before, during), `with the keyboard: ${before} became ${during}`)
    await size(390, 800, true); await run(`document.getElementById('typed').remove(); phoneEdges(0, 0, 0, 0, 0)`); await sleep(300); assert.ok(near(before, await colour()), 'after it')
  })
  await point('the phone has the heart and the button too', async () => {
    // A finger needs more room than a mouse, and a car still more.
    await run(`return openPlaylist('local:all')`); await ok('open-playlist', { playlist_id: 'local:all' }); await ok('play-track', { track_id: of(5) })
    const WIDE = `return document.querySelector('#stage .list-now')?.offsetWidth`; await until('the locate button', WIDE, 44)
    // A phone on its side shows little more than the head of the list. The button is there all the same, and above the player.
    for (const [w, h] of [[640, 360], [732, 412], [915, 412]]) {
      await size(w, h, true); await run(`document.getElementById('stage').scrollTop = 0`); await sleep(400); await shot('flat' + w)
      const [low, hit, covered] = await run(`const at = b => { const r = b.getBoundingClientRect(); return b.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)) }, b = document.querySelector('#stage .list-now'); return [b.getBoundingClientRect().bottom, at(b), [...document.querySelectorAll('.list-tools button, .list-tools input')].filter(x => { const r = x.getBoundingClientRect(); return r.width && r.bottom < innerHeight - 70 && !at(x) }).map(x => x.title || x.textContent || x.placeholder)]`)
      assert.ok(low <= h && hit, `${w} on its side: ` + [low, hit]); assert.deepEqual(covered, [], `${w}: nothing lies under it`)
    }
    await size(390, 800, true); await sleep(200)
    await run(`document.documentElement.classList.add('drive', 'car')`); assert.equal(await run(WIDE), 60); await run(`document.documentElement.classList.remove('drive', 'car')`)
    await run(`if (page !== 'lyrics') toggleLyricsStage()`); await until('lyrics', 'return page', 'lyrics'); await sleep(300); await shot('phone')
    await until('the button', `return !!${KEY('添加到歌单')}`); await until('the heart', `return !!(${KEY('喜欢')} || ${KEY('取消喜欢')})`)
  })
  await point('the screen stays on beside the lyrics, if that is wanted', async () => {
    await ok('open-playlist', { playlist_id: 'local:all' }); await ok('play-track', { track_id: of(3) }); await soon('it plays', s => s.playback.playing)
    // The app is told with `/api/window?do=bright-on`, a browser has a lock of its own.
    // The app is told with `/api/window?do=bright-on`, a browser has a lock of its own, which takes a while to come.
    await run(`window.testLocks = 0; Object.defineProperty(navigator, 'wakeLock', { configurable: true, value: { request: async () => { await new Promise(r => setTimeout(r, 250)); testLocks++; let on = true; return window.testLock = { release: async () => { if (on) { on = false; testLocks--; testLock.onrelease?.() } } } } } })`)
    const settled = async (what, want) => { await until(what, 'return testLocks', want); await sleep(500); assert.equal(await run('return testLocks'), want, what) }
    assert.equal((await state()).options.lyric_awake, false, 'off at first')
    await ok('options', { action: { op: 'set', settings: { lyric_awake: true } } }); await settled('on', 1)
    await ok('toggle-play'); await settled('off with the pause', 0)
    await ok('toggle-play'); await settled('on again', 1)
    // Out and in and out, faster than the lock comes: none is left behind.
    await run(`toggleLyricsStage(); toggleLyricsStage(); await new Promise(r => setTimeout(r, 60)); toggleLyricsStage(); toggleLyricsStage(); await new Promise(r => setTimeout(r, 60)); toggleLyricsStage()`); await settled('off elsewhere', 0)
    await run(`toggleLyricsStage()`); await settled('back at the lyrics', 1)
    // Somebody is busy on the page, and the music is paused with the keys of the headphones.
    await run(`const f = document.createElement('input'); f.id = 'busy'; document.getElementById('stage').append(f); f.focus()`)
    await ok('toggle-play'); await settled('off although a field is in use', 0)
    await run(`document.getElementById('busy')?.remove()`); await ok('toggle-play'); await settled('on once more', 1)
    // The browser takes it back by itself, as it does when the battery is low. The next change of the page asks again.
    await run(`testLock.release()`); await run(`phoneParts()`); await settled('on after the browser took it', 1)
  })
  await point('no errors in the page', async () => assert.equal(errors.join(' | '), ''))
  assert.deepEqual(failed, [])
  console.log('handy ok')
} finally {
  browser?.kill(); child.kill(); await sleep(400)
  await rm(root, { recursive: true, force: true, maxRetries: 5 }).catch(() => {})
}
process.exit()
