// Finding songs while one types, in the list on screen and in the one that plays, the entry for the songs of this computer,
// the album of a song, and starting songs with two clicks. LX_BROWSER names another browser, LX_SHOTS a folder for pictures.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-finding-')), music = join(root, 'music')
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins')); await mkdir(music)
/** Ten quiet seconds that say what they are. */
function wav(title, artist, album) {
  const part = (kind, data) => { const n = Buffer.alloc(4); n.writeUInt32LE(data.length); return Buffer.concat([Buffer.from(kind), n, data, Buffer.alloc(data.length & 1)]) }
  const sound = Buffer.alloc(16); sound.writeUInt16LE(1, 0); sound.writeUInt16LE(1, 2); sound.writeUInt32LE(8000, 4); sound.writeUInt32LE(16000, 8); sound.writeUInt16LE(2, 12); sound.writeUInt16LE(16, 14)
  const words = [['INAM', title], ['IART', artist], ['IPRD', album]].filter(w => w[1]).map(([k, v]) => part(k, Buffer.from(v + '\0')))
  const all = Buffer.concat([Buffer.from('WAVE'), part('fmt ', sound), part('LIST', Buffer.concat([Buffer.from('INFO'), ...words])), part('data', Buffer.alloc(160000))])
  return part('RIFF', all)
}
for (const [file, ...tags] of [['2 云层', '云层', '甲', '夜航'], ['10 降落', '降落', '甲', '夜航'], ['1 起飞', '起飞', '甲', '夜航'], ['a', 'Cloud Nine', '乙', '别的'], ['b', '白云', '乙', '别的'], ['c', '没有专辑', '丙', '']]) await writeFile(join(music, file + '.wav'), wav(...tags))

