// Exercise the actual web page commands without a browser or a running player.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createContext, runInContext } from 'node:vm'

const read = name => readFileSync(new URL('../crates/lx-shell-web/src/' + name, import.meta.url), 'utf8').replaceAll('\r\n', '\n')
const ui = read('ui.html')
const list = read('lib.rs').match(/const PAGES: &str = concat!\((.*)\);/)[1]
const pages = [...list.matchAll(/include_str!\("([^"]+)"\)|"((?:[^"\\]|\\.)*)"/g)].map(([, path, str]) => path ? read(path) : JSON.parse('"' + str + '"')).join('')
const script = ui.slice(ui.indexOf('<script>') + 8, ui.lastIndexOf('</script>')).replace('/*PAGES*/\nload();', () => pages)
const noop = () => {}
const events = {}
const mock = { classList: { toggle: noop, contains: () => false, remove: noop }, style: { setProperty: noop }, addEventListener: noop, removeAttribute: noop, contains: () => false }
const document = {
  head: { append: noop }, documentElement: mock, body: mock, getElementById: () => mock,
  querySelectorAll: () => [], querySelector: () => null, createElement: () => mock,
  addEventListener(kind, fn, opts) { (events[kind] ||= []).push({ fn, capture: opts === true || !!opts?.capture }) },
}
const context = createContext({
  ResizeObserver: class { observe() {} }, MutationObserver: class { observe() {} },
  fetch: () => new Promise(noop), document, navigator: { userAgent: 'Desktop' }, location: new URL('http://localhost/'), URL, URLSearchParams,
  localStorage: { getItem: noop }, sessionStorage: { getItem: noop }, matchMedia: () => ({ matches: false, addEventListener: noop }),
  addEventListener: noop, setInterval: noop, setTimeout, clearTimeout, innerWidth: 1200, innerHeight: 800, performance, console, TextEncoder, TextDecoder,
})
context.window = context
const run = text => runInContext(text, context)
run(script)
const state = {
  active_playlist_id: 'local:all', home: { list_id: 'native:home' }, playback: { current_track: { id: 'A' }, lyric_offset_ms: 250, playing: false },
  options: { car: 'off', lyric_view: 'scroll', lyric_align: 'center', lyric_size: 100 }, plugins: [{ manifest: { id: 'integration.car' }, enabled: true }],
  accounts: { accounts: [] }, lyrics_lines: [{ time_ms: 100 }, { time_ms: 10000 }], audio_devices: ['default', 'speakers'],
}
const commands = [], questions = [], warnings = []
const impact = '歌单' + Array.from({ length: 10 }, (_, i) => '「歌单' + i + '」').join('') + '里有这些歌，也会一起移除。设备里的文件会保留。'
let response, confirm, removal = { ok: true }
context.state = state
context.toast = text => warnings.push(text)
const idleFetch = context.fetch
context.fetch = async (url, options) => {
  if (!url.startsWith('/api/command?')) return idleFetch(url, options)
  const cmd = JSON.parse(options.body)
  commands.push(cmd)
  const reply = cmd.action?.op === 'ask-remove' ? response : cmd.action?.op === 'remove' ? removal : { ok: true }
  return { text: async () => JSON.stringify(reply) || '', status: reply ? 200 : 502 }
}
document.body.append = noop
document.createElement = () => ({
  addEventListener: noop, remove: noop, querySelector: () => null,
  showModal() { questions.push(this.innerHTML); this.returnValue = confirm() ? 'go' : ''; this.onclose() },
})
run("snap = state; page = 'library'; desk.drag = true") // Skip unrelated page painting in render().
const capture = async (type, props = {}) => {
  const e = { type, target: {}, preventDefault() { this.prevented = true }, stopPropagation: noop, stopImmediatePropagation() { this.stopped = true }, ...props }
  for (const h of events[type].filter(h => h.capture)) { await h.fn(e); if (e.stopped) break }
  return e
}

// A removal is tied to its source, even if the user navigates while the preflight or dialog is pending.
const remove = () => { commands.length = questions.length = warnings.length = 0; return run("removeTracks(['a','b'])") }
const local = { list_id: 'local:all', track_ids: ['a', 'b'] }
const preflight = { op: 'ask-remove', ...local }
const actionsSent = () => commands.map(c => c.action)
document.querySelector = () => ({ dataset: { listPage: 'library', songList: 'native:previous' } })
await remove()
assert.equal(commands.length, 0)
assert.match(warnings[0], /歌单已变化/)
document.querySelector = () => null
for (response of [{ ok: false, message: 'ok', confirmation: 'ignored' }, { ok: true, message: '', confirmation: 'ignored' }, undefined]) {
  await remove()
  assert.deepEqual(actionsSent(), [preflight])
  assert.equal(questions.length, 0)
}
for (const message of ['ok', impact]) for (const confirmation of [undefined, null, '', '  ', 1, {}]) {
  response = { ok: true, message, confirmation }
  await remove()
  assert.deepEqual(actionsSent(), [preflight])
  assert.equal(questions.length, 0)
  assert.match(warnings[0], /未移除歌曲/)
}
response = { ok: true, message: impact, confirmation: 'original' }
confirm = () => false
await remove()
assert.deepEqual(actionsSent(), [preflight])
assert.ok(questions[0].includes(impact))
assert.ok(!questions[0].includes(response.confirmation))
confirm = () => { state.active_playlist_id = 'native:other'; return true }
await remove()
assert.deepEqual(actionsSent(), [preflight])
assert.match(warnings[0], /歌单已变化/)
state.active_playlist_id = 'local:all'
confirm = () => { run("page = 'settings'"); return true }
await remove()
assert.deepEqual(actionsSent(), [preflight])
assert.match(warnings[0], /歌单已变化/)
run("page = 'library'")
const pending = remove()
run("page = 'home'")
await pending
assert.deepEqual(actionsSent(), [preflight])
assert.equal(questions.length, 0)
assert.match(warnings[0], /歌单已变化/)

// A home list and a duplicates view remove from just their source list, without a local confirmation.
await remove()
assert.equal(questions.length, 0)
assert.deepEqual(actionsSent(), [{ op: 'remove', list_id: 'native:home', track_ids: ['a', 'b'] }])
run("page = 'library'")
for (state.active_playlist_id of ['native:other', 'doubles:other']) {
  await remove()
  assert.deepEqual(actionsSent(), [{ op: 'remove', list_id: 'native:other', track_ids: ['a', 'b'] }])
}
state.active_playlist_id = 'account:test:other'
state.accounts.accounts = [{ id: 'test', playlists: [{ id: 'other', editable: true }] }]
confirm = () => false
await remove()
assert.match(questions[0], /平台歌单/)
assert.deepEqual(actionsSent(), [])
confirm = () => true
await remove()
assert.deepEqual(actionsSent(), [{ op: 'remove', track_ids: ['a', 'b'] }])
state.accounts.accounts = []
state.active_playlist_id = 'local:all'
response = { ok: true, message: 'ok', confirmation: 'no-other-list' }
await remove()
assert.equal(questions.length, 0)
assert.deepEqual(actionsSent(), [preflight, { op: 'remove', ...local, confirmation: 'no-other-list' }])

// Only the write can detect an intervening change. Never replace the reply that the user approved.
run("pickSongs(['a','b'])")
response = { ok: true, message: impact, confirmation: 'original' }
confirm = () => { response = { ok: true, message: impact, confirmation: 'different' }; return true }
removal = { ok: false, error: '歌单已变化，未移除歌曲。请重新选择。' }
await remove()
assert.deepEqual(actionsSent(), [preflight, { op: 'remove', ...local, confirmation: 'original' }])
assert.match(warnings[0], /歌单已变化/)
assert.equal(run('picked.ids.size'), 2)
removal = { ok: true }
confirm = () => true
await remove()
assert.deepEqual(actionsSent(), [preflight, { op: 'remove', ...local, confirmation: 'different' }])
assert.equal(questions.length, 1)
assert.equal(run('picking()'), false)

// The close button and both kinds of queue row must be present in the real panel markup.
const queue = { contains: () => false, querySelector: key => key === '.q-list' ? {} : null }
document.getElementById = id => id === 'queuePanel' ? queue : mock
const commandsFetch = context.fetch
const song = { id: 'a', title: 'Song', artist: 'Artist', duration_sec: 10 }
state.playback_modes = []
context.fetch = async () => ({ json: async () => ({ total: 1, first: 0, now: 0, songs: [song], later: [{ ...song, id: 'b' }] }) })
await run('queueBox.open = true; drawQueue()')
assert.match(queue.innerHTML, /aria-label="关闭" onclick="showQueue\(false\)"/)
assert.deepEqual([...queue.innerHTML.matchAll(/aria-label="从播放列表移除" data-cmd="([^"]+)"/g)].map(m => JSON.parse(m[1].replaceAll('&quot;', '"'))), [
  { cmd: 'queue', action: { op: 'remove-later', track_id: 'b' } },
  { cmd: 'queue', action: { op: 'remove', track_id: 'a', place: 0 } },
])
run('showQueue(false)')
context.fetch = commandsFetch

const detail = { dataset: {} }
const card = { querySelector: key => key === 'span' ? detail : null }
const jobs = { dataset: {}, children: [card, card] }
document.getElementById = id => id === 'jobs' ? jobs : mock
run("drawJobs(['undo-4', 'undo-5'].map(id => ({ id, state: 'undo', title: 'Song', detail: '音乐文件会保留。' })))")
assert.equal(detail.innerHTML, '音乐文件会保留。')
const actions = [...jobs.innerHTML.matchAll(/data-cmd="([^"]+)"/g)].map(m => JSON.parse(m[1].replaceAll('&quot;', '"')).action)
assert.deepEqual(actions, ['undo-4', 'undo-5'].map(operation_id => ({ op: 'undo', operation_id })))

// Capture must run before handlers on rows, playlists, plugin cards and lyrics.
await capture('pointerdown', { pointerType: 'touch' })
await capture('contextmenu')
assert.equal(run('pressed.touch'), true)
await capture('pointerdown', { pointerType: 'mouse' })
assert.equal(run('pressed.touch'), false)
state.options.car = 'on'
const menu = await capture('contextmenu', { pointerType: 'mouse' })
assert.ok(menu.prevented && menu.stopped)
state.options.car = 'off'

// A paused line and the aim button share the exact seek, offset, and resume path.
const target = { closest: () => target }
target.parentElement = { children: [{}, target] }
commands.length = 0
await capture('click', { target })
assert.deepEqual(commands, [{ cmd: 'seek-ms', position_ms: 9750 }, { cmd: 'toggle-play' }])
commands.length = 0
await run('playLine(0)')
assert.deepEqual(commands, [{ cmd: 'seek-ms', position_ms: 0 }, { cmd: 'toggle-play' }])
await capture('pointerdown', { pointerType: 'touch' })
commands.length = 0
await capture('click', { target })
assert.deepEqual(commands, [{ cmd: 'seek-ms', position_ms: 9750 }, { cmd: 'toggle-play' }])
await capture('pointerdown', { pointerType: 'mouse' })
state.playback.playing = true
commands.length = 0
await capture('click', { target })
assert.deepEqual(commands, [{ cmd: 'seek-ms', position_ms: 9750 }])
assert.equal(run('lineCenter({ clientHeight: 1200, offsetTop: 20 }, { offsetTop: 620, offsetHeight: 56 })'), 28)

// Cancel the old search on leaving settings, also when returning before the 160 ms expires.
context.field = { isConnected: true, closest: () => ({ dataset: { find: 'settings' }, classList: mock.classList }), value: 'stale' }
let timer
context.setTimeout = fn => { timer = fn; return 1 }
context.clearTimeout = id => { if (id === 1) timer = null }
run("page = 'settings'; finding(field, 160); setPage('home'); setPage('settings')")
assert.equal(timer, null)
assert.equal(run('settingsFind'), '')
run("finding(field, 160); page = 'library'")
timer()
assert.equal(run('settingsFind'), '')
Object.assign(context, { setTimeout, clearTimeout })

// A phone preview does not modify the persistent cover/words choice.
context.innerWidth = 375
context.drawPage = noop
Object.assign(state, { comments: {}, song_key: {}, lyric_finder: { enabled: true }, sing: {}, video: {}, tracks: [], playback_modes: [] })
state.playback.kept_in = []
state.playback.current_track = null
document.fullscreenEnabled = true
run("page = 'lyrics'; narrow.matches = true; desk.drag = null; POPS.looks = () => ''")
for (const showing of [true, false]) {
  run(`phoneWords = ${showing}; showPop('looks')`)
  assert.match(run('PAGES.lyrics(snap)'), /class="lyr words preview/)
  run('phoneBack()')
  assert.equal(run('pop.preview'), false)
  assert.equal(run('phoneWords'), showing)
  assert.equal(run('PAGES.lyrics(snap)').includes('class="lyr words'), showing)
}

state.plaza = { sources: [{ id: 'a', name: 'A' }, { id: 'b', name: 'B' }], source: 'a', sorts: [{ id: 'hot', name: 'Hot' }, { id: 'new', name: 'New' }], sort: 'hot', orders: [{ id: '', name: 'Default' }], order: '', tag: {}, lists: [], hot: [] }
const plaza = run('PAGES.songlist(snap)')
assert.deepEqual([...plaza.matchAll(/data-path="action\.(\w+)"/g)].map(m => m[1]), ['source', 'sort', 'order'])
assert.ok(plaza.includes('openListLink()') && !plaza.includes('plaza-bar'))

state.lyrics_lines = []
const top = () => run('PAGES.lyrics(snap)').split('class="lyr-top"')[1].split('</div>')[0]
assert.ok(top().includes('>时间</button>') && !top().includes('全屏'))
assert.ok(run('POPS.time(snap)').includes('播放歌曲后在这里显示歌词'))
run('narrow.matches = false')
assert.ok(top().includes('全屏'))
state.system = 'android'
assert.ok(!top().includes('全屏'))
state.playback.current_track = { id: 'B' }
assert.match(run('POPS.time(snap)'), /这首歌暂时没有歌词.*搜索歌词/)
commands.length = 0
await run("pop.name = 'time'; openFinder()")
assert.deepEqual(commands, [{ cmd: 'lyric-finder', action: { op: 'open' } }])
assert.equal(run('pop.name'), '')
assert.equal(run("partFits('output')"), false)
state.playback.browser = {}
assert.equal(run("partFits('output')"), true)
state.playback.browser = null
state.audio_devices.push('headphones')
assert.equal(run("partFits('output')"), true)

// This is a build-time guard. Do not run the packer or write its output in this test.
const make = read('../old/make.mjs')
const checkInline = run(make.slice(make.indexOf('function checkInline('), make.indexOf('const filled =')) + '\ncheckInline')
checkInline(ui, 'chrome58')
assert.throws(() => checkInline('<select onchange="this.value=snap?.playback">', 'chrome58'), /inline onchange/)
assert.throws(() => checkInline('<script>const a = `<button onclick="x ?? 0">`</script>', 'chrome58'), /inline onclick/)
assert.throws(() => checkInline('<button onclick="bad(">', 'safari15'), /inline onclick/)
commands.length = 0
await run("chooseQuality({value:'flac'})")
assert.deepEqual(commands, [{ cmd: 'set-preferred-quality', quality: 'flac' }])
state.playback.preferred_quality = 'hires'
run("desk.drag = true; const qualityField = { value: '_settings' }; chooseQuality(qualityField)")
assert.equal(run('qualityField.value'), 'hires')
assert.equal(run('page'), 'settings')
// A failed HTMLMediaElement cannot seek again without reloading. A paused
// seek waits for explicit play, while a healthy seek keeps the current stream.
let reloads = 0
Object.defineProperty(mock, 'src', { set(value) { assert.equal(value, '/api/audio?sound=91'); reloads++; mock.error = null } })
Object.assign(mock, { paused: true, play: async () => {}, pause: noop, currentTime: 0 })
Object.assign(state.playback, { browser: { sound: 91, intent: 1, jump: 0 }, playing: true, position_ms: 5000, speed_percent: 100, volume: 0 })
run('playHere()')
assert.equal(reloads, 1)
state.playback.browser.jump++
state.playback.position_ms = 2000
run('playHere()')
assert.deepEqual([reloads, mock.currentTime], [1, 2])
mock.error = { code: 3 }
state.playback.browser.jump++
state.playback.position_ms = 4000
state.playback.playing = false
run('playHere()')
assert.equal(reloads, 1)
state.playback.playing = true
run('playHere(); playHere()')
assert.deepEqual([reloads, mock.currentTime, run('here.jump')], [2, 4, 2])
mock.error = { code: 3 }
state.playback.browser.jump++
state.playback.position_ms = 1000
run('playHere(); playHere()')
assert.deepEqual([reloads, mock.currentTime, run('here.jump')], [3, 1, 3])
// A delayed blur from the previous visit can race the next keystroke.
document.activeElement = mock
run("tipText='next'; closeBlurredTips()")
assert.equal(run('tipText'), 'next')
document.activeElement = null
run('closeBlurredTips()')
assert.equal(run('tipText'), '')

// Editing a keyboard suggestion invalidates the pick synchronously. The
// outstanding debounce must not choose the previous word on Enter.
const submitWord = context.triggerOnlineSearch, entered = []
context.triggerOnlineSearch = word => entered.push(word)
mock.value = '7120'
mock.hidden = false
state.search = { tips: ['5220-suggest'], tips_for: '5220' }
run("snap=state; tipText='5220'; tipPick=0; searchTyped()")
assert.equal(run('tipPick'), -1)
assert.equal(mock.hidden, true)
run("searchKey({key:'Enter',isComposing:true}); searchKey({key:'Enter',keyCode:229}); searchKey({key:'Enter'}); closeTips()")
assert.deepEqual(entered, ['7120'])
context.triggerOnlineSearch = submitWord

// An empty search page and a submitted search must not resume the old shelf.
// Redraw while two submissions are outstanding, including the same keyword.
const sendReal = context.sendCmd
const notices = [], requests = []
context.fetch = async url => {
  notices.push(new URL(url, 'http://localhost').searchParams.get('page'))
  return { ok: true }
}
context.sendCmd = cmd => new Promise(resolve => requests.push({ cmd, resolve }))
context.render = () => run('reportCatalogView()')
Object.assign(state, { last_search_query: 'old', last_search_source: 'mg', search_lists_mode: true })
run("snap=state; searchSrc='mg'; searchLists=true; lastQuery='old'; page='home'; catalogReported='other'; catalogSending=false")
const applying = run("triggerOnlineSearch('new')")
const latest = run("triggerOnlineSearch('old')")
assert.deepEqual(requests.map(r => r.cmd.query), ['new', 'old'])
run('render()')
assert.equal(run('catalogPage()'), 'other')
requests[0].resolve({ ok: true })
await applying
run('render()')
assert.deepEqual(notices, [])
requests[1].resolve({ ok: true })
await latest
assert.deepEqual(notices, ['search'])
run("page='home'; render()")
await new Promise(resolve => setImmediate(resolve))
await run("triggerOnlineSearch('')")
assert.deepEqual(notices, ['search', 'other'])
assert.equal(run('catalogPage()'), 'other')
run("page='home'; lastQuery='old'; setPage('search')")
assert.deepEqual(notices, ['search', 'other', 'search'])
assert.equal(run("searchLists=false; catalogPage()"), 'other')
assert.equal(run("searchLists=true; searchSrc='kw'; catalogPage()"), 'other')
// Simulate a poll and a delayed view receipt crossing a second search.
await new Promise(resolve => setImmediate(resolve))
context.sendCmd = sendReal
const wire = []
let leave, acceptSearch
context.fetch = (url, opts) => {
  if (url.startsWith('/api/snapshot')) return idleFetch(url, opts)
  const q = new URL(url, 'http://localhost').searchParams, op = q.get('page') || JSON.parse(opts.body).cmd
  assert.equal(q.get('view_run'), '17')
  wire.push([op, q.get('view_epoch'), q.get('view_seq')])
  if (op === 'other') return new Promise(done => { leave = done })
  if (op === 'search-online') return new Promise(done => { acceptSearch = done })
  return Promise.resolve({ok:true})
}
run("searchSrc='mg'; catalogReported='search'; viewRun=17; viewEpoch=42; viewSeq=0; page='home'; render()")
const redo = run("triggerOnlineSearch('old')")
run('render()')
assert.deepEqual(wire, [['other','42','1'],['search-online','42','2']])
acceptSearch({text: async () => '{"ok":true}'})
await redo
leave({ok:true})
await new Promise(resolve => setImmediate(resolve))
assert.deepEqual(wire.map(row => row[0]), ['other','search-online','search'])
assert.equal(run('catalogReported'), 'search')
const direct = run("triggerOnlineSearch('old')")
run('render()')
acceptSearch({text: async () => '{"ok":true}'})
await direct
assert.deepEqual(wire.slice(3), [['search-online','42','4'],['search','42','5']])
// A cloned tab can report a history navigation. The live owner's mark wins.
const realPerformance = context.performance, realStorage = context.localStorage
const marks = new Map(), origin = 'saved42'
context.localStorage = { getItem: key => marks.get(key), setItem: (key, value) => marks.set(key, value), removeItem: key => marks.delete(key) }
const openScreen = (type, name) => {
  context.performance = typeof type === 'number' ? { navigation: { type } } : { getEntriesByType: () => [{ type }] }
  context.sessionStorage.lxScreen = origin
  context.name = name
  return run('screenId=undefined; whose(); screenId')
}
assert.equal(openScreen('reload', ''), origin)
assert.notEqual(openScreen('back_forward', 'lx:' + origin), origin)
assert.notEqual(openScreen('navigate', ''), origin)
run('markScreen(false)')
assert.ok(marks.has('lx:live:' + origin))
for (const type of ['navigate', 'back_forward', 'reload', 1, 2]) {
  marks.clear()
  assert.equal(openScreen(type, 'lx:' + origin), origin)
  run('markScreen(false)')
  assert.equal(marks.size, 0)
}
context.localStorage = { getItem() { throw Error('disabled') } }
assert.notEqual(openScreen('navigate', ''), origin)
assert.equal(openScreen(1, 'lx:' + origin), origin)
context.localStorage = realStorage
context.performance = realPerformance

// Coalesce overlapping first loads. Polls cannot create a new document.
let deliver
const arrivals = []
context.fetch = url => {
  arrivals.push(new URL(url, 'http://localhost').searchParams.get('init'))
  return new Promise(resolve => { deliver = resolve })
}
const apply = context.take
context.take = value => run('viewEpoch=' + value.web_seq + '; false')
const initial = run('viewEpoch=0; snap={web_run:17}; load()')
const also = run('load(true)')
assert.deepEqual(arrivals, ['1'])
deliver({ok:true,json:async()=>({web_seq:58})})
await Promise.all([initial,also])
const poll = run('load(true)')
assert.deepEqual(arrivals, ['1', null])
deliver({ok:true,json:async()=>({web_seq:59})})
await poll
context.take = apply

// A rejected command must not leave the title of a query never accepted.
const actualLoad = context.load
context.load = async () => {}
context.sendCmd = async () => ({ok:false, superseded:true})
context.fetch = idleFetch
run("snap=state; lastQuery='old'; searchSrc='mg'; searchLists=true")
await run("triggerOnlineSearch('rejected')")
assert.equal(run('lastQuery'), 'old')
assert.equal(run('pendingSearch'), null)
assert.equal(run('take({web_run:16,web_seq:1000}, false, 16)'), false)
context.load = actualLoad
context.sendCmd = sendReal
console.log('Web repair command and markup checks passed')
