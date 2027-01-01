// The way back through lists, the button that finds the song that plays, the sidebar that folds away, and the parts of the
// player side by side in it. LX_BROWSER names another browser, LX_SHOTS a folder for pictures.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-back-')), music = join(root, 'music')
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins')); await mkdir(music)
/** Ten quiet seconds that say what they are. */
function wav(title, artist, album) {
  const part = (kind, data) => { const n = Buffer.alloc(4); n.writeUInt32LE(data.length); return Buffer.concat([Buffer.from(kind), n, data, Buffer.alloc(data.length & 1)]) }
  const sound = Buffer.alloc(16); sound.writeUInt16LE(1, 0); sound.writeUInt16LE(1, 2); sound.writeUInt32LE(8000, 4); sound.writeUInt32LE(16000, 8); sound.writeUInt16LE(2, 12); sound.writeUInt16LE(16, 14)
  const words = [['INAM', title], ['IART', artist], ['IPRD', album]].map(([k, v]) => part(k, Buffer.from(v + '\0')))
  return part('RIFF', Buffer.concat([Buffer.from('WAVE'), part('fmt ', sound), part('LIST', Buffer.concat([Buffer.from('INFO'), ...words])), part('data', Buffer.alloc(160000))]))
}
const COUNT = 120, name = n => '第' + String(n).padStart(3, '0') + '首'
for (let n = 1; n <= COUNT; n++) await writeFile(join(music, String(n).padStart(3, '0') + '.wav'), wav(name(n), '甲', n % 2 ? '单数' : '双数'))

