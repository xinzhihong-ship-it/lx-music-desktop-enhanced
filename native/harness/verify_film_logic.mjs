// verify_film_logic.mjs : what film.js decides, without a browser: a made-up page and a made-up decoder
import { readFileSync } from 'node:fs'; import assert from 'node:assert/strict'; import { setTimeout as sleep } from 'node:timers/promises'
const mk = () => { const el = { dataset: {}, style: {}, children: [], hidden: false, value: '', list: '', textContent: '', disabled: false, tagName: 'DIV',
  classList: { s: new Set(), add(...a) { a.forEach(x => this.s.add(x)) }, remove(...a) { a.forEach(x => this.s.delete(x)) }, toggle(x, on) { on ? this.s.add(x) : this.s.delete(x) }, contains(x) { return this.s.has(x) } },
  l: {}, addEventListener(t, f) { (this.l[t] ||= []).push(f) }, removeAttribute() {}, load() {}, pause() {}, setAttribute() {}, getAttribute: () => '', querySelector(q) { return this.q[q] ||= mk() }, q: {}, querySelectorAll: () => [mk(), mk()], contains: () => true, replaceChildren() {},
  getBoundingClientRect: () => ({ left: 0, top: 0, width: 800, height: 450, right: 800, bottom: 450 }) }; return el }
