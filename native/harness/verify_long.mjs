// Long lists in a real browser: only the rows that are seen are drawn, they are the right ones wherever the page is
// scrolled to, nothing is drawn again while nothing happens, and a source and a list are taken from chosen files.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const chrome = [process.env.LX_BROWSER, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p))
if (!chrome) { console.log('no Chrome here: skipped'); process.exit(0) }
const root = await mkdtemp(join(tmpdir(), 'lx-long-')), exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins'))
const MANY = 1247
const song = i => ({ id: 'wy_' + i, name: 'S' + i, singer: '歌手', source: 'wy', interval: '04:12', meta: { songId: String(i), albumName: '专辑', picUrl: '', qualitys: [], _qualitys: {} } })
await writeFile(join(root, 'many.json'), JSON.stringify({ type: 'playListPart_v2', data: { name: '很多', list: Array.from({ length: MANY }, (_, i) => song(i)) } }))
await writeFile(join(root, 'source.js'), `/**\n * @name 测试音源\n * @version 1\n */\nlx.send(lx.EVENT_NAMES.inited, { sources: { wy: { type: 'music', actions: ['musicUrl'], qualitys: ['128k'] } } })\n`)

const app = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
let browser
try {
  const web = (await once(app.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0].toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  browser = spawn(chrome, ['--headless=new', '--use-mock-keychain', '--disable-gpu', '--no-sandbox', '--mute-audio', '--remote-debugging-port=0', '--user-data-dir=' + join(root, 'chrome'), '--no-first-run', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'], windowsHide: true })
  const port = await new Promise((done, no) => { let all = ''; browser.stderr.on('data', d => { const m = (all += d).match(/ws:\/\/127\.0\.0\.1:(\d+)/); if (m) done(m[1]) }); setTimeout(() => no(Error('the browser did not start')), 15000).unref() })
  const ws = new WebSocket((await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(t => t.type === 'page').webSocketDebuggerUrl); await once(ws, 'open')
  let n = 0; const wait = new Map(), wrong = []
  ws.onmessage = e => { const m = JSON.parse(e.data); wait.get(m.id)?.(m); if (m.method === 'Runtime.exceptionThrown') wrong.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text) }
  const send = (method, params = {}) => new Promise(done => { wait.set(++n, m => done(m.result ?? m)); ws.send(JSON.stringify({ id: n, method, params })) })
  const js = async code => { const r = await send('Runtime.evaluate', { expression: `(async () => { ${code} })()`, awaitPromise: true, returnByValue: true }); assert.ok(!r.exceptionDetails, JSON.stringify(r.exceptionDetails)); return r.result.value }
  const until = async (what, code) => { for (let i = 0; i < 100; i++) { if (await js(`return !!(${code})`).catch(() => false)) return; await sleep(100) } assert.fail(what) }
  await send('Runtime.enable'); await send('Page.enable'); await send('DOM.enable')
  await send('Page.setInterceptFileChooserDialog', { enabled: true })

  await send('Emulation.setDeviceMetricsOverride', { width: 1024, height: 600, deviceScaleFactor: 1, mobile: false })
  await send('Page.navigate', { url: web }); await until('the page opens', 'typeof snap !== "undefined" && snap')

  // ---- Files chosen by the user ----
  const choose = async (button, file) => {
    const asked = new Promise((done, no) => { const old = ws.onmessage; ws.onmessage = e => { old(e); const m = JSON.parse(e.data); if (m.method === 'Page.fileChooserOpened') { ws.onmessage = old; done(m.params.backendNodeId) } }; setTimeout(() => no(Error('no file was asked for')), 8000).unref() })
    await send('Runtime.evaluate', { expression: button, userGesture: true })
    await send('DOM.setFileInputFiles', { backendNodeId: await asked, files: [join(root, file)] })
  }
  await js(`setPage('sources')`)
  await choose(`[...document.querySelectorAll('#stage button')].find(b => b.textContent.trim() === '从文件导入').click()`, 'source.js')
  await until('the source is there', `document.getElementById('stage').textContent.includes('测试音源')`)
  await choose('loadList()', 'many.json')
  await until('the list is there', `snap.playlists.some(l => l.name === '很多' && l.count === ${MANY})`)

  // ---- Another width: the bar fits itself, no observer complains, and the page knows its height ----
  await js(`window.told = []; addEventListener('error', e => told.push(e.message))`)
  for (const width of [1440, 1080, 800, 1280, 960, 1024]) {
    await send('Emulation.setDeviceMetricsOverride', { width, height: 780, deviceScaleFactor: 1, mobile: false }); await sleep(250)
    const [known, high, over] = await js(`const b = document.querySelector('.topbar'); return [parseInt(document.documentElement.style.getPropertyValue('--bar-h')), Math.ceil(b.getBoundingClientRect().height), b.scrollWidth - b.clientWidth]`)
    assert.equal(known, high, `the bar at ${width}`); assert.ok(over <= 0, `the bar is ${over} too wide at ${width}`)
  }
  assert.deepEqual(await js('return told'), [])

  // ---- The rows ----
  const see = () => js(`const st = document.getElementById('stage'), r = st.getBoundingClientRect(), rows = [...document.querySelectorAll('.track-row')]
    const seen = rows.filter(e => { const q = e.getBoundingClientRect(); return q.bottom > r.top + 1 && q.top < r.bottom - 1 }).map(e => +e.querySelector('.t-name span').textContent.slice(1))
    return { drawn: rows.length, seen, top: st.scrollTop, high: st.scrollHeight, left: st.scrollHeight - st.clientHeight - st.scrollTop }`)
  for (const [width, height] of [[1024, 600], [390, 800], [1700, 1000]]) {
    const what = `${width}x${height}`
    await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false })
    await js(`await openPlaylist(snap.playlists.find(l => l.name === '很多').id)`); await until('the list opens', `snap.tracks.length === ${MANY} && page === 'library'`); await sleep(200)
    await js(`document.getElementById('stage').scrollTop = 0`); await sleep(150)
    let v = await see(); const high = v.high
    assert.equal(v.seen[0], 0, what)
    for (const part of [.5, .13, .87, 1, 0]) {
      await js(`const s = document.getElementById('stage'); s.scrollTop = (s.scrollHeight - s.clientHeight) * ${part}`); await sleep(150); v = await see()
      assert.ok(v.drawn < 120, `${what}: ${v.drawn} rows are drawn`)
      assert.ok(v.seen.length > 3 && v.seen.every((x, i) => !i || x === v.seen[i - 1] + 1), `${what} at ${part}: ${v.seen}`)
      assert.ok(Math.abs(v.high - high) < 40, `${what}: the page grew from ${high} to ${v.high}`)
      if (part === 1) assert.equal(v.seen.at(-1), MANY - 1, what)
      if (part === 0) assert.equal(v.seen[0], 0, what)
      if (part === .5) assert.ok(Math.abs(v.seen[0] / MANY - .5) < .05, `${what}: ${v.seen[0]} is not the middle`)
    }
    // The place is kept: over a second of rest, and over another page.
    await js(`document.getElementById('stage').scrollTop = 20000`); await sleep(1400); v = await see(); assert.equal(v.top, 20000, what)
    await js(`setPage('home')`); await sleep(200); await js(`setPage('library')`); await sleep(200); assert.deepEqual((await see()).seen, v.seen, what)
  }
  await send('Emulation.setDeviceMetricsOverride', { width: 1024, height: 600, deviceScaleFactor: 1, mobile: false }); await sleep(300)

  // ---- What is chosen counts although it is not drawn ----
  await js(`picked = { list: snap.active_playlist_id, ids: new Set(snap.tracks.map(t => t.id)), anchor: '', on: true }; render()`)
  assert.equal(await js(`return document.querySelector('.pick-bar span').textContent`), `已选 ${MANY} 首`)
  assert.equal(await js(`return document.querySelectorAll('.track-row').length === document.querySelectorAll('.track-row.on').length`), true)
  await js('unpick()')

  // ---- Songs are put elsewhere: with the mouse anywhere on a row, with a finger at the grip ----
  const all = () => js(`return (await (await fetch('/api/snapshot')).json()).tracks.map(t => +t.id.replace('id:wy_', ''))`)
  const spot = (n, part = '') => js(`const row = [...document.querySelectorAll('.track-row')].find(r => r.dataset.id === 'id:wy_${n}'), r = (${JSON.stringify(part)} ? row.querySelector(${JSON.stringify(part)}) : row).getBoundingClientRect(); return [r.x + Math.min(r.width / 2, 300), r.y + r.height / 2, r.height]`)
  const gripOf = async n => { const [, y, high] = await spot(n), x = await js(`const r = document.querySelector('.t-grips').getBoundingClientRect(); return r.x + r.width / 2`); return [x, y, high] }
  const mouse = (type, [x, y], more = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, ...more })
  const finger = (type, p) => send('Input.dispatchTouchEvent', { type, touchPoints: p ? [{ x: p[0], y: p[1] }] : [] })
  const drag = async (from, to, how = mouse, end = true) => {
    const [down, move, up] = how === mouse ? ['mousePressed', 'mouseMoved', 'mouseReleased'] : ['touchStart', 'touchMove', 'touchEnd']
    await how(down, from); for (const part of [.2, .6, 1]) { await how(move, [to[0], from[1] + (to[1] - from[1]) * part]); await sleep(30) }
    await sleep(60); if (end) { await how(up, how === mouse ? to : undefined); await sleep(250) }
  }
  const top = async () => { await js(`document.getElementById('stage').scrollTop = 0`); await sleep(200) }
  const nothingLeft = async () => assert.deepEqual(await js(`return [!!sorting, document.querySelectorAll('.sort-held, .sort-line').length, document.documentElement.classList.contains('sorting')]`), [false, 0, false])
  const size = async height => { await send('Emulation.setDeviceMetricsOverride', { width: 1024, height, deviceScaleFactor: 1, mobile: false }); await sleep(300) }
  await size(1000); await top()
  await js(`window.sent = []; const was = sendCmd; sendCmd = p => { sent.push(p.cmd + (p.action?.op ? ' ' + p.action.op : '')); return was(p) }`)
  const sentNow = async () => { const v = await js('return sent.splice(0)'); return v }
  // The first below the fourth.
  let a = await spot(0), b = await spot(3)
  await drag(a, [b[0], b[1] + b[2] * .3]); assert.deepEqual((await all()).slice(0, 5), [1, 2, 3, 0, 4]); assert.deepEqual(await sentNow(), ['lists place'], 'no song starts'); await nothingLeft()
  assert.deepEqual((await see()).seen.slice(0, 5), [1, 2, 3, 0, 4], 'the page shows it')
  // Back where it was, by Esc, and without moving: nothing is sent, a plain click still plays.
  a = await spot(2); await drag(a, [a[0], a[1] + a[2] * .4]); assert.deepEqual(await sentNow(), [])
  await drag(a, [a[0], a[1] + a[2] * 2.2], mouse, false); assert.equal(await js(`return document.querySelectorAll('.sort-held').length`), 1)
  for (const type of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 })
  await mouse('mouseReleased', a); await sleep(200); assert.deepEqual(await sentNow(), []); await nothingLeft(); assert.deepEqual((await all()).slice(0, 5), [1, 2, 3, 0, 4])
  // Three that do not lie together, taken at one of them.
  await js(`pickSongs(['id:wy_1', 'id:wy_3', 'id:wy_4'])`); await sleep(150); a = await spot(3); b = await spot(6)
  await drag(a, [b[0], b[1] + b[2] * .3]); assert.deepEqual((await all()).slice(0, 7), [2, 0, 5, 6, 1, 3, 4]); assert.equal(await js('return chosen().length'), 3); await js('unpick()'); await sentNow()
  // Held at the lower edge the page goes on, to songs that were not there before.
  await size(600); a = await spot(2); const stage = await js(`const r = document.getElementById('stage').getBoundingClientRect(); return [r.top, r.bottom]`)
  await drag(a, [a[0], stage[1] - 12], mouse, false); await until('the page goes on', `document.getElementById('stage').scrollTop > 4000`)
  await mouse('mouseMoved', [a[0], (stage[0] + stage[1]) / 2]); await sleep(150); const around = await js(`const l = parseFloat(document.querySelector('.sort-line').style.transform.split(',')[1]), rows = [...document.querySelectorAll('.track-row')].map(r => [+r.dataset.id.slice(6), r.getBoundingClientRect()]); return [rows.filter(r => r[1].bottom < l + 8).pop()[0], rows.find(r => r[1].top > l - 8)[0]]`)
  assert.ok(around[0] > 40, 'far down: ' + around); await mouse('mouseReleased', [a[0], (stage[0] + stage[1]) / 2]); await sleep(300)
  let order = await all(); const at = order.indexOf(2); assert.deepEqual([order[at - 1], order[at + 1]], around); assert.deepEqual([order.length, new Set(order).size], [MANY, MANY], 'no song is lost'); await sentNow()
  // A filter hides songs: they stay behind the one before them.
  await js(`await sendCmd({ cmd: 'filter-current-playlist', keyword: 'S12' })`); await sleep(200); await top(); await sentNow()
  let shown = await js(`return snap.tracks.map(t => +t.id.slice(6))`); a = await spot(shown[3]); b = await spot(shown[0])
  await drag(a, [b[0], b[1] + b[2] * .3]); shown.splice(1, 0, ...shown.splice(3, 1)); assert.deepEqual((await all()).slice(0, 6), shown.slice(0, 6))
  await js(`await sendCmd({ cmd: 'filter-current-playlist', keyword: '' })`); order = await all(); assert.equal(order.indexOf(shown[1]), order.indexOf(shown[0]) + 1); assert.equal(order.length, MANY); await sentNow()
  // A finger: the grip takes the song, anywhere else the page slides.
  for (const [width, height] of [[390, 800], [1024, 600]]) {
    await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: true }); await send('Emulation.setTouchEmulationEnabled', { enabled: true }); await sleep(400); await top(); await sentNow()
    order = await all(); a = await gripOf(order[0]); b = await gripOf(order[2]); assert.ok(a[2] >= 40 && a[0] < width && await js(`return document.querySelector('.t-grips').offsetWidth >= 44 && !document.querySelector('.t-grip')`), `${width}: a grip for a finger`)
    // Held for long it must not mark text: an iPhone then opens its menu for copying.
    assert.equal(await js(`return getComputedStyle(document.querySelector('.t-grips')).userSelect`), 'none')
    await drag([a[0] - 0, a[1]], [a[0], b[1] + b[2] * .3], finger); assert.deepEqual((await all()).slice(0, 4), [order[1], order[2], order[0], order[3]], width + ' by the grip'); assert.deepEqual(await sentNow(), ['lists place']); await nothingLeft()
    // The large cover above the songs leaves room for fewer of them on a low screen.
    a = await spot(order[5]); if (a[1] > height - 40) a = await spot(order[2]); assert.ok(a[1] < height - 20, width + ': a song on the screen'); await drag(a, [a[0], a[1] - 150], finger); await sleep(300); assert.ok((await see()).top > 60, width + ': the page slides'); assert.deepEqual(await sentNow(), []); await nothingLeft()
    // Interrupted, as by a call.
    await top(); a = await gripOf(order[1]); await drag(a, [a[0], a[1] + 130], finger, false); await finger('touchCancel'); await sleep(200); assert.deepEqual(await sentNow(), []); await nothingLeft()
    // A touch that moves nothing is one of the song below.
    await js(`window.clicked = []; window.wasClick = trackClick; trackClick = (e, id) => clicked.push(id)`); await finger('touchStart', a); await finger('touchEnd'); await sleep(400); assert.deepEqual(await js(`trackClick = wasClick; return clicked`), ['id:wy_' + order[1]], width + ': a touch at the grip'); await nothingLeft()
  }
  await send('Emulation.setTouchEmulationEnabled', { enabled: false }); await send('Emulation.setDeviceMetricsOverride', { width: 1024, height: 600, deviceScaleFactor: 1, mobile: false }); await sleep(1500)
  // The mouse rests in a corner: what it lies on looks different.
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 })
  // The grip takes no room of its own: rows are as high as those of a list that has none, and all of a row is on one line.
  for (const [width, height, mobile] of [[1440, 900, false], [900, 700, false], [1024, 600, true], [1280, 800, true], [390, 800, true]]) {
    await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile }); await send('Emulation.setTouchEmulationEnabled', { enabled: mobile }); await sleep(1300)
    const [own, other, out] = await js(`const box = document.querySelector('.sortable'), row = box.querySelector('.track-row'), r = row.getBoundingClientRect(), high = row.offsetHeight
      const out = [...row.children].filter(e => { const q = e.getBoundingClientRect(); return q.width && (q.top < r.top - 1 || q.bottom > r.bottom + 1 || q.right > (box.querySelector('.t-grips')?.getBoundingClientRect().x + 14 || r.right + 1) || Math.abs(q.top + q.bottom - r.top - r.bottom) > 6) }).map(e => e.className)
      box.classList.remove('sortable'); const plain = row.cloneNode(true); plain.querySelector('.t-grip')?.remove(); row.before(plain); const was = plain.offsetHeight; plain.remove(); box.classList.add('sortable'); return [high, was, out]`)
    assert.deepEqual([own, out], [other, []], `${width}${mobile ? ' touch' : ''}: a row with a grip`)
  }
  await send('Emulation.setTouchEmulationEnabled', { enabled: false }); await send('Emulation.setDeviceMetricsOverride', { width: 1024, height: 600, deviceScaleFactor: 1, mobile: false }); await sleep(1500)
  // Those played last go by time, charts and searches by others.
  assert.deepEqual(await js(`const was = [snap.active_playlist_id, page], out = []; for (const [id, p] of [['native:history', 'library'], ['doubles:favorites', 'library'], ['chart:kg:1', 'library'], [was[0], 'search'], [was[0], 'home'], [was[0], 'library']]) { snap.active_playlist_id = id; page = p; out.push(sortable()) } [snap.active_playlist_id, page] = was; return out`), [false, false, false, false, false, true])

  // ---- At rest nothing is touched ----
  const quiet = await js(`const all = []; const o = new MutationObserver(l => l.forEach(m => all.push((m.target.id || m.target.className || m.target.nodeName) + ' ' + (m.attributeName || m.type))))
    o.observe(document.documentElement, { childList: true, subtree: true, attributes: true, characterData: true }); await new Promise(r => setTimeout(r, 3200)); o.disconnect(); return all`)
  assert.deepEqual(quiet, [], 'the page is changed again and again')

  // ---- Sliding is cheap: rows that stay are not made anew, and nothing that slides is blurred ----
  const kept = await js(`const st = document.getElementById('stage'), box = document.querySelector('.rows-long'); st.scrollTop = 9000; await new Promise(r => setTimeout(r, 300))
    const was = [...box.children], high = was[0].offsetHeight; st.scrollTop += high * 5; await new Promise(r => setTimeout(r, 300)); const now = [...box.children]
    return { was: was.length, same: now.filter(e => was.includes(e)).length, moved: now[0] !== was[0] }`)
  assert.ok(kept.moved && kept.same >= kept.was - 8, 'only some rows are exchanged: ' + JSON.stringify(kept))
  assert.deepEqual(await js(`setPage('charts'); await new Promise(r => setTimeout(r, 300)); const all = [...document.querySelectorAll('.chart-grid, .chart-grid *')]
    return { cards: document.querySelectorAll('.chart-card').length > 20, blurred: all.filter(e => ['', '::before', '::after'].some(p => { const c = getComputedStyle(e, p || null); return c.filter !== 'none' || c.backdropFilter !== 'none' })).length, group: getComputedStyle(all[0]).zIndex }`), { cards: true, blurred: 0, group: '0' })
  assert.deepEqual(await js(`return ['https://p1.music.126.net/a.jpg', 'https://y.gtimg.cn/music/photo_new/T002R500x500M000x.jpg', 'https://img1.kuwo.cn/star/albumcover/500/a.jpg', 'https://imge.kugou.com/stdmusic/480/2023/a.jpg', 'https://example.com/500/a.jpg'].map(u => sized(u, true))`),
    ['https://p1.music.126.net/a.jpg?param=240y240', 'https://y.gtimg.cn/music/photo_new/T002R150x150M000x.jpg', 'https://img1.kuwo.cn/star/albumcover/150/a.jpg', 'https://imge.kugou.com/stdmusic/240/2023/a.jpg', 'https://example.com/500/a.jpg'])

  // ---- Below the pitch of a song: what is said there changes, and the row stays as high as it was ----
  const rows = await js(`const box = Object.assign(document.createElement('div'), { className: 'lyr-play lyr-sing' }), out = []; box.style.cssText = 'position:fixed;left:0;top:0;height:auto'; document.body.append(box)
    const say = sing => { box.innerHTML = singKeys({ ...snap, sing: { ...snap.sing, error: '', busy: false, heard: false, lines: [{}], ...sing } }); return box.querySelector('.sing-keys').offsetHeight }
    for (let w = 770; w <= 1500; w += 10) { box.style.width = w + 'px'; const all = [say({ busy: true }), say({ heard: true }), say({}), say({ lines: [] })]; if (new Set(all).size > 1) out.push([w, ...all]) }
    box.remove(); return out`)
  assert.deepEqual(rows, [], 'the row changes its height')
  assert.deepEqual(wrong, [])
  console.log('long lists ok, songs can be dragged')
} finally {
  browser?.kill(); app.kill(); await sleep(400)
  await rm(root, { recursive: true, force: true, maxRetries: 10 }).catch(() => {})
}