const start = async () => {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
  return [child, String((await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0]).match(/http:\/\/127\.0\.0\.1:\d+/)[0]]
}
let [child, web] = await start(), browser
try {
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const ask = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const ok = async (cmd, args) => { const r = await ask(cmd, args); assert.equal(r.ok, true, `${cmd}: ${r.error}`); return r }
  const soon = async (what, test) => { let s; for (let i = 0; i < 80; i++) { if (test(s = await state())) return s; await sleep(100) } assert.fail(`${what}: ${s.active_playlist_id} ${s.tracks.map(t => t.title)} ${s.status_message}`) }
  const titles = s => s.tracks.map(t => t.title)
  await ok('activate-plugin', { plugin_id: 'language.zh-cn' })

  // Without a page: all songs of this computer, an album in the order of its files, the list that plays.
  let s = await state()
  assert.deepEqual(s.layout.sidebar_items.map(i => i.id).slice(s.layout.sidebar_items.findIndex(i => i.id === 'library')).slice(0, 2), ['library', 'local'])
  await ok('open-playlist', { playlist_id: 'local:all' })
  s = await soon('nothing there yet', s => s.active_playlist_id === 'local:all' && !s.catalog_loading)
  assert.equal(s.tracks.length, 0)
  await ok('import-local-paths', { paths: [music] })
  await soon('the songs of the folder', s => s.tracks.length === 6)
  await ok('open-playlist', { playlist_id: 'local:all' })
  s = await soon('the songs of this computer', s => s.active_playlist_id === 'local:all' && s.tracks.length === 6)
  const of = name => s.tracks.find(t => t.title === name).id
  await ok('load-album', { track_id: of('云层') })
  const album = await soon('the album', s => s.active_playlist_title === '夜航' && s.tracks.length === 3)
  assert.deepEqual(titles(album), ['起飞', '云层', '降落'])
  await ok('open-playlist', { playlist_id: 'local:all' })
  s = await soon('back again', s => s.active_playlist_id === 'local:all' && s.tracks.length === 6)
  assert.match((await ask('load-album', { track_id: of('没有专辑') })).error, /没有写专辑/)
  await ok('play-track', { track_id: of('起飞') })
  const queue = async words => (await fetch(`${web}/api/queue?count=50&find=${encodeURIComponent(words)}`)).json()
  const whole = await (await fetch(web + '/api/queue?first=0&count=50')).json()
  const clouds = await queue('云'); assert.deepEqual(clouds.songs.map(t => t.title).sort(), ['云层', '白云'].sort())
  assert.deepEqual(clouds.places.map(p => whole.songs[p].title), clouds.songs.map(t => t.title), 'each with its place in the whole list')
  assert.deepEqual([clouds.found, clouds.total, (await queue('cloud')).found, (await queue('夜航')).found, (await queue('没有这首')).found], [2, 6, 1, 3, 0])
  const pick = clouds.places[clouds.songs.findIndex(t => t.title === '白云')]
  await ok('queue', { action: { op: 'play', place: pick, track_id: clouds.songs.find(t => t.title === '白云').id } })
  assert.equal((await state()).playback.current_track.title, '白云')
  await ok('toggle-play')

  const chrome = [process.env.LX_BROWSER, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p))
  assert.ok(chrome, 'this check needs a browser')
  browser = spawn(chrome, ['--headless', '--disable-gpu', '--no-sandbox', '--use-mock-keychain', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${join(root, 'browser')}`, '--window-size=1200,900', '--no-first-run', 'about:blank'], { windowsHide: true })
  // Old ones write their port only into this file.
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
  /** The mouse, as many times in a row as said. */
  const click = async (find, times = 1) => {
    const p = await run(`const e = ${find}; if (!e) return null; e.scrollIntoView({ block: 'nearest' }); const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]`)
    assert.ok(p, 'nothing to click: ' + find)
    await call('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p[0], y: p[1] })
    for (let n = 1; n <= times; n++) for (const type of ['mousePressed', 'mouseReleased']) await call('Input.dispatchMouseEvent', { type, x: p[0], y: p[1], button: 'left', clickCount: n })
  }
  const type = async text => { for (const c of text) { await call('Input.dispatchKeyEvent', { type: 'char', text: c }); await sleep(30) } }
  const escape = async () => { for (const type of ['keyDown', 'keyUp']) await call('Input.dispatchKeyEvent', { type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 }) }
  const $ = q => `document.querySelector(${JSON.stringify(q)})`
  const LIST = `return [...document.querySelectorAll('#stage .track-row .t-name > span:first-child')].map(e => e.textContent.trim())`
  const FIELD = '#stage [data-find=list] input', CROSS = '#stage [data-find=list] .find-x'
  await open(1200, 850)

  // The entry in the sidebar opens all of them, and is the only one marked.
  await run(`setPage('home')`)
  await click($('[data-nav=local]'))
  await until('the entry is marked', `return [...document.querySelectorAll('#customSidebarNav .active')].map(e => e.dataset.nav)`, ['local'])
  assert.equal((await until('the songs', LIST + '.length', 6)), 6)
  assert.ok(await run(`return [...document.querySelectorAll('#stage .page-h1 button')].some(b => b.textContent === '添加…')`), 'more can be added there')
  await shot('local')

  // It finds with every letter. The field stays the same one and keeps the cursor.
  assert.equal(await run(`return getComputedStyle(${$(CROSS)}).display`), 'none', 'nothing to empty yet')
  await click($(FIELD)); await run(`window.field = document.activeElement`)
  await type('云'); await until('two have it', `return ${$(FIELD)} === field && document.activeElement === field && (${LIST.slice(7)}).sort()`, ['云层', '白云'].sort())
  await type('层'); await until('one has both', LIST, ['云层'])
  assert.deepEqual(await run(`return [${$(FIELD)} === field, document.activeElement === field, field.value, field.selectionStart, getComputedStyle(${$(CROSS)}).display !== 'none']`), [true, true, '云层', 2, true])
  await shot('filter')
  await click($(CROSS)); await until('all again', LIST + '.length', 6)
  assert.deepEqual(await run(`const f = ${$(FIELD)}; return [f.value, document.activeElement === f]`), ['', true])
  await type('cloud'); await until('capitals do not matter', LIST, ['Cloud Nine'])
  await escape(); await until('Escape empties it', LIST + '.length', 6)
  // Letters on the way to a Chinese word are left alone.
  await run(`const f = ${$(FIELD)}; f.focus(); f.dispatchEvent(new CompositionEvent('compositionstart')); f.value = 'bai'; f.dispatchEvent(new InputEvent('input', { bubbles: true, isComposing: true }))`)
  await sleep(500); assert.equal(await run(LIST + '.length'), 6)
  await run(`const f = ${$(FIELD)}; f.value = '白'; f.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: '白' }))`)
  await until('the word', LIST, ['白云'])
  const PLAY = `return document.querySelectorAll('#stage .list-tools .play-all').length`
  await type('x'); await until('nothing has it', `return ${$('#stage')}.textContent.includes('没有符合筛选的歌曲')`)
  await until('nothing to play', PLAY, 0)
  // Drawn anew with nothing in it, the page gets its buttons back as soon as there are songs.
  await run(`setPage('home'); setPage('library')`); await until('still nothing', PLAY, 0)
  await click($(CROSS)); await until('all of them', LIST + '.length', 6); await until('to play again', PLAY, 2)
  assert.deepEqual(await run(`return [...document.querySelectorAll('#stage .list-tools > *')].map(e => e.className.split(' ').pop())`).then(all => all.slice(0, 3)), ['play-all', 'shuffle-all', 'find-box'])
  // What was typed for this list is not looked for in the next one.
  await click($(FIELD)); await run(`const f = ${$(FIELD)}; f.value = '云'; f.dispatchEvent(new Event('input', { bubbles: true })); await sendCmd({ cmd: 'open-playlist', playlist_id: 'native:default' })`)
  await sleep(500); assert.deepEqual([(await state()).active_playlist_id, (await state()).playlist_filter], ['native:default', ''])
  await ok('open-playlist', { playlist_id: 'local:all' }); await until('back at all', LIST + '.length', 6)

  // The album from the menu of a song.
  await run(`const row = [...document.querySelectorAll('#stage .track-row')].find(r => r.textContent.includes('降落')), r = row.getBoundingClientRect(); row.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.left + 200, clientY: r.top + 10 }))`)
  const ENTRY = `[...document.querySelectorAll('button, .menu-item, [role=menuitem]')].find(b => b.offsetWidth && b.textContent.trim() === '查看专辑')`
  const MORE = `[...document.querySelectorAll('.menu-pane button')].find(b => b.offsetWidth && b.textContent.trim().startsWith('更多'))`
  await until('the rest of the menu', `return !!${MORE}`); await click(MORE)
  await until('the entry', `return !!${ENTRY}`); await shot('menu'); await click(ENTRY)
  await until('the album', LIST, ['起飞', '云层', '降落'])
  assert.deepEqual(await run(`return [...document.querySelectorAll('#customSidebarNav .active')].map(e => e.dataset.nav)`), ['library'])

  // The list that plays.
  await run(`showQueue(true)`)
  const ROWS = `return [...document.querySelectorAll('.q-row')].map(r => r.querySelector('strong').textContent)`, QFIELD = '[data-find=queue] input'
  await until('the queue', ROWS + '.length', 6)
  await click($(QFIELD)); await run(`window.field = document.activeElement`)
  await type('云'); await until('found there', `return document.activeElement === field && ${$(QFIELD)} === field && (${ROWS.slice(7)}).sort()`, ['云层', '白云'].sort())
  await shot('queue')
  await click(`[...document.querySelectorAll('.q-row')].find(r => r.textContent.includes('云层'))`)
  await soon('it plays', s => s.playback.current_track?.title === '云层' && s.playback.playing)
  await click($('[data-find=queue] .find-x')); await until('the whole queue', ROWS + '.length', 6)
  await type('没有这首'); await until('nobody has it', `return ${$('.q-list')}.textContent.includes('播放列表里没有找到')`)
  await escape(); await until('the whole queue again', ROWS + '.length', 6)

  // Two clicks, when wanted.
  await ok('options', { action: { op: 'set', settings: { double_click: true } } })
  await until('the page knows', 'return snap.options.double_click')
  const playing = async () => (await state()).playback.current_track.title
  await click(`[...document.querySelectorAll('.q-row')].find(r => r.textContent.includes('白云'))`); await sleep(500)
  assert.equal(await playing(), '云层', 'one click in the queue does nothing')
  await sleep(300); await click(`[...document.querySelectorAll('.q-row')].find(r => r.textContent.includes('白云'))`, 2)
  await soon('two do', s => s.playback.current_track?.title === '白云')
  // One click on each of two songs is not two on one.
  const both = await run(`const [a, b] = [...document.querySelectorAll('.q-row[data-id]')].filter(r => !r.matches('.cur')).slice(0, 2).map(r => r.dataset.id); return [onlyAimed({ detail: 1 }, a), onlyAimed({ detail: 2 }, b), onlyAimed({ detail: 3 }, b), onlyAimed({ detail: 0 }, a)]`)
  assert.deepEqual(both, [true, true, false, false])
  await run('showQueue(false)')
  const ROW = `[...document.querySelectorAll('#stage .track-row')].find(r => r.textContent.includes('降落'))`
  await click(ROW); await sleep(500); assert.equal(await playing(), '白云', 'one click in a list does nothing')
  await sleep(300); await click(ROW, 2); await soon('two clicks play it', s => s.playback.current_track?.title === '降落')
  // The first page shows what was played last, for the same clicks.
  await run(`setPage('home')`)
  const TILE = `[...document.querySelectorAll('.home-part[data-part=recent] .p-tile')].find(r => r.textContent.includes('白云'))`
  await until('played last', `return !!${TILE}`)
  await click(TILE); await sleep(500); assert.equal(await playing(), '降落', 'one click on the first page does nothing')
  await sleep(300); await click(TILE, 2); await soon('two clicks there play it', s => s.playback.current_track?.title === '白云')
  await run(`setPage('library')`); await until('the list again', `return !!${ROW}`)
  await ok('options', { action: { op: 'set', settings: { double_click: false } } })
  await until('the page knows it', 'return !snap.options.double_click')
  await click(`[...document.querySelectorAll('#stage .track-row')].find(r => r.textContent.includes('起飞'))`)
  await soon('one click is enough again', s => s.playback.current_track?.title === '起飞')

  // A phone: a cross for a finger, nothing wider than the screen.
  await open(390, 800, true)
  await run(`goTo('local')`)
  await until('the page', `return !!${$(FIELD)}`); await until('the songs on a phone', LIST + '.length', 6)
  await run(`const f = ${$(FIELD)}; f.focus(); f.value = '云'; f.dispatchEvent(new Event('input', { bubbles: true }))`)
  await until('found on a phone', LIST + '.length', 2)
  const cross = await run(`const r = ${$(CROSS)}.getBoundingClientRect(); return [r.width, r.height, r.right <= innerWidth, document.documentElement.scrollWidth <= innerWidth]`)
  await shot('phone'); assert.deepEqual(cross, [40, 40, true, true], await run(`return JSON.stringify([innerWidth, document.documentElement.scrollWidth, ${$(FIELD)}.getBoundingClientRect(), ${$('.list-tools')}.getBoundingClientRect()])`))
  await run(`${$(CROSS)}.click()`); await until('all on a phone', LIST + '.length', 6)

  // Without the plugin that reads folders there is no entry for them.
  await open(1200, 850)
  await ok('toggle-plugin', { plugin_id: 'library.local-folder' })
  await until('the entry is gone', `return !document.querySelector('[data-nav=local]') && !!document.querySelector('[data-nav=library]')`)
  assert.match((await ask('open-playlist', { playlist_id: 'local:all' })).error, /已停用/)
  await ok('toggle-plugin', { plugin_id: 'library.local-folder' })
  await until('and comes back', `return !!document.querySelector('[data-nav=local]')`)

  // A list of two in which the only one that was found is taken out: the field stays, or nobody could empty it.
  await ok('open-playlist', { playlist_id: 'local:all' })
  const two = (await soon('all once more', s => s.tracks.length === 6)).tracks.slice(0, 2)
  const small = (await ok('create-playlist', { name: '两首' })).snapshot.playlists.find(l => l.name === '两首').id
  await ok('lists', { action: { op: 'add', track_ids: two.map(t => t.id), list_id: small } })
  await ok('open-playlist', { playlist_id: small }); await soon('two songs', s => s.active_playlist_id === small && s.tracks.length === 2)
  await ok('play-track', { track_id: two[0].id })
  await run('showQueue(true)'); await until('the small queue', ROWS + '.length', 2)
  await click($(QFIELD)); await type(two[1].title); await until('the one', ROWS, [two[1].title])
  await run(`${$('.q-row .icon-mini')}.click()`); await until('it is gone, the field is not', `return ${$('.q-list')}.textContent.includes('播放列表里没有找到') && !!${$(QFIELD)}`)
  await click($('[data-find=queue] .find-x')); await until('what is left', ROWS + '.length', 1)
  await run('showQueue(false)')

  // Two albums with the same title by different people in different folders.
  await mkdir(join(root, 'other')); await writeFile(join(root, 'other', '1.wav'), wav('同名', '丁', '夜航'))
  await ok('import-local-paths', { paths: [join(root, 'other')] })
  await ok('open-playlist', { playlist_id: 'local:all' })
  s = await soon('seven songs', s => s.active_playlist_id === 'local:all' && s.tracks.length === 7)
  await ok('load-album', { track_id: s.tracks.find(t => t.title === '同名').id })
  assert.deepEqual(titles(await soon('its own album', s => s.active_playlist_title === '夜航')), ['同名'])
  await ok('open-playlist', { playlist_id: 'local:all' }); s = await soon('seven again', s => s.active_playlist_id === 'local:all' && s.tracks.length === 7)
  await ok('load-album', { track_id: s.tracks.find(t => t.title === '云层').id })
  assert.deepEqual(titles(await soon('the other one', s => s.active_playlist_title === '夜航')), ['起飞', '云层', '降落'])

  // What was chosen is there after a restart.
  await ok('options', { action: { op: 'set', settings: { double_click: true, tray_always: true } } })
  await ok('desktop-lyric', { action: { op: 'set', settings: { pause_hide: true } } })
  assert.deepEqual(errors, [])
  // Looks are written down once nobody turns anything any more.
  await sleep(2500)
  child.kill(); await once(child, 'exit'); [child, web] = await start()
  s = await state()
  assert.deepEqual([s.options.double_click, s.options.tray_always, s.desktop_lyric.pause_hide], [true, true, true])
  console.log('finding ok')
} finally {
  browser?.kill(); child.kill(); await sleep(400)
  await rm(root, { recursive: true, force: true, maxRetries: 5 }).catch(() => {})
}
process.exit()
