// Standalone host/iframe checks. "node tests/inline-video.mjs --sample" prints the QuickJS smoke-test plugin.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
import { webcrypto } from 'node:crypto'
import { MessageChannel } from 'node:worker_threads'
import { gunzipSync } from 'node:zlib'

const sample = `if (lx.nativeVideo) lx.nativeVideo(async (ref, onCancel) => ({ url: 'REPLACE_WITH_AUTHORIZED_VIDEO_URL' }))
lx.page({ id: 'inline', name: '内嵌视频测试', at: '侧栏', show: () => ({
  height: 300, html: \`
  <style>
    #screen { width:100%; height:100vh; display:flex; flex-wrap:wrap; align-content:flex-end; align-items:center }
    button,output { box-sizing:border-box; min-height:44px; background:#111c; color:white; border:0; padding:10px }
    output { width:100% }
  </style>
  <div data-lx-native-video id="screen">
    <output id="status">检查播放能力…</output>
    <button id="open">播放</button><button id="pause">暂停</button><button id="resume">继续</button>
    <button id="seek">到第 5 秒</button><button id="change">换源</button><button id="full">全屏</button><button id="stop">停止</button>
  </div>
  <script>
    const v = lx.nativeVideo, by = id => document.getElementById(id)
    const say = text => { by('status').textContent = text }
    if (v) v.capabilities().then(c => {
      if (!c.available) return say('当前设备没有内嵌视频能力')
      say('可以播放')
      v.onState(s => say([s.state, s.position, s.duration, s.error].join(' ')))
      v.onFullscreen(on => { by('full').textContent = on ? '退出全屏' : '全屏' })
      by('open').onclick = () => v.open('demo-1', { protected: false }).then(ok => { if (!ok) say('播放器未受理') })
      by('resume').onclick = () => v.play()
      by('pause').onclick = () => v.pause()
      by('seek').onclick = () => v.seek(5)
      by('change').onclick = () => v.switch('demo-2', { protected: false })
      by('full').onclick = () => v.fullscreen(!v.isFullscreen)
      by('stop').onclick = () => v.stop().then(ok => { if (ok) say('已停止') })
    })
    else say('当前客户端没有内嵌视频接口')
  </script>\`
}) })`
if (process.argv.includes('--sample')) {
  process.stdout.write(sample + '\n')
  process.exit(0)
}