const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
const web = String((await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0]).match(/http:\/\/127\.0\.0\.1:\d+/)[0]
let browser
try {
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const ask = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const ok = async (cmd, args) => { const r = await ask(cmd, args); assert.equal(r.ok, true, `${cmd}: ${r.error}`); return r }
  const soon = async (what, test) => { let s; for (let i = 0; i < 80; i++) { if (test(s = await state())) return s; await sleep(100) } assert.fail(`${what}: ${s.active_playlist_id} ${s.tracks.length} ${s.status_message}`) }
  await ok('activate-plugin', { plugin_id: 'language.zh-cn' })
  await ok('import-local-paths', { paths: [music] }); await soon('the folder', s => s.tracks.length === COUNT)
  await ok('open-playlist', { playlist_id: 'local:all' })
  let s = await soon('all songs', s => s.active_playlist_id === 'local:all' && s.tracks.length === COUNT)
  const of = n => s.tracks.find(t => t.title === name(n)).id
  await ok('toggle-like', { track_id: of(1) }); await ok('toggle-like', { track_id: of(2) })

  // Without a page: a list that only was on screen is opened again by its id, with its songs.
  await ok('load-album', { track_id: of(1) })
  const odd = await soon('the album', s => s.active_playlist_title === '单数')
  await ok('load-album', { track_id: odd.tracks[0].id }); await soon('again', s => s.active_playlist_title === '单数')
  await ok('open-playlist', { playlist_id: 'native:favorites' }); await soon('favourites', s => s.active_playlist_id === 'native:favorites')
  await ok('open-playlist', { playlist_id: odd.active_playlist_id })
  s = await state()
  assert.deepEqual([s.active_playlist_id, s.active_playlist_title, s.tracks.length], [odd.active_playlist_id, '单数', COUNT / 2])
  assert.match((await ask('open-playlist', { playlist_id: 'chart:nobody' })).error, /歌单不存在/)
  assert.equal((await state()).active_playlist_id, odd.active_playlist_id, 'what is on screen stays')

  // What was found can still be continued after the songs of one of its artists were looked up, which is a search as well.
  await ok('create-user-plugin', { group_id: 'integration', slug: 'mine', name: '我的平台' })
  await ok('save-user-plugin', { relative_path: 'scripts/mine.js', content: `lx.platform({ id: 'mine', name: '我的平台', async search({ text, page }) {
    return { songs: Array.from({ length: 30 }, (_, i) => ({ id: text + page + '-' + i, name: text + ' ' + page + '-' + i, singer: '乙', duration: 200 })), total: 90 } } })` })
  await soon('the platform', s => s.platforms.some(p => p.id === 'mine'))
  await ok('search-online', { query: '歌', source: 'mine', search_lists: false })
  s = await soon('the songs', s => s.active_playlist_id === 'search:mine:歌' && s.tracks.length === 30 && s.search.more)
  await ok('load-related', { track_id: s.tracks[0].id, artist_only: true }); await soon('those of the artist', s => s.active_playlist_id === 'search:mine:乙' && s.tracks.length)
  await ok('open-playlist', { playlist_id: 'search:mine:歌' })
  assert.deepEqual(await state().then(s => [s.tracks.length, s.search.more]), [30, true], 'there is more of the first search')
  await ok('search', { action: { op: 'more' } }); s = await soon('the next page', s => s.tracks.length === 60)
  assert.equal(s.tracks[59].title, '歌 2-29'); assert.equal(new Set(s.tracks.map(t => t.id)).size, 60)
  // The other way round too, each from the page it had come to.
  await ok('open-playlist', { playlist_id: 'search:mine:乙' }); await ok('search', { action: { op: 'more' } })
  s = await soon('its next page', s => s.tracks.length === 60); assert.equal(s.tracks[59].title, '乙 2-29')
  await ok('open-playlist', { playlist_id: 'search:mine:歌' }); await ok('search', { action: { op: 'more' } })
  s = await soon('the last page', s => s.tracks.length === 90); assert.equal(s.search.more, false)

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
  const until = async (what, code, want) => { let got; for (let i = 0; i < 60; i++) { got = await run(code); if (want === undefined ? got : JSON.stringify(got) === JSON.stringify(want)) return got; await sleep(100) } assert.fail(`${what}: ${JSON.stringify(got)}`) }
  const shot = async name => { if (process.env.LX_SHOTS) { await mkdir(process.env.LX_SHOTS, { recursive: true }); await writeFile(join(process.env.LX_SHOTS, name + '.png'), Buffer.from((await call('Page.captureScreenshot', { format: 'png' })).result.data, 'base64')) } }
  await call('Page.enable'); await call('Runtime.enable'); await call('Emulation.setFocusEmulationEnabled', { enabled: true })
  const open = async (width, height, mobile = false) => {
    await call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile })
    await run('window.before = true'); await call('Page.navigate', { url: web })
    await until('the page', 'return !window.before && typeof snap !== "undefined" && !!snap')
  }
  const click = async find => {
    // A menu grows while it opens: wait until the thing stays where it is.
    const where = () => run(`const e = ${find}; if (!e) return null; const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]`)
    let p = await where()
    for (let i = 0, last; i < 40 && p && String(p) !== String(last); i++) { await sleep(60); [last, p] = [p, await where()] }
    assert.ok(p, 'nothing to click: ' + find)
    await call('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p[0], y: p[1] })
    for (const type of ['mousePressed', 'mouseReleased']) await call('Input.dispatchMouseEvent', { type, x: p[0], y: p[1], button: 'left', clickCount: 1 })
  }
  /** The button at the side of a mouse. Old browsers cannot be told to press it. */
  const side = async () => {
    for (const [type, name] of [['mousePressed', 'mousedown'], ['mouseReleased', 'mouseup']]) {
      const done = await call('Input.dispatchMouseEvent', { type, x: 600, y: 500, button: 'back', clickCount: 1 })
      if (done.error) await run(`document.getElementById('stage').dispatchEvent(new MouseEvent('${name}', { bubbles: true, cancelable: true, button: 3 }))`)
    }
  }
  const $ = q => `document.querySelector(${JSON.stringify(q)})`
  const PLACE = `return [page, page === 'library' ? snap.active_playlist_title : '']`
  const BACK = `const b = ${$('#stage .back-btn')}; return b && b.textContent.replace('‹', '').trim()`
  const album = async n => { await run(`return sendCmd({ cmd: 'load-album', track_id: snap.tracks.find(t => t.title === '${name(n)}').id }).then(() => setPage('library'))`); await until('the album', PLACE, ['library', n % 2 ? '单数' : '双数']) }

  // From the favourites to an album and another one, and back the same way.
  await open(1200, 850)
  await run(`setPage('home')`)
  await run(`return openPlaylist('native:favorites')`); await until('the favourites', PLACE, ['library', '我喜欢'])
  await until('back to the first page', BACK, '主页')
  await album(1); await until('back to the favourites', BACK, '我喜欢'); await shot('album')
  await run(`return openPlaylist('local:all')`); await until('all', PLACE, ['library', (await run('return snap.active_playlist_title'))])
  await until('back to the album', BACK, '单数')
  await album(2)
  await click($('#stage .back-btn')); await until('all songs again', `return [page, snap.active_playlist_id]`, ['library', 'local:all'])
  await click($('#stage .back-btn')); await until('the album again', PLACE, ['library', '单数'])
  assert.equal(await run(`return snap.tracks.length`), COUNT / 2)
  // The button at the side of a mouse, the keys of a browser, and the lyrics, which are no place of their own.
  await run(`toggleLyricsStage()`); await until('lyrics', 'return page', 'lyrics')
  await side(); await until('out of the lyrics', PLACE, ['library', '单数'])
  await side(); await until('the favourites again', PLACE, ['library', '我喜欢'])
  for (const type of ['rawKeyDown', 'keyUp']) await call('Input.dispatchKeyEvent', { type, key: 'ArrowLeft', code: 'ArrowLeft', windowsVirtualKeyCode: 37, modifiers: 1 })
  await until('the beginning', 'return page', 'home')
  assert.equal(await run(`return typeof snap`), 'object', 'the page itself was not left')
  // A list that was deleted meanwhile is passed over.
  const gone = (await ok('create-playlist', { name: '不久' })).snapshot.playlists.find(l => l.name === '不久').id
  await until('the new list', `return snap.playlists.some(l => l.id === ${JSON.stringify(gone)})`)
  await run(`return openPlaylist(${JSON.stringify(gone)})`); await until('the new list', PLACE, ['library', '不久'])
  await run(`return openPlaylist('local:all')`); await until('back to it', BACK, '不久')
  await ok('delete-playlist', { playlist_id: gone }); await until('back to the one before', BACK, '主页')

  // Whoever goes elsewhere while a list is on its way stays there.
  await run(`setPage('home'); return openPlaylist('native:favorites')`); await until('the favourites', PLACE, ['library', '我喜欢']); await album(1)
  await run(`window.quick = fetch; window.fetch = async (url, o) => { if (String(o && o.body).includes('open-playlist')) await new Promise(r => setTimeout(r, 400)); return quick(url, o) }`)
  await run(`goBack(); setPage('shelf')`); await sleep(900)
  assert.equal(await run('return page'), 'shelf', 'the answer comes too late')
  // Twice in a row leads two places back.
  await run(`visited.length = 0; setPage('home'); return openPlaylist('native:favorites')`); await album(1)
  await run(`goBack(); goBack()`); await sleep(1200); assert.equal(await run('return page'), 'home')
  await run('window.fetch = quick')

  // To the song that plays: in this list, below a filter that hides it, and from another list.
  await ok('open-playlist', { playlist_id: 'local:all' })
  s = await soon('all songs', s => s.active_playlist_id === 'local:all' && s.tracks.length === COUNT)
  await ok('play-track', { track_id: of(90) }); await ok('toggle-play'); await soon('it plays', s => s.playback.current_track?.title === name(90))
  await until('the page knows', `return (snap.playback.current_track || {}).title`, name(90))
  await run(`setPage('library'); document.getElementById('stage').scrollTop = 0`)
  const SEEN = `const row = [...document.querySelectorAll('#stage .track-row')].find(r => r.textContent.includes('${name(90)}')); if (!row) return false; const r = row.getBoundingClientRect(), v = document.getElementById('stage').getBoundingClientRect(); return r.top >= v.top && r.bottom <= v.bottom`
  await sleep(300); assert.equal(await run(SEEN), false, 'far below')
  await click($('#stage .list-now')); await until('in view', SEEN, true); await shot('found')
  await run(`return sendCmd({ cmd: 'filter-current-playlist', keyword: '${name(3)}' })`); await until('hidden', 'return snap.tracks.length', 1)
  await click($('#stage .list-now')); await until('in view again', SEEN, true); assert.equal((await state()).playlist_filter, '')
  await run(`return openPlaylist('native:favorites')`); await until('the favourites', PLACE, ['library', '我喜欢'])
  assert.equal(await run(`return !!${$('#stage .list-now')}`), false, 'not in this one')
  await run('libraryMenu()'); const ENTRY = `[...document.querySelectorAll('button, [role=menuitem]')].find(b => b.offsetWidth && b.textContent.trim() === '定位到正在播放的歌曲')`
  await until('the entry', `return !!${ENTRY}`); await click(ENTRY)
  await until('the list that plays', `return snap.active_playlist_id`, 'local:all'); await until('and its song', SEEN, true)
  await until('the favourites are behind', BACK, '我喜欢')
  // A list that only was on screen plays on, and is found too.
  await album(1); await ok('play-track', { track_id: of(99) }); await ok('toggle-play'); await until('the page knows', `return (snap.playback.current_track || {}).title`, name(99))
  await run(`setPage('home'); return locate()`); await until('the album', PLACE, ['library', '单数'])
  await until('its song', SEEN.replaceAll(name(90), name(99)), true)

  // The sidebar folds away and leaves its room to the page, also beside the lyrics, and comes back.
  const WIDE = `return Math.round(document.getElementById('stage').getBoundingClientRect().width)`, before = await run(WIDE)
  assert.ok(before < 1100); await shot('side'); await click($('#sideFold'))
  await until('the whole width', WIDE, 1200); assert.equal(await run(`return ${$('.sidebar')}.offsetWidth`), 0)
  assert.equal((await state()).layout.sidebar_hidden, true); await shot('folded')
  assert.deepEqual(await run(`const r = ${$('#sideFold')}.getBoundingClientRect(); return [r.left, ${$('#sideFold')}.title]`), [0, '展开侧边栏'])
  await run(`toggleLyricsStage()`); await until('the lyrics have it all', WIDE, 1200); await shot('folded-lyrics'); await run(`toggleLyricsStage()`)
  await run(`HERE['focus-search']()`); await until('searching brings it back', WIDE, before)
  assert.equal(await run('return document.activeElement.id'), 'globalSearch')
  await ok('layout', { action: { op: 'set', layout: { sidebar_hidden: true, sidebar_position: 'right' } } }); await until('folded at the right', WIDE, 1200)
  assert.equal(await run(`return ${$('#sideFold')}.getBoundingClientRect().right`), 1200)
  await run('arrange(true)'); await until('there while parts are moved', `return ${$('.sidebar')}.offsetWidth > 100`); await run('arrange(false)')
  await until('folded again', WIDE, 1200); await click($('#sideFold')); await until('at the right', `return Math.round(${$('.sidebar')}.getBoundingClientRect().right)`, 1200); await shot('right')
  await ok('layout', { action: { op: 'set', layout: { sidebar_position: 'left' } } })

  // Small parts at the bottom of the sidebar lie side by side, those that need the room below each other.
  for (const [place, part] of ['mode', 'quality', 'queue', 'speed', 'now'].entries()) await ok('layout', { action: { op: 'move', part, zone: 'side', place } })
  const BOXES = `return [...document.querySelectorAll('.side-zone .part')].map(p => { const r = p.getBoundingClientRect(); return [p.dataset.part, Math.round(r.top + r.height / 2), Math.round(r.left), Math.round(r.right)] })`
  await until('five of them', BOXES + '.length', 5); await sleep(300)
  const boxes = await run(BOXES); await shot('side-parts')
  assert.deepEqual(boxes.map(b => b[0]), ['mode', 'quality', 'queue', 'speed', 'now'])
  assert.ok(Math.abs(boxes[0][1] - boxes[1][1]) < 3 && boxes[0][3] <= boxes[1][2], 'side by side: ' + JSON.stringify(boxes))
  assert.ok(boxes[4][1] > boxes[0][1] + 15 && boxes[4][3] - boxes[4][2] > 150, 'the song has a row of its own: ' + JSON.stringify(boxes))
  const bar = await run(`const r = ${$('.sidebar')}.getBoundingClientRect(); return [r.left, r.right]`)
  assert.ok(boxes.every(b => b[2] >= bar[0] && b[3] <= bar[1]), 'none sticks out: ' + JSON.stringify(boxes))

  // On a phone the sidebar slides in as ever, whatever is set, and back is the same way.
  await ok('layout', { action: { op: 'set', layout: { sidebar_hidden: true } } })
  await open(390, 800, true)
  await until('no small arrow', `return ${$('#sideFold')}.offsetWidth`, 0)
  await run(`openNav(true)`); await until('the sidebar', `return ${$('.sidebar')}.getBoundingClientRect().right > 150`); await run(`openNav(false)`)
  await run(`setPage('shelf'); return openPlaylist('native:favorites')`); await until('the favourites', PLACE, ['library', '我喜欢'])
  await album(1); await until('the way back', BACK, '我喜欢'); await shot('phone')
  assert.ok(await run('return document.documentElement.scrollWidth <= innerWidth'))
  assert.equal(await run('return phoneBack()'), true); await until('back', PLACE, ['library', '我喜欢'])
  assert.equal(await run('return phoneBack()'), true); await until('the library', 'return page', 'shelf')
  // Songs that were there twice and are not any more: no list to go back to, so it is passed over.
  const twice = join(root, 'twice'); await mkdir(twice)
  for (const n of ['a', 'b']) await writeFile(join(twice, n + '.wav'), wav('两次', '丙', '重复'))
  await ok('import-local-paths', { paths: [twice] }); await ok('open-playlist', { playlist_id: 'local:all' })
  s = await soon('two more', s => s.tracks.length === COUNT + 2)
  const same = s.tracks.filter(t => t.title === '两次').map(t => t.id); for (const id of same) await ok('toggle-like', { track_id: id })
  await run(`setPage('home'); return openPlaylist('native:favorites')`); await until('the favourites', PLACE, ['library', '我喜欢'])
  await run(`return sendCmd({ cmd: 'lists', action: { op: 'doubles', list_id: 'native:favorites' } })`); await until('the doubles', `return snap.active_playlist_id`, 'doubles:favorites')
  await run(`return openPlaylist('local:all')`); await ok('toggle-like', { track_id: same[1] })
  const none = await ask('open-playlist', { playlist_id: 'doubles:favorites' })
  assert.equal(none.ok, false, 'nothing was opened'); assert.match(none.error, /没有重复的歌曲/); assert.equal((await state()).active_playlist_id, 'local:all')
  await run('goBack()'); await until('past the doubles', PLACE, ['library', '我喜欢'])
  assert.deepEqual(errors, [])
  console.log('back ok')
} finally {
  browser?.kill(); child.kill(); await sleep(400)
  await rm(root, { recursive: true, force: true, maxRetries: 5 }).catch(() => {})
}
process.exit()