const note = mk(); note.children = [mk(), mk(), mk(), mk()]
globalThis.innerHeight = 900; Object.defineProperty(globalThis, 'navigator', { value: { userAgent: 'Chrome/156.0.0.0' }, configurable: true }); globalThis.devicePixelRatio = 1; globalThis.localStorage = { getItem: () => null, setItem() {} }; globalThis.Option = function () {}
const heard = new Set(); globalThis.addEventListener = (t, f) => { if (t === 'message') heard.add(f) }; globalThis.removeEventListener = (t, f) => heard.delete(f); globalThis.getComputedStyle = () => ({ getPropertyValue: () => '' })
globalThis.document = { createElement: () => Object.assign(mk(), { said: [], remove() { this.gone = true }, get contentWindow() { return this.win ||= { postMessage: d => this.said.push(d) } } }),  addEventListener() {}, removeEventListener() {}, elementFromPoint: () => null, hidden: false }
const lxFilm = new Function(readFileSync(process.argv[2] || new URL('./crates/lx-shell-web/src/film.js', import.meta.url), 'utf8') + ';return lxFilm')()
const run = async (data, steps) => {
  const box = mk(); box.q['.film-note'] = note; const pic = mk(); box.q['.film-pic'] = pic
  const orders = [], events = [], s = { open: true, ready: true, name: '', position: 0, duration: 100, width: 1920, height: 1080, error: '', ended: false }
  const film = lxFilm(box, { send: e => events.push(e), quiet() {}, native: async o => { if (o.op === 'open') { Object.assign(s, { name: o.name, position: o.at || 0, error: '', ended: false }) } if (o.op !== 'state' && o.op !== 'place') orders.push(o); if (s.name && !s.paused) s.position += 0.3; return { ...s } } })
  film.update(data); await sleep(700); try { await steps({ film, s, orders, events, box, press: f => box.l.click.forEach(run => run({ target: { closest: () => ({ dataset: { f } }) } })) }) } finally { film.close() }
}
const items = n => [0, 1, 2].map(i => ({ title: `第 ${i + 1} 集`, url: `https://x/${n}/${i}.mp4` }))
await Promise.all([
  // Another video engine goes on at the same place, and one that does not play the format offers the one that does.
  (async () => {
    const v = [mk(), mk()]; for (const x of v) Object.assign(x, { readyState: 4, videoWidth: 1920, videoHeight: 1080, currentTime: 42, duration: 90, paused: false, src: '', buffered: { length: 0 }, play: async () => {}, removeAttribute() { x.src = '' } })
    const box = mk(); box.q['.film-note'] = Object.assign(mk(), { children: [mk(), mk(), mk(), mk()] }); box.q['.film-pic'] = Object.assign(mk(), { querySelectorAll: () => v })
    const orders = [], chose = []; let ready = true, now = {}
    const film = lxFilm(box, { send() {}, quiet() {}, native: async o => { if (o.op !== 'state' && o.op !== 'place') orders.push(o); if (o.op === 'open') now = { name: o.name, position: 30, duration: 100, width: 9, height: 9 }; if (o.op === 'close') now = {}; return { open: !!now.name, ready, error: '', ...now } },
      mpv: { look: async () => ({ found: false, megabytes: 29 }), install() {}, stop() {}, choose: load => chose.push(load) } })
    film.use('video.mpv'); film.update({ items: items('a') }); await sleep(600); assert.equal(film.state.engine, 'native')
    ready = false; film.use('video.system'); await sleep(500)
    assert.equal(film.state.engine, 'web'); assert.equal(orders.at(-1).op, 'close'); assert.match(v[0].src, /a\/0\.mp4#t=30/)
    for (const x of v) x.error = { code: 4, message: '' }; for (let i = 0; i < 2; i++) { for (const x of v) x.l.error.forEach(f => f()); await sleep(400) }
    await sleep(1300); const text = box.q['[data-f="aid"]'].textContent; assert.match(text, /换成 MPV 视频引擎.*29 MB/); box.l.click.forEach(run => run({ target: { closest: () => ({ dataset: { f: 'first' } }) } })); assert.deepEqual(chose, [true])
    // A plugin of the user is there only after a second.
    for (const x of v) x.error = null; film.use('user.video-engine.mine'); await sleep(900); assert.equal(film.state.engine, 'web'); ready = true; await sleep(500); assert.equal(film.state.engine, 'native'); assert.equal(film.state.error, '')
    film.close()
  })(),
  // The menu of the player says `input` and then `change`, without the focus.
  run({ items: [{ title: 'q', sources: [{ name: '720P', url: 'https://x/7.mp4' }, { name: '1080P', url: 'https://x/10.mp4' }] }], index: 0 }, async ({ orders, box }) => {
    const choose = (f, v) => { const el = box.q[`[data-f="${f}"]`]; el.dataset.f = f; el.tagName = 'SELECT'; el.blur = () => {}; el.value = v; for (const t of ['input', 'change']) box.l[t].forEach(run => run({ target: el })) }
    choose('rate', '1.5'); await sleep(50); assert.equal(orders.filter(o => o.op === 'rate').at(-1).rate, 1.5)
    choose('source', '1080P'); await sleep(50); assert.equal(orders.filter(o => o.op === 'open').at(-1).url, 'https://x/10.mp4')
  }),
  // A tap on a button acts when the finger goes up, once. One that moved, a second finger and a scroll do not.
  run({ items: items('f'), index: 0 }, async ({ film, box }) => {
    const b = { dataset: { f: 'play' }, clicks: 0, closest: () => b, click() { b.clicks++; box.l.click.forEach(f => f({ target: b })) } }; let kept = 0
    const tap = (x = 0, fingers = 1, cancelable = true) => { const at = x => ({ clientX: x, clientY: 0 }); box.l.touchstart[0]({ touches: Array(fingers).fill(at(0)), target: b }); box.l.touchend[0]({ changedTouches: [at(x)], cancelable, preventDefault() { kept++ } }) }
    tap(); assert.equal(film.state.paused, true); tap(4); assert.equal(film.state.paused, false); assert.deepEqual([b.clicks, kept], [2, 2])
    tap(30); tap(0, 2); tap(0, 1, false); assert.deepEqual([b.clicks, kept, film.state.paused], [2, 2, false])
    // The first tap on the picture brings the controls back, although the browser moves its mouse before the click.
    const pic = box.q['.film-pic'], idle = () => box.classList.contains('film-idle'), on = { closest: () => null }; pic.contains = x => x === on; box.classList.add('film-full', 'film-idle')
    box.l.touchstart[0]({ touches: [{ clientX: 0, clientY: 0 }], target: on }); box.l.touchend[0]({ changedTouches: [{ clientX: 0, clientY: 0 }], cancelable: true, preventDefault() { kept++ } }); box.l.mousemove[0]({}); assert.equal(idle(), true)
    box.l.click.forEach(f => f({ target: on })); await sleep(400); assert.deepEqual([idle(), film.state.paused, kept], [false, false, 2])
    await sleep(320); box.l.click.forEach(f => f({ target: on })); await sleep(400); assert.equal(film.state.paused, true, 'the next one pauses')
    // Two quick taps: an iPhone says one click and a double one, the others two clicks and a double one.
    const large = () => box.classList.contains('film-full'), say = t => box.l[t].forEach(f => f({ target: on })), finger = () => box.l.touchstart[0]({ touches: [{ clientX: 0, clientY: 0 }], target: on })
    await sleep(320); finger(); say('click'); say('dblclick'); await sleep(400); assert.deepEqual([large(), film.state.paused], [false, true])
    await sleep(700); finger(); say('click'); say('click'); say('dblclick'); await sleep(400); assert.deepEqual([large(), film.state.paused], [true, true])
  }),
  // The controls do not go away under a finger that is just pressing them, and later they do.
  run({ items: items('t'), index: 0 }, async ({ box, press }) => {
    box.q['.film-bar'].contains = () => false; const down = () => (box.l.pointerdown || []).forEach(f => f({ target: box })), idle = () => box.classList.contains('film-idle')
    press('full'); await sleep(2500); down(); await sleep(700); assert.equal(idle(), false, 'the controls went away during a tap')
    await sleep(2500); assert.equal(idle(), true); down(); assert.equal(idle(), true, 'the first tap only brings them back, when it is over')
  }),
  // An address that is refused, and one that never comes: both are said, the old episode is still, and a good address goes on by itself.
  run({ items: [{ title: '1', url: 'https://x/a.mp4' }, { title: '2', url: '', sources: [], refused: '视频地址要以 https:// 开头' }], index: 0 }, async ({ film, orders, events, press }) => {
    press('next'); await sleep(300); assert.equal(film.state.index, 1); assert.deepEqual([orders.at(-1).op, orders.at(-1).on], ['pause', true]); assert.equal(film.state.error, '')
    press('play'); press('play'); await sleep(100); assert.ok(!orders.some(o => o.op === 'pause' && o.on === false), 'the old episode went on')
    await sleep(3000); assert.match(film.state.error, /不能用：视频地址要以 https/); assert.ok(events.some(e => e.type === 'error' && e.message === film.state.error))
    const asked = events.filter(e => e.type === 'need').length; press('retry'); await sleep(100); assert.equal(film.state.error, ''); assert.equal(events.filter(e => e.type === 'need').length, asked + 1)
    await sleep(3300); assert.ok(film.state.error)
    film.update({ items: [{ title: '1', url: 'https://x/a.mp4' }, { title: '2', url: 'https://x/b.mp4' }], index: 1 }); await sleep(300); assert.equal(film.state.error, ''); assert.equal(orders.filter(o => o.op === 'open').at(-1).url, 'https://x/b.mp4')
  }),
  run({ items: [{ title: '1' }], index: 0 }, async ({ film }) => { await sleep(28000); assert.equal(film.state.error, ''); await sleep(2500); assert.equal(film.state.error, '插件没有给出这一集的地址') }),
  // Controls of a plugin hear how things are, and only they give orders.
  run({ items: items('a'), index: 0 }, async ({ film, s, orders, events, box }) => {
    const bar = box.q['.film-bar'], views = []; bar.append = v => views.push(v)
    film.wear({ html: '<b>x</b>', height: 500 }); const [view] = views; assert.equal(bar.style.height, '240px'); assert.ok(view.srcdoc.includes("default-src 'none'") && view.srcdoc.endsWith('<b>x</b>'))
    view.onload(); assert.equal(view.said[0].title, '第 1 集'); assert.deepEqual(view.said[0].items.length, 3)
    const say = (what, value, source = view.contentWindow) => heard.forEach(f => f({ source, data: { lx: { do: what, value } } }))
    const last = op => orders.filter(o => o.op === op).at(-1)
    say('seek', 50); say('seek', 'x'); await sleep(50); assert.equal(last('seek').to, 50); say('rate', 9); await sleep(50); assert.equal(last('rate').rate, 4); say('volume', 30); await sleep(50); assert.equal(orders.filter(o => o.op === 'volume').at(-1).volume, 30)
    say('pause'); assert.equal(film.state.paused, true); say('key', ' '); assert.equal(film.state.paused, false); say('constructor'); say('next', 0, {}); assert.equal(film.state.index, 0); say('episode', 2); assert.equal(film.state.index, 2); assert.ok(events.some(e => e.type === 'play' && e.index === 2))
    film.wear(null); assert.ok(view.gone); say('prev'); assert.equal(film.state.index, 2)
  }),
  run({ items: items('a'), index: 0 }, async ({ film, s, orders, events }) => {
    assert.equal(orders[0].url, 'https://x/a/0.mp4'); assert.equal(orders.find(o => o.op === 'next').url, 'https://x/a/1.mp4')
    s.name = orders.find(o => o.op === 'next').name; s.position = 0; await sleep(600)
    assert.equal(film.state.index, 1); assert.ok(events.some(e => e.type === 'play' && e.index === 1))
    const n = orders.filter(o => o.op === 'open').length
    film.update({ items: items('a'), index: 1 }); film.update({ items: items('fresh'), index: 1 }); await sleep(300)
    assert.equal(orders.filter(o => o.op === 'open').length, n, 'new addresses alone change nothing')
    film.update({ items: items('b'), index: 1, id: 'b' }); await sleep(300); assert.equal(orders.filter(o => o.op === 'open').at(-1).url, 'https://x/b/1.mp4')
    film.update({ items: items('c'), index: 1, id: 'c' }); await sleep(300); assert.equal(orders.filter(o => o.op === 'open').at(-1).url, 'https://x/c/1.mp4')
    film.update({ items: items('c').map(i => ({ ...i, title: 'x' + i.title })), index: 1, id: 'c' }); await sleep(200); assert.equal(orders.filter(o => o.op === 'open').length, n + 2)
    film.update({ items: items('c'), index: 0, id: 'c' }); await sleep(200); assert.equal(film.state.index, 0)
  }),
  run({ items: [{ url: 'https://x/one.mp4?t=1' }] }, async ({ film, orders }) => {
    film.update({ items: [{ url: 'https://x/one.mp4?t=2' }] }); assert.equal(orders.filter(o => o.op === 'open').length, 1)
    film.update({ items: [{ url: 'https://x/two.mp4' }] }); await sleep(100); assert.equal(orders.filter(o => o.op === 'open').at(-1).url, 'https://x/two.mp4')
  }),
  run({ items: items('a').map((x, i) => i ? { title: x.title } : x), index: 0 }, async ({ film, s, orders, events }) => {
    s.position = 30; await sleep(400); assert.ok(events.some(e => e.type === 'need' && e.index === 1 && !e.failed)); film.update({ items: items('a'), index: 0 }); await sleep(400)
    assert.equal(orders.filter(o => o.op === 'next').at(-1).url, 'https://x/a/1.mp4')
    s.error = 'x'; await sleep(400); assert.equal(orders.filter(o => o.op === 'open').length, 2, 'once more'); s.error = 'x'; await sleep(500)
    assert.ok(film.state.error); assert.ok(events.some(e => e.type === 'need' && e.failed)); assert.ok(events.some(e => e.type === 'error'))
    film.update({ items: [{ title: '第 1 集', url: 'https://x/other.mp4' }], index: 0 }); await sleep(300); assert.equal(film.state.error, ''); assert.equal(orders.filter(o => o.op === 'open').at(-1).url, 'https://x/other.mp4')
  }),
  // Two episodes on at once. The plugin follows late, and its answers are no wishes; what is pressed there afterwards is one.
  run({ items: items('a'), index: 0 }, async ({ film, orders, events, press }) => {
    const plays = () => events.filter(e => e.type === 'play').map(e => e.index).join(), say = index => film.update({ items: items('a'), index })
    press('next'); press('next'); assert.equal(film.state.index, 2); await sleep(100); say(1); await sleep(100); say(2); await sleep(100)
    assert.equal(film.state.index, 2); assert.equal(plays(), '0,1,2'); say(1); await sleep(100); assert.equal(film.state.index, 1); say(0); await sleep(50); say(1); await sleep(50); assert.equal(film.state.index, 1); assert.equal(plays(), '0,1,2,1,0,1')
  }),
  // The decoder takes three seconds to start, and says that nothing is open until then.
  (async () => {
    const box = mk(); box.q['.film-note'] = Object.assign(mk(), { children: [mk(), mk(), mk(), mk()] }); box.q['.film-pic'] = mk()
    const events = [], opens = []; let there = false
    const film = lxFilm(box, { send: e => events.push(e), quiet() {}, native: async o => { if (o.op === 'open') { opens.push(o.name); await sleep(3000); there = true } return there ? { open: true, ready: true, name: opens.at(-1), position: 2, duration: 100, width: 1920, height: 1080, error: '' } : { open: false, ready: true } } })
    film.update({ items: items('a') }); await sleep(3800); assert.equal(film.state.error, ''); assert.equal(opens.length, 1); assert.equal(film.state.engine, 'native'); film.close()
  })(),
  // The web view's own decoder: another film right after the last change is not thrown away with the old picture.
  (async () => {
    const v = [mk(), mk()]; for (const x of v) Object.assign(x, { readyState: 4, videoWidth: 1920, videoHeight: 1080, currentTime: 1, duration: 90, paused: false, buffered: { length: 0 }, play: async () => {}, removeAttribute() { x.src = '' } })
    const box = mk(); box.q['.film-note'] = Object.assign(mk(), { children: [mk(), mk(), mk(), mk()] }); box.q['.film-pic'] = Object.assign(mk(), { querySelectorAll: () => v })
    const film = lxFilm(box, { send() {}, quiet() {} }), loaded = x => x.l.loadeddata.forEach(f => f())
    film.update({ items: items('a') }); await sleep(400); assert.equal(v[0].src, 'https://x/a/0.mp4')
    film.update({ items: items('b'), id: 'b' }); assert.equal(v[1].src, 'https://x/b/0.mp4'); loaded(v[1])
    film.update({ items: items('c'), id: 'c' }); assert.equal(v[0].src, 'https://x/c/0.mp4')
    await sleep(700); assert.equal(v[0].src, 'https://x/c/0.mp4', 'still loading'); loaded(v[0]); await sleep(700); assert.equal(film.state.name.split('|')[0], '0'); assert.notEqual(v[1].src, 'https://x/b/0.mp4'); film.close()
  })(),
  // An iPhone that has the video but stays at one picture: opened again at the same place, soon and not without end. One that
  // the system has paused is left alone, and so is one that still waits or has nothing to show yet.
  ...['stuck', 'paused', 'empty', 'waits', 'goes'].map(async how => {
    const v = [mk(), mk()]; let loads = 0
    for (const x of v) Object.assign(x, { readyState: how === 'waits' ? 2 : 4, videoWidth: 1920, videoHeight: 1080, currentTime: 0.04, duration: 90, paused: how === 'paused', src: '', load() { if (x.src) { loads++; x.currentTime = 0.04; if (loads > 1) setTimeout(() => x.l.loadeddata.forEach(f => f()), 50) } }, buffered: { length: 1, start: () => 0, end: () => how === 'empty' ? 1 : 90 }, play: async () => {}, removeAttribute() { x.src = '' } })
    const t = how === 'goes' && setInterval(() => { v[0].currentTime += 0.2 }, 200)
    const box = mk(); box.q['.film-note'] = Object.assign(mk(), { children: [mk(), mk(), mk(), mk()] }); box.q['.film-pic'] = Object.assign(mk(), { querySelectorAll: () => v })
    const film = lxFilm(box, { send() {}, quiet() {} }); film.update({ items: items('a').slice(0, 1) }); await sleep(2200); assert.equal(loads, 1, how); await sleep(1300)
    assert.equal(loads, how === 'stuck' ? 2 : 1, how); if (how === 'stuck') assert.match(v[1].src, /#t=0\.04/)
    await sleep(18000); assert.equal(loads, how === 'stuck' ? 3 : 1, how); assert.equal(film.state.error, ''); film.close(); clearInterval(t)
  }),
  // A program of its own that is slow to begin: not given up after 25 seconds, and when it plays after all, the message goes.
  run({ items: items('s').slice(0, 1), index: 0 }, async ({ film, s, orders }) => {
    s.width = 0; s.paused = true; s.position = 0; const opens = () => orders.filter(o => o.op === 'open').length
    film.update({ items: items('u').slice(0, 1), id: 'u' }); await sleep(200); s.position = 0; const n = opens()
    await sleep(29000); assert.equal(opens(), n); assert.equal(film.state.error, '')
  }),
  // What this device cannot decode: an MPV that is being installed takes over at the same place, once it is there.
  (async () => {
    const make = (api, message = '') => {
      const v = [mk(), mk()]; for (const x of v) Object.assign(x, { readyState: 0, videoWidth: 0, videoHeight: 0, currentTime: 0, duration: NaN, paused: false, buffered: { length: 0 }, play: async () => {}, canPlayType: () => '', removeAttribute() { x.src = '' }, load() { x.error = null; if (x.src) setTimeout(() => { x.error = { code: 4, message }; x.l.error.forEach(f => f()) }, 20) } })
      const box = mk(), get = name => box.querySelector(`[data-f="${name}"]`), press = f => box.l.click.forEach(run => run({ target: { closest: () => ({ dataset: { f } }) } }))
      box.q['.film-note'] = Object.assign(mk(), { children: [mk(), mk()] }); box.q['.film-pic'] = Object.assign(mk(), { querySelectorAll: () => v })
      const film = lxFilm(box, { send() {}, quiet() {}, ...api }); film.update({ items: items('a'), index: 1, at: 7 }); return { film, get, press, v }
    }
    const native = (apart, own = { ready: false, opens: [], gone: false }) => ({ own, call: async o => { if (o.op === 'open') own.opens.push(o); return own.opens.length && !own.gone ? { open: true, ready: true, apart, loaded: true, name: own.opens.at(-1).name, position: 9, duration: 100, width: 1920, height: 1080, error: '', paused: !!own.paused } : { open: false, ready: own.ready, apart } } })
    const shop = more => { const m = { now: { found: false, megabytes: 30, line: '', note: '', ...more }, did: [], look: async () => m.now, install: () => { m.did.push('install'); m.now = { ...m.now, installing: true, note: '40%' } }, stop: () => { m.did.push('stop'); m.now = { ...m.now, installing: false } } }; return m }
    const here = native(false), beside = native(false), a = shop(), b = shop(), c = shop({ megabytes: 0, line: 'sudo apt install mpv' }), copied = [], visits = []
    const one = make({ native: here.call, mpv: a }), two = make({ native: beside.call, mpv: b }), three = make({ native: native(false).call, mpv: c, copy: t => copied.push(t) })
    const four = make({ copy: t => copied.push(t), visit: u => visits.push(u) }), five = make({ copy() {}, visit() {} }, 'MEDIA_ELEMENT_ERROR: Format error'), six = make({ other: async () => ({ none: true }), visit: u => visits.push(u), vlc: 'https://x/vlc' })
    await sleep(1900)
    assert.equal(one.film.state.engine, 'web'); assert.match(one.film.state.error, /不能播放这种格式/); assert.match(one.get('aid').textContent, /约 30 MB/); assert.equal(one.get('first').textContent, '安装 MPV 并播放')
    one.press('first'); two.press('first'); assert.deepEqual(a.did, ['install']); assert.equal(three.get('line').textContent, 'sudo apt install mpv'); three.press('first'); assert.deepEqual(copied, ['sudo apt install mpv'])
    assert.equal(four.get('first').textContent, '复制视频地址'); four.press('first'); assert.equal(copied[1], 'https://x/a/1.mp4'); four.press('second'); assert.match(visits[0], /videolan/)
    assert.equal(five.film.state.error, '视频没有加载成功'); assert.ok(five.get('first').hidden && five.get('aid').hidden, 'an address that is gone needs no other player')
    six.press('first'); await sleep(50); assert.equal(six.get('first').textContent, '下载 VLC'); six.press('first'); assert.equal(visits[1], 'https://x/vlc')
    await sleep(1300); assert.equal(one.get('aid').textContent, '40%'); assert.equal(one.get('first').textContent, '取消')
    a.now = b.now = { found: true }; here.own.ready = beside.own.ready = true; await sleep(1600)
    for (const [t, n] of [[one, here], [two, beside]]) { assert.equal(t.film.state.engine, 'native'); assert.equal(n.own.opens.length, 1); assert.equal(n.own.opens[0].url, 'https://x/a/1.mp4'); assert.equal(n.own.opens[0].at, 7); assert.equal(t.film.state.error, '') }
    for (const t of [one, two, three, four, five, six]) t.film.close()
    // One that is there already is used at once.
    const e = native(false), have = shop({ found: true }), eight = make({ native: e.call, mpv: have }); await sleep(200); e.own.ready = true; await sleep(2200); assert.equal(eight.film.state.engine, 'native'); eight.film.close()
    // Apple: once more under another name, and with that the next episodes right away. What still fails says so.
    const nine = make({ mend: u => '/m?' + u, visit() {}, copy() {} }); nine.v.forEach(x => { x.load = () => { x.error = null; if (x.src) setTimeout(() => { if (x.src.startsWith('/m?')) Object.assign(x, { readyState: 4, videoWidth: 1920, currentTime: 1, duration: 90 }), (x.l.loadeddata || []).forEach(f => f()); else { x.error = { code: 4, message: '' }; x.l.error.forEach(f => f()) } }, 20) } })
    await sleep(1400); assert.equal(nine.film.state.error, ''); assert.match(nine.v.find(x => x.videoWidth).src, /^\/m\?https:\/\/x\/a\/1\.mp4/); nine.press('next'); await sleep(500); assert.ok(nine.v.some(x => x.src === '/m?https://x/a/2.mp4')); nine.film.close()
    const ten = make({ mend: u => '/m?' + u, visit() {}, copy() {} }); await sleep(2600); assert.match(ten.film.state.error, /不能播放这种格式/); assert.match(ten.get('aid').textContent, /系统的解码器/); ten.film.close()
  })(),
])
console.log('film.js decides right')

// Another output device: the video is opened again only where the sound could not be taken from what plays.
{
  const v = [mk(), mk()], opened = [], told = [], sound = []; let lost = 0
  for (const x of v) { let src = ''; Object.assign(x, { readyState: 4, videoWidth: 1920, videoHeight: 1080, currentTime: 42, duration: 900, paused: true, buffered: { length: 0 }, pause() { x.paused = true }, play: async () => { x.paused = false }, removeAttribute() { src = '' } }); Object.defineProperty(x, 'src', { get: () => src, set: u => { src = u; opened.push(u); setTimeout(() => (x.l.loadeddata || []).forEach(f => f()), 20) } }) }
  globalThis.location = { origin: 'http://me' }; globalThis.lxSoundPost = () => () => {}; globalThis.lxSoundFrame = () => ({ set: to => told.push(to), starts: x => sound.push(x.src) })
  const box = mk(); box.q['.film-note'] = Object.assign(mk(), { children: [mk(), mk(), mk(), mk()] }); box.q['.film-pic'] = Object.assign(mk(), { querySelectorAll: () => v })
  const film = lxFilm(box, { send() {}, quiet() {}, own: u => 'http://me/own?' + u, lost: () => lost++ }), first = () => opened.filter(u => u.includes('/0.mp4')).length
  film.update({ items: items('a') }); await sleep(600); assert.equal(first(), 1); assert.match(opened[0], /^https:/)
  film.output('player'); await sleep(400); assert.equal(first(), 2); assert.match(opened.filter(u => u.includes('/0.mp4'))[1], /^http:\/\/me\/own\?.*#t=42/)
  film.output(''); await sleep(300); sound.length = 0; film.output('player'); await sleep(300)
  assert.equal(first(), 2, 'it plays on without a stop'); assert.deepEqual(told, ['post', '', 'post']); assert.ok(sound.length > 0 && sound.every(u => u.startsWith('http://me/'))); assert.equal(lost, 0)
  film.close()
  console.log('another device does not stop the video')
}

// Another quality is still opening when the device is chosen: it is that one whose sound has to come from the page's own address.
{
  const v = [mk(), mk()], opened = [], sound = []; let lost = 0, slow = 20
  for (const x of v) { let src = ''; Object.assign(x, { readyState: 4, videoWidth: 1920, videoHeight: 1080, currentTime: 0, duration: 900, paused: true, buffered: { length: 0 }, pause() { x.paused = true }, play: async () => { x.paused = false }, removeAttribute() { src = '' } }); Object.defineProperty(x, 'src', { get: () => src, set: u => { src = u; opened.push(u); setTimeout(() => { if (src === u) (x.l.loadeddata || []).forEach(f => f()) }, slow) } }) }
  globalThis.location = { origin: 'http://me' }; globalThis.lxSoundPost = () => () => {}; globalThis.lxSoundFrame = () => ({ set() {}, starts: x => sound.push(x.src) })
  const box = mk(); box.q['.film-note'] = Object.assign(mk(), { children: [mk(), mk(), mk(), mk()] }); box.q['.film-pic'] = Object.assign(mk(), { querySelectorAll: () => v })
  const film = lxFilm(box, { send() {}, quiet() {}, own: u => 'http://me/own?' + u, mend: u => 'http://me/mend?' + u, lost: () => lost++ })
  film.update({ items: [{ title: 'q', sources: [{ name: '720P', url: 'https://x/7.mp4' }, { name: '1080P', url: 'https://x/10.mp4' }] }], index: 0 }); await sleep(400)
  // The first one plays from the page's own address already, as Apple's decoder asked for it.
  const one = v.find(x => x.src); one.error = { code: 3, message: '' }; one.l.error.forEach(f => f()); await sleep(400); one.error = null; await sleep(400); assert.match(opened.at(-1), /^http:\/\/me\/mend\?.*7\.mp4/)
  slow = 600; const el = box.q['[data-f="source"]']; el.dataset.f = 'source'; el.tagName = 'SELECT'; el.blur = () => {}; el.value = '1080P'; for (const t of ['input', 'change']) box.l[t].forEach(run => run({ target: el }))
  await sleep(100); assert.equal(opened.at(-1), 'https://x/10.mp4'); film.output('player'); await sleep(1100)
  assert.match(opened.at(-1), /^http:\/\/me\/own\?.*10\.mp4/); assert.ok(sound.some(u => u.includes('10.mp4'))); assert.equal(lost, 0)
  film.close()
  console.log('a device chosen while another quality opens is used')
}

// Pieces of sound arrive in the order they were made, also when the rate changes, and only one rate goes at a time.
{
  const src = readFileSync(new URL('./crates/lx-shell-web/src/sound-out.js', import.meta.url), 'utf8'), from = src.indexOf('const lxSoundPost'), to = src.indexOf('// In the page around it')
  assert.ok(from >= 0 && to > from)
  const sent = [], usual = globalThis.fetch; let going = 0, most = 0; globalThis.lxSink = { id: 'player' }
  globalThis.fetch = async (url, o) => { most = Math.max(most, ++going); sent.push([+new URL(url, 'http://x').searchParams.get('rate'), o.body.size]); await sleep(30); going--; return { ok: true } }
  const post = new Function(src.slice(from, to) + ';return lxSoundPost')()(() => {})
  for (const [rate, size] of [[44100, 100], [44100, 104], [44100, 8], [48000, 200], [48000, 16], [44100, 24]]) post({ rate, from: 1, pcm: new ArrayBuffer(size) })
  await sleep(300); assert.deepEqual(sent, [[44100, 100], [44100, 112], [48000, 216], [44100, 24]]); assert.equal(most, 1)
  // Two that play at once do not wait for each other.
  sent.length = most = 0; for (const from of [1, 2]) post({ rate: 48000, from, pcm: new ArrayBuffer(8) }); await sleep(100); assert.deepEqual([sent.length, most], [2, 2])
  globalThis.fetch = usual
  console.log('the sound arrives in order')
}

// The example of a video engine: a new program is told the device again, and one that is not there is said.
{
  const programs = [], told = []; let engine
  const lx = { engine: e => engine = e, playing: p => told.push(p), program: () => { const p = { said: [], on: (n, f) => p[n] = f, send: m => p.said.push(m), stop() {} }; programs.push(p); return p } }
  new Function('lx', readFileSync(new URL('./crates/lx-kernel/src/video-engine-template.js', import.meta.url), 'utf8'))(lx)
  const load = device => engine.load({ url: 'u', position: 0, paused: false, volume: 50, speed: 1, device, window: 1, system: 'windows' })
  const asked = p => p.said.filter(m => m.request_id === 8).length, list = p => p.line(JSON.stringify({ request_id: 8, data: [{ name: 'wasapi/1', description: 'Boxes' }] })), last = p => p.said.at(-1).command.at(-1)
  load('Boxes'); load('Boxes'); assert.equal(asked(programs[0]), 1); list(programs[0]); assert.equal(last(programs[0]), 'wasapi/1')
  programs[0].exit(1, ''); engine.device('Phones'); load('Phones'); assert.equal(asked(programs[1]), 1)
  told.length = 0; list(programs[1]); assert.equal(last(programs[1]), 'auto'); assert.deepEqual(told, [{ deaf: true }])
  told.length = 0; engine.device(''); list(programs[1]); assert.deepEqual([last(programs[1]), told], ['auto', []])
  console.log('the example of a video engine asks for the device')
}