const read = name => readFileSync(new URL('../crates/lx-shell-web/src/' + name, import.meta.url), 'utf8')
function packed(target) {
  assert.ok(['mid', 'old'].includes(target))
  const page = gunzipSync(readFileSync(new URL('../crates/lx-shell-web/src/' + target + '.html.gz', import.meta.url))).toString()
  const start = page.indexOf('function lxInlineSource(')
  const end = page.indexOf('const onPhone=', start)
  // Keep esbuild's object-rest helpers in the page context, separate from the iframe.
  const app = page.lastIndexOf('const GRADS=', start)
  const prelude = page.lastIndexOf('<script>', app) + '<script>'.length
  assert.ok(prelude >= 8 && app >= prelude && start > app && end > start)
  return page.slice(prelude, app) + page.slice(start, end)
}
const p = process.argv.indexOf('--packed')
// Exercise playHere and its actual network error handler. A delayed error from
// paused music must never resume the element or skip to the following song.
{
  const text = p < 0 ? read('pages.js') : gunzipSync(readFileSync(new URL('../crates/lx-shell-web/src/' + process.argv[p + 1] + '.html.gz', import.meta.url))).toString()
  const start = text.search(/const here\s*=\s*\{\s*on:/)
  const end = text.indexOf('function onLockScreen(', start)
  assert.ok(start > 0 && end > start)
  const events = {}, playback = { playing: true, browser: { sound: 7, jump: 1 }, position_ms: 3000, speed_percent: 100, volume: 40 }
  let plays = 0, failures = 0, finished = 0, toggles = 0
  const speaker = {
    paused: true, currentTime: 0, duration: 90, readyState: 3,
    getAttribute(name) { return this[name] },
    removeAttribute(name) { delete this[name] },
    addEventListener(name, fn) { events[name] = fn },
    pause() { this.paused = true },
    play() { plays++; this.paused = false; return Promise.resolve() },
    load() { this.error = null },
  }
  const scope = {
    snap: { playback }, webOut: false, localStorage: { getItem() { return null } },
    sendCmd() { toggles++ }, load: async () => {}, webkit: { messageHandlers: { lxInlineVideo: {} } },
    document: { getElementById() { return speaker }, addEventListener() {} },
    onLockScreen() {}, addEventListener() {}, performance, fetch(_, options) {
      if (JSON.parse(options.body).failed) failures++
      if (JSON.parse(options.body).ended) finished++
      return Promise.resolve()
    },
  }
  const app = text.lastIndexOf('const GRADS=', start)
  const helpers = app < 0 ? '' : text.slice(text.lastIndexOf('<script>', app) + '<script>'.length, app)
  scope.window = scope
  const bridge = p < 0 ? read('inline-video.js') : packed(process.argv[p + 1])
  const renderAudio = runInNewContext((p < 0 ? helpers : '') + bridge.slice(0, bridge.indexOf('function lxInlineHost(')) + '\n' +
    text.slice(start, end) + '\nlxInlineSession = "current"; playHere', scope)
  renderAudio()
  assert.equal(scope.lxInlineAudio.prepare('old'), null)
  assert.equal(scope.lxInlineAudio.prepare('current', 'a'), true)
  scope.lxInlineAudio.settled('a', true)
  // A pause, network failure and rerender can all beat the paused snapshot.
  speaker.pause()
  assert.equal(scope.lxInlineAudio.quiet(), false)
  events.pause()
  for (const code of [2, 4]) {
    speaker.error = { code }
    await events.error()
    renderAudio()
  }
  speaker.ended = true
  await events.ended()
  assert.deepEqual([plays, failures, finished, toggles, speaker.paused], [1, 0, 0, 0, true])
  speaker.ended = false
  playback.playing = false
  renderAudio()
  assert.equal(scope.lxInlineAudio.quiet(), true)
  speaker.ended = true
  await events.ended()
  assert.equal(finished, 0)
  speaker.ended = false
  for (const code of [2, 4]) {
    speaker.error = { code }
    await events.error()
    renderAudio()
    assert.deepEqual([plays, failures, speaker.paused], [1, 0, true])
  }
  playback.playing = true
  playback.position_ms = 7000
  renderAudio()
  assert.deepEqual([plays, failures, speaker.currentTime], [2, 0, 7])
  // A cancelled handoff must not hold the music past a fresh player snapshot.
  scope.lxInlineAudio.prepare('current', 'b')
  scope.lxInlineAudio.settled('b', false)
  speaker.pause()
  renderAudio()
  assert.equal(plays, 2)
  scope.snap.playback = { ...playback }
  renderAudio()
  assert.equal(plays, 3)

  // Run the page's actual response handlers with controlled network ordering.
  // A volume response can arrive after a pause. Conversely, the pause
  // snapshot can be entirely superseded by a user's immediate resume.
  const page = p < 0 ? read('ui.html') : text
  const section = (begin, until) => {
    const from = page.indexOf(begin), to = page.indexOf(until, from)
    assert.ok(from > 0 && to > from)
    return page.slice(from, to)
  }
  const handlers = [
    'let revision=0, pageId, owed=false',
    section('async function load(', p < 0 ? 'const at =' : 'const at='),
    section('function take(', 'function nameTab('),
    section('async function sendCmd(', p < 0 ? 'const systemDark =' : 'const systemDark='),
  ].join('\n')
  const pending = []
  const state = (intent, playing) => ({ playback: { ...playback, playing, browser: { ...playback.browser, intent } } })
  const shell = {
    ...scope, snap: state(100, true), onPhone: () => false, have: () => '', nameTab() {},
    Own: { checkInline() {} }, speak() {}, applyTheme() {}, render() {}, setTimeout() {},
    fetch(url) {
      if (url === '/api/heard') return Promise.resolve()
      return new Promise(resolve => pending.push(snap => resolve({
        ok: true, json: async () => snap, text: async () => JSON.stringify({ok: true, snapshot: snap}),
      })))
    },
  }
  shell.window = shell
  const boot = bridge.slice(0, bridge.indexOf('function lxInlineHost('))
  const live = runInNewContext(boot + '\n' + text.slice(start, end) + '\n' + handlers +
    '\nlxInlineSession="session"; playHere(); ({sendCmd, load, audio:window.lxInlineAudio})', shell)
  const volume = live.sendCmd({ cmd: 'set-volume', volume: 55 })
  const oldResponse = pending.shift()
  live.audio.prepare('session', 1)
  live.audio.settled(1, true)
  const wasPlaying = plays
  pending.shift()(state(101, false))
  await new Promise(resolve => setImmediate(resolve))
  assert.ok(speaker.paused)
  oldResponse(state(100, true))
  await volume
  assert.equal(plays, wasPlaying)
  assert.equal(shell.snap.playback.browser.intent, 101)
  const begin = live.load()
  pending.shift()(state(102, true))
  await begin
  assert.equal(plays, wasPlaying + 1)
  live.audio.prepare('session', 2)
  live.audio.settled(2, true)
  speaker.pause()
  const delayed = pending.shift()
  const resume = live.sendCmd({ cmd: 'toggle-play' })
  pending.shift()(state(104, true))
  await resume
  delayed(state(103, false))
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(plays, wasPlaying + 2)
  assert.equal(speaker.paused, false)
  assert.equal(shell.snap.playback.browser.intent, 104)

  // Two delayed commands straddle loading. A snapshot without an active
  // stream must not reset the ordering barrier and let an old play through.
  const ordered = (seq, intent, playing, run = 1) => {
    const item = state(intent, playing)
    if (!intent) item.playback.browser = intent === null ? null : { sound: 0, intent: 0, jump: 0 }
    return { ...item, web_run: run, web_seq: seq }
  }
  const reply = () => {
    const request = live.sendCmd({ cmd: 'set-volume', volume: 65 })
    const deliver = pending.shift()
    return snapshot => { deliver(snapshot); return request }
  }
  for (const empty of [0, null]) {
    const seq = empty === 0 ? 10 : 20
    const delayedEmpty = reply(), delayedPlay = reply()
    await reply()(ordered(seq + 2, 110 + seq, true))
    live.audio.prepare('session', seq)
    live.audio.settled(seq, true)
    pending.shift()(ordered(seq + 3, 111 + seq, false))
    await new Promise(resolve => setImmediate(resolve))
    const before = plays
    assert.ok(live.audio.quiet())
    await delayedEmpty(ordered(seq, empty, false))
    await delayedPlay(ordered(seq + 1, 110 + seq, true))
    assert.equal(plays, before, 'old replies spanning loading must not restart music')
    assert.equal(shell.snap.web_seq, seq + 3)
    assert.ok(live.audio.quiet())
    // A real stop or engine change, then a new play, must still take effect.
    await reply()(ordered(seq + 4, empty, false))
    assert.equal(shell.snap.web_seq, seq + 4)
    assert.equal(speaker.src, undefined)
    await reply()(ordered(seq + 5, 112 + seq, true))
    assert.equal(plays, before + 1)
  }
  // A restarted server starts its own sequence. Old servers omit both fields.
  await reply()(ordered(1, 1, false, 2))
  assert.ok(live.audio.quiet())
  await reply()(state(undefined, true))
  assert.equal(speaker.paused, false)
}
const script = (p < 0 ? read('inline-video.js') + '\n' + read('own.js') : packed(process.argv[p + 1])) + '\nOwn'
const copy = value => structuredClone(value)
const tick = () => new Promise(done => setImmediate(done))
const until = async test => {
  const end = Date.now() + 2000
  while (!test()) { assert.ok(Date.now() < end, 'missing bridge message'); await tick() }
}
const timeout = setTimeout(() => { throw Error('An API call did not settle') }, 10000)
let markup
runInNewContext(sample, { lx: { nativeVideo() {}, page: p => { markup = p.show().html } } })
assert.ok(!markup.includes('REPLACE_WITH_'))
assert.match(markup, /data-lx-native-video/)

function element(left, top, width, height, parentElement) {
  const classes = new Set()
  return {
    parentElement, isConnected: true, offsetWidth: width, offsetHeight: height, clientWidth: width, clientHeight: height,
    left, top, width, height, clientLeft: 0, clientTop: 0, setAttribute() {}, remove() { this.isConnected = false },
    style: { visibility: 'visible', opacity: '1', overflowX: 'visible', overflowY: 'visible', getPropertyValue: () => '' },
    classList: { add: k => classes.add(k), remove: k => classes.delete(k), contains: k => classes.has(k),
      toggle: (k, on) => on ? classes.add(k) : classes.delete(k) },
    getBoundingClientRect() {
      const { left, top, width, height } = this
      return { left, top, width, height, right: left + width, bottom: top + height }
    },
  }
}
function environment(innerWidth, innerHeight) {
  const events = new Map(), frames = new Set(), observers = new Set()
  const root = element(0, 0, innerWidth, innerHeight)
  const scope = {
    innerWidth, innerHeight, navigator: {}, MessageChannel, MessageEvent, Event, URLSearchParams, location: {}, crypto: webcrypto,
    addEventListener(type, fn) { if (!events.has(type)) events.set(type, new Set()); events.get(type).add(fn) },
    removeEventListener(type, fn) { events.get(type)?.delete(fn) },
    emit(type, e = {}) { events.get(type)?.forEach(f => f(e)) },
    requestAnimationFrame(f) { frames.add(f); return f }, cancelAnimationFrame(f) { frames.delete(f) },
    draw() { for (const f of [...frames]) { frames.delete(f); f() } },
    mutate() { for (const f of [...observers]) f([]) }, frames,
    MutationObserver: class { constructor(f) { this.f = f } observe() { observers.add(this.f) } disconnect() { observers.delete(this.f) } },
    ResizeObserver: class { observe() {} disconnect() {} },
    getComputedStyle: el => el.style,
    document: {
      documentElement: root, body: element(0, 0, innerWidth, innerHeight, root), head: { append() {} },
      createElement: tag => tag === 'style' ? { sheet: { cssRules: [{ style: {} }] }, remove() {} } : {},
      addEventListener() {}, querySelectorAll: () => [],
    },
  }
  scope.window = scope.top = scope
  return scope
}

// Use the actual Own.draw, srcdoc bootstrap and MessagePorts, with independently movable DOMs.
function setup({ name = markup, available = true, native = true, openResult = true, marked = true } = {}) {
  const host = environment(390, 800), frame = environment(300, 190)
  const calls = [], whole = [], doc = host.document, make = doc.createElement
  const id = 'tester/inline', block = { kind: 'html', name }
  const page = { id, args: {}, tabs: [], blocks: [{ kind: 'group', name: 'group', items: [block] }] }
  const plugin = { active: true, manifest: { id: 'tester' } }
  const stage = element(0, 80, 390, 520, doc.body), holder = element(20, 50, 320, 220, stage)
  stage.style.overflowY = 'auto'
  const view = element(20, 50, 320, 220, holder)
  Object.assign(view.style, { paddingLeft: '10px', paddingRight: '10px', paddingTop: '10px', paddingBottom: '20px' })
  view.contentWindow = frame
  holder.replaceChildren = el => { holder.firstElementChild = el }
  const body = stage.firstElementChild = element(0, 0, 390, 600, stage)
  body.classList.add('own-body')
  Object.assign(body, { dataset: { page: 'own:' + id }, has: [], children: [], append(el) { this.children.push(el) },
    querySelectorAll: selector => selector === '.own-frame' ? [holder] : [] })
  doc.getElementById = () => stage
  doc.createElement = tag => tag === 'iframe' ? view : make(tag)
  const topbar = element(0, 580, 390, 70)
  doc.querySelectorAll = selector => selector.includes('.topbar') ? [topbar] : []
  const scroller = element(15, 5, 255, 160, frame.document.body)
  scroller.style.overflowY = scroller.style.overflowX = 'auto'
  const target = element(5, -10, 295, 160, scroller)
  frame.document.querySelector = () => marked ? target : null
  // Chromium integration also uses real clicks. Here we can change the phase without a browser.
  frame.Event = class { get eventPhase() { return this.phase } }
  const handlers = { lxVideoWindow: { postMessage: op => whole.push(op) } }
  if (native) handlers.lxInlineVideo = { postMessage(m) {
    calls.push(copy(m))
    if (m.op === 'capabilities') return Promise.resolve({ available, protected: false, prefetch: true })
    if (m.op === 'open') return Promise.resolve(typeof openResult === 'function' ? openResult(m) : openResult)
    return Promise.resolve(true)
  } }
  Object.assign(host, {
    here: { on: true }, speaker: { paused: true },
    webkit: { messageHandlers: handlers }, snap: { ui: { pages: [page], entries: [] }, plugins: [plugin] },
    page: 'own:' + id, macWindow: null, lxSink: {}, LX_FILM_CSS: '', inApp: true, onPhone: () => true, html: String,
    sendCmd: async () => ({}), load: async () => {}, setPage: p => { host.page = p },
  })
  const own = runInNewContext(script, host)
  own.draw(stage)
  const hello = { source: frame, data: { lxInlineVideo: true }, ports: [{}], isTrusted: true, origin: 'null' }
  for (const invalid of [{ source: {} }, { origin: 'https://example.invalid' }, { isTrusted: false }, { ports: [] }]) {
    host.emit('message', { ...hello, ...invalid })
  }
  assert.equal(calls.length, 0)
  frame.parent = { postMessage(data, origin, ports) { host.emit('message', { ...hello, data, ports }) } }
  runInNewContext(view.srcdoc.match(/<script>([\s\S]*?)<\/script>/)[1], frame)
  const api = frame.lx.nativeVideo
  return { api, host, frame, calls, view, whole, target, scroller, own, plugin, page, block, stage, topbar,
    dispose() { host.emit('pagehide') } }
}

{
  // The picture may have exited before the music thread has answered the
  // pause. The old sound must stay guarded through the entire round trip.
  for (const action of ['switch', 'pause', 'stop', 'exit']) {
    const t = setup()
    assert.equal(await t.api.open('one'), true)
    const id = t.calls.find(c => c.op === 'open').session
    t.host.snap.playback = { playing: true, browser: { sound: 7 } }
    const audio = t.host.lxInlineAudio
    assert.equal(audio.prepare(id, 'first'), true)
    if (action === 'switch') {
      assert.equal(await t.api.switch('two'), true)
      const next = t.calls.filter(c => c.op === 'open').at(-1).session
      assert.equal(audio.prepare(id, 'stale'), null)
      assert.equal(audio.prepare(next, 'second'), true)
      audio.settled('second', false)
    } else if (action === 'pause') {
      t.host.emit('lx-inline-state', { detail: { session: id, state: 'paused', paused: true } })
    } else if (action === 'stop') await t.api.stop()
    else t.dispose()
    assert.equal(t.host.here.handoff?.sound, 7)
    audio.settled('first', true)
    assert.equal(t.host.here.handoff?.confirmed, true)
    assert.equal(t.host.here.handoff?.pending.size, 0)
    assert.equal(audio.quiet(), false)
    t.dispose()
  }
}
{
  const plain = setup({ name: '<p>ordinary</p>' })
  assert.equal(plain.api, undefined)
  assert.equal(plain.view.inline, undefined)
  for (const options of [{ native: false }, { available: false }, { name: '<!-- data-lx-native-video -->', marked: false }]) {
    const t = setup(options)
    assert.deepEqual(copy(await t.api.capabilities()), { available: false, protected: false, prefetch: false })
    assert.equal(await t.api.open('demo'), false)
    if (!options.marked && options.name) assert.equal(t.calls.length, 0)
    assert.equal(t.calls.some(m => m.op === 'open'), false)
    t.dispose()
  }
}

{
  const { api, host, frame, calls, whole, view, target, scroller, topbar, dispose, own, block, stage } = setup()
  assert.deepEqual(copy(await api.capabilities()), { available: true, protected: false, prefetch: false })
  assert.deepEqual(calls, [{ op: 'capabilities', page: '["tester/inline",{}]' }])
  for (const ref of ['https://example.invalid', 'a/b', 'x\n', 'a b', '中', 'x'.repeat(129), '', null]) assert.equal(await api.open(ref), false)
  for (const options of [{ protected: true }, { url: '' }, { key: [] }, { page: 'elsewhere' }, { at: NaN }, { muted: 1 }, { rate: 3 }]) {
    assert.equal(await api.open('demo', options), false)
  }
  assert.equal(calls.length, 1)
  const values = { at: 3, paused: true, muted: false, volume: .6, rate: 1.5, protected: false }
  assert.equal(await api.open('demo-1', values), true)
  const first = calls[1].session
  assert.match(first, /^[a-f0-9]{32}$/)
  assert.deepEqual(calls[1], { op: 'open', page: '["tester/inline",{}]', session: first, ref: 'demo-1', ...values })
  assert.deepEqual(calls[2], { op: 'layout', session: first, rect: [35, 50, 295, 160], clip: [45, 80, 255, 130], viewport: [390, 800] })
  assert.equal(await api.open('protected', { protected: true }), false)
  assert.equal(await api.fullscreen(true), false)
  assert.equal(calls.length, 3)
  for (const [op, value] of [['seek', -1], ['seek', 86401], ['rate', 0], ['rate', Infinity], ['volume', 2], ['muted', 0]]) {
    assert.equal(await api[op](value), false)
  }
  assert.equal(calls.length, 3)
  for (const [op, value] of [['play'], ['pause'], ['seek', 86400], ['rate', .5], ['volume', 0], ['muted', true], ['state']]) {
    assert.equal(await api[op](value), true)
    assert.deepEqual(calls.at(-1), { op, session: first, value: value ?? null })
  }
  assert.equal(host.lxInlineAudio.prepare(first), true)
  assert.equal(host.lxInlineAudio.quiet(), true)
  host.here.on = false
  assert.equal(host.lxInlineAudio.prepare(first), false)
  host.here.on = true
  const beforeMusic = calls.length
  host.emit('play', { isTrusted: true, target: host.speaker })
  host.speaker.paused = false
  host.emit('play', { isTrusted: false, target: host.speaker })
  host.emit('play', { isTrusted: true, target: {} })
  assert.equal(calls.length, beforeMusic)
  assert.equal(host.lxInlineAudio.quiet(), false)
  host.emit('play', { isTrusted: true, target: host.speaker })
  assert.deepEqual(calls.at(-1), { op: 'pause', session: first })
  host.speaker.paused = true
  const count = calls.length
  const initial = view.inline
  block.value = 290
  own.draw(stage)
  assert.equal(view.inline, initial)
  assert.equal(view.parentElement.style.height, '290px')
  host.emit('scroll'); host.emit('resize'); host.emit('scroll')
  assert.equal(host.frames.size, 1)
  host.draw()
  assert.equal(host.frames.size, 0)
  assert.equal(calls.length, count)
  target.top = -40
  frame.emit('scroll'); frame.draw()
  await until(() => host.frames.size)
  host.draw()
  assert.deepEqual(calls.at(-1).clip, [45, 80, 255, 100])
  view.top = 500
  host.emit('scroll'); host.draw()
  assert.deepEqual(calls.at(-1).clip, [45, 515, 255, 65])
  view.top = 581
  host.emit('scroll'); host.draw()
  assert.deepEqual(calls.at(-1).clip, [0, 0, 0, 0])
  view.top = 500
  topbar.top = 670
  host.emit('resize'); host.draw()
  assert.deepEqual(calls.at(-1).clip, [45, 515, 255, 85])
  host.innerWidth = 240
  host.emit('orientationchange'); host.draw()
  assert.deepEqual(calls.at(-1).clip, [45, 515, 195, 85])
  assert.deepEqual(calls.at(-1).viewport, [240, 800])
  host.document.documentElement.style.getPropertyValue = key => key === '--safe-right' ? '21px' : ''
  host.emit('resize'); host.draw()
  assert.deepEqual(calls.at(-1).clip, [45, 515, 174, 85])
  host.visualViewport = { width: 180, height: 570, offsetLeft: 5, offsetTop: 5 }
  host.emit('resize'); host.draw()
  assert.deepEqual(calls.at(-1).clip, [45, 515, 140, 60])
  delete host.visualViewport
  scroller.style.opacity = '0'
  frame.mutate(); frame.draw()
  await until(() => host.frames.size); host.draw()
  assert.deepEqual(calls.at(-1).clip, [0, 0, 0, 0])
  assert.equal(await api.switch('d.2'), true)
  const next = calls.at(-2).session
  assert.notEqual(next, first)
  assert.equal(calls.at(-1).op, 'layout')
  assert.equal(calls.at(-1).session, next)
  const states = [], off = api.onState(s => states.push(copy(s)))
  const detail = { state: 'playing', position: 2, duration: 5, buffered: 1, paused: false, rate: 1, volume: .8, muted: false }
  for (const session of [first, next]) host.emit('lx-inline-state', { detail: { ...detail, session, key: [], url: '' } })
  await until(() => states.length)
  assert.deepEqual(states, [{ ...detail, session: next }])
  off()
  host.emit('lx-inline-state', { detail: { ...detail, session: next } })
  assert.equal(await api.stop(), true)
  assert.deepEqual(calls.at(-1), { op: 'stop', session: next, value: null })
  assert.equal(states.length, 1)
  assert.equal(await api.play(), false)
  assert.equal(host.document.documentElement.classList.contains('lx-inline'), false)
  assert.deepEqual(whole, [])
  dispose()
}

{
  let accept
  const t = setup({ openResult: new Promise(resolve => { accept = resolve }) })
  const opening = t.api.open('demo-1')
  const follow = t.api.pause()
  assert.equal(await follow, true)
  assert.deepEqual(t.calls.map(m => m.op), ['capabilities', 'open', 'layout', 'pause'])
  const old = t.calls[1].session, newer = t.api.switch('demo-2')
  await until(() => t.calls.length === 7)
  assert.deepEqual(t.calls[4], { op: 'stop', session: old, value: null })
  const next = t.calls[5].session
  assert.notEqual(old, next)
  accept(true)
  assert.equal(await opening, false)
  assert.equal(await newer, true)
  const states = []
  t.api.onState(state => states.push(copy(state)))
  t.host.emit('lx-inline-state', { detail: { session: old, state: 'stopped' } })
  t.host.emit('lx-inline-state', { detail: { session: next, state: 'error', error: 'decode' } })
  await until(() => states.length)
  assert.deepEqual(states, [{ session: next, state: 'error', error: 'decode' }])
  assert.equal(t.host.document.documentElement.classList.contains('lx-inline'), false)
  assert.equal(await t.api.play(), false)
  assert.equal(await t.api.switch('recovered'), true)
  const session = t.calls.at(-1).session
  assert.equal(await t.api.stop(), true)
  assert.deepEqual(states.at(-1), { session, state: 'stopped' })
  t.dispose()
}

{
  const t = setup({ openResult: false })
  assert.equal(await t.api.open('rejected'), false)
  assert.equal(await t.api.seek(0), false)
  assert.equal(t.host.document.documentElement.classList.contains('lx-inline'), false)
  t.dispose()
}

{
  const { api, host, frame, whole, view, target, dispose } = setup()
  const sizes = [], off = api.onFullscreen(on => sizes.push(on))
  assert.equal(await api.open('full'), true)
  function click(isTrusted, phase) {
    const e = new frame.Event()
    Object.assign(e, { isTrusted, phase })
    frame.emit('click', e)
  }
  for (const [trusted, phase] of [[false, 2], [true, 0]]) {
    click(trusted, phase)
    assert.equal(await api.fullscreen(true), false)
  }
  host.navigator.userActivation = { isActive: false }
  click(true, 2)
  assert.equal(await api.fullscreen(true), false)
  delete host.navigator.userActivation
  click(true, 2)
  assert.equal(await api.fullscreen(true), true)
  assert.equal(api.isFullscreen, true)
  assert.equal(view.classList.contains('lx-inline-expanded'), true)
  assert.equal(target.classList.contains('lx-inline-target'), true)
  host.emit('lx-video-back')
  await until(() => !api.isFullscreen)
  assert.equal(await api.fullscreen(true), false)
  assert.deepEqual(sizes, [true, false])
  assert.deepEqual(whole, ['video-enter', 'video-exit'])
  click(true, 2)
  for (const on of [true, false]) {
    const result = await Promise.all([api.fullscreen(on), api.switch(on ? 'next' : 'back')])
    assert.deepEqual(result, [true, true])
    assert.equal(api.isFullscreen, on)
    assert.equal(view.classList.contains('lx-inline-expanded'), on)
    assert.equal(target.classList.contains('lx-inline-target'), on)
  }
  assert.deepEqual(sizes, [true, false, true, false])
  assert.deepEqual(whole, ['video-enter', 'video-exit', 'video-enter', 'video-exit'])
  off()
  dispose()
}

// The native side may reject B before replacing A. While B's reply is pending, another action
// must not strand A with no page left to stop it.
for (const action of ['stop', 'leave', 'switch']) {
  let rejectB
  const t = setup({ openResult: m => m.ref === 'A' || (m.ref === 'B' && new Promise(done => { rejectB = () => done(false) })) })
  assert.equal(await t.api.open('A'), true)
  const a = t.calls.find(c => c.ref === 'A').session
  const result = t.api.switch('B')
  await until(() => rejectB)
  if (action === 'leave') t.dispose()
  if (action === 'stop') await t.api.stop()
  if (action === 'switch') assert.equal(await t.api.switch('C'), false)
  rejectB()
  await tick()
  if (action !== 'leave') assert.equal(await result, false)
  assert.equal(t.calls.filter(c => c.op === 'stop' && c.session === a).length, 1, action)
  assert.ok(t.calls.findIndex(c => c.op === 'stop' && c.session === a) < t.calls.findIndex(c => c.ref === 'B'))
  t.dispose()
}

// Captured identity must still match even between two renders, including another visit with new args.
for (const leave of [
  t => { t.host.page = 'home' },
  t => { t.host.snap.ui.pages.push({ ...t.page, args: { n: 1 } }); t.own.show(t.page.id, { n: 1 }) },
  t => { t.plugin.active = false },
  t => { t.host.snap.ui.pages = [] },
  t => { t.block.name += ' ' },
  t => { t.page.blocks = [] },
  t => { t.view.remove(); t.host.mutate() },
  t => { t.target.remove(); t.frame.mutate() },
  t => { t.view.onload(); t.view.onload() },
  t => t.dispose(),
]) {
  const t = setup()
  assert.equal(await t.api.open('demo'), true)
  const session = t.calls.at(-1).session
  leave(t)
  t.own.checkInline()
  await until(() => t.calls.at(-1).op === 'stop')
  t.dispose()
  assert.deepEqual(t.calls.filter(c => c.op === 'stop'), [{ op: 'stop', session, value: null }])
  assert.equal(t.host.document.documentElement.classList.contains('lx-inline'), false)
}
clearTimeout(timeout)
console.log('inline video JS checks passed')
