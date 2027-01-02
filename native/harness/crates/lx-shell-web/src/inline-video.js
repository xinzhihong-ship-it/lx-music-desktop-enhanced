// One native picture under the web view. The plugin keeps its controls in the sandbox.
// These helpers run in both documents. Keep them self-contained for srcdoc.
function lxInlineSource(ref, options = {}) {
  if (typeof ref !== 'string' || !/^[a-zA-Z0-9._-]{1,128}$/.test(ref) || !options || typeof options !== 'object') return
  const { protected: locked = false, at = 0, paused = false, rate = 1, volume = 1, muted = false } = options
  if (Object.keys(options).some(k => !['protected', 'at', 'paused', 'rate', 'volume', 'muted'].includes(k))) return
  if (typeof locked !== 'boolean' || typeof paused !== 'boolean' || typeof muted !== 'boolean' ||
      !Number.isFinite(at) || at < 0 || at > 86400 || !Number.isFinite(rate) || rate < .5 || rate > 2 ||
      !Number.isFinite(volume) || volume < 0 || volume > 1) return
  return { ref, protected: locked, at, paused, rate, volume, muted }
}

function lxInlineBox(element, full) {
  const r = element.getBoundingClientRect(), style = getComputedStyle(element)
  let x = Math.max(0, r.left), y = Math.max(0, r.top), right = Math.min(innerWidth, r.right), bottom = Math.min(innerHeight, r.bottom)
  // Client rects already include scrolling. Clip to the inside of each scrollport, separately per axis.
  for (let p = element; p; p = p.parentElement) {
    const s = p === element ? style : getComputedStyle(p)
    if (s.display === 'none' || s.opacity === '0' || p === element && s.visibility !== 'visible') right = x
    if (p === element || full || p === document.documentElement || p === document.body) continue
    if (s.overflowX === 'visible' && s.overflowY === 'visible') continue
    const b = p.getBoundingClientRect(), sx = b.width / (p.offsetWidth || 1), sy = b.height / (p.offsetHeight || 1)
    const left = b.left + p.clientLeft * sx, top = b.top + p.clientTop * sy
    if (s.overflowX !== 'visible') { x = Math.max(x, left); right = Math.min(right, left + p.clientWidth * sx) }
    if (s.overflowY !== 'visible') { y = Math.max(y, top); bottom = Math.min(bottom, top + p.clientHeight * sy) }
  }
  const clip = right > x && bottom > y ? [x, y, right - x, bottom - y] : [0, 0, 0, 0]
  return { rect: [r.left, r.top, r.width, r.height], clip, viewport: [innerWidth, innerHeight] }
}

// No clock while the page is still. Coalesce resize, scrolling and DOM changes into a single measurement.
function lxInlineWatch(element, measure, removed) {
  let frame = 0, closed = false
  const schedule = () => {
    if (!frame && !closed) frame = requestAnimationFrame(() => { frame = 0; measure() })
  }
  const resize = new ResizeObserver(schedule)
  const changes = new MutationObserver(records => {
    if (!element.isConnected || removed && element !== document.querySelector('[data-lx-native-video]')) return removed ? removed() : measure()
    // Time labels and progress bars can change several times a second. ResizeObserver covers their container.
    if (removed && records.length && records.every(r => r.target !== element && element.contains(r.target))) return
    schedule()
  })
  for (let p = element; p; p = p.parentElement) {
    resize.observe(p)
    if (!removed) changes.observe(p, { attributes: true, attributeFilter: ['style', 'class', 'hidden'] })
  }
  if (removed) changes.observe(document.documentElement, { subtree: true, childList: true, attributes: true, attributeFilter: ['class', 'style', 'hidden', 'data-lx-native-video'] })
  else for (const e of document.querySelectorAll('.shell .topbar, .shell .tabs')) resize.observe(e)
  const events = [[window, 'scroll'], [window, 'resize'], [window, 'orientationchange'], [window, 'load'],
    [window, 'transitionend'], [window, 'animationend'], [window.visualViewport, 'resize'], [window.visualViewport, 'scroll']]
  for (const [target, name] of events) if (target) target.addEventListener(name, schedule, { capture: true, passive: true })
  return { schedule, close() {
    closed = true
    if (frame) cancelAnimationFrame(frame)
    resize.disconnect()
    changes.disconnect()
    for (const [target, name] of events) if (target) target.removeEventListener(name, schedule, true)
  } }
}

// Runs before plugin code. Only the first port from this exact srcdoc is accepted. No window message
// from the plugin can assert that a click happened, even on iOS without navigator.userActivation.
function lxInlineFrame(source, box, watch, allowed) {
  const { port1: port, port2 } = new MessageChannel()
  const send = port.postMessage.bind(port)
  const read = Function.call.bind(Object.getOwnPropertyDescriptor(MessageEvent.prototype, 'data').get)
  const phase = Function.call.bind(Object.getOwnPropertyDescriptor(Event.prototype, 'eventPhase').get)
  const pending = new Map(), states = new Set(), sizes = new Set()
  const Request = Promise, remember = pending.set.bind(pending)
  const subscribe = (set, f) => { set.add(f); return () => set.delete(f) }
  const publish = (set, value) => set.forEach(f => { try { f(value) } catch (_) {} })
  let ready, id = 0, turn = 0, ending, target, observer, last, click, full = false
  const capabilities = new Promise(resolve => { ready = resolve })
  const ask = (op, value, extra) => new Request(resolve => {
    remember(++id, resolve)
    send({ op, value, id, turn, extra })
  })
  const size = on => {
    if (full === on) return
    full = on
    document.documentElement.classList.toggle('lx-inline-full', on)
    target?.classList.toggle('lx-inline-target', on)
    observer?.schedule()
    publish(sizes, on)
  }
  const clear = () => {
    turn = 0
    observer?.close()
    observer = last = null
    size(false)
    target = null
  }
  const stop = () => {
    if (!turn) return Promise.resolve(false)
    ending = turn
    const answer = ask('stop')
    clear()
    return answer
  }
  const measure = () => {
    const value = box(target, full), text = JSON.stringify(value)
    if (text !== last) { last = text; send({ op: 'layout', turn, value }) }
  }
  const open = (ref, options) => {
    const value = source(ref, options)
    return capabilities.then(c => {
      if (!value || !c.available || value.protected && !c.protected) return false
      const el = document.querySelector('[data-lx-native-video]')
      if (!el) return false
      if (target && target !== el) stop()
      target = el
      if (!observer) observer = watch(target, measure, stop)
      const first = box(target, full)
      last = JSON.stringify(first)
      const next = turn = id + 1
      return ask('open', value, first).then(ok => { if (!ok && turn === next) clear(); return ok })
    })
  }
  const control = (op, value) => capabilities.then(() => turn && allowed(op, value) ? ask(op, value) : false)
  // The browser sets isTrusted. Check that the very same click is still dispatching, once per gesture.
  addEventListener('click', e => { click = e.isTrusted ? e : null }, true)
  addEventListener('keydown', e => { if (full && e.key === 'Escape') ask('fullscreen', false) })
  addEventListener('pagehide', stop)
  port.onmessage = event => {
    const m = read(event)
    if (m.capabilities) return ready(Object.freeze(m.capabilities))
    if (m.id) {
      const done = pending.get(m.id)
      pending.delete(m.id)
      if (done) done(m.ok)
      return
    }
    if (m.turn !== turn && !(m.closed && !turn && m.turn === ending)) return
    if (m.closed) clear()
    else if (typeof m.full === 'boolean') size(m.full)
    if (m.state) publish(states, m.state)
  }
  const css = document.createElement('style')
  css.textContent = 'html.lx-inline-full,html.lx-inline-full body{overflow:hidden!important}html.lx-inline-full .lx-inline-target{position:fixed!important;inset:0!important;box-sizing:border-box!important;width:100%!important;height:100%!important;max-width:none!important;max-height:none!important;margin:0!important;transform:none!important;z-index:2147483647!important}'
  document.head.append(css)
  window.lx.nativeVideo = {
    capabilities: () => capabilities, open, switch: open,
    play: () => control('play'), pause: () => control('pause'), stop: () => capabilities.then(stop),
    seek: seconds => control('seek', seconds), rate: value => control('rate', value),
    volume: value => control('volume', value), muted: value => control('muted', value),
    state: () => control('state'), onState: f => subscribe(states, f),
    get isFullscreen() { return full }, onFullscreen: f => subscribe(sizes, f),
    fullscreen(on) {
      if (!turn || typeof on !== 'boolean' || on && (!click?.isTrusted || !phase(click))) return Promise.resolve(false)
      click = null
      return ask('fullscreen', on)
    },
  }
  parent.postMessage({ lxInlineVideo: true }, '*', [port2])
  const mounted = () => {
    if (document.querySelector('[data-lx-native-video]')) send({ op: 'capabilities' })
    else ready({ available: false, protected: false, prefetch: false })
  }
  if (document.readyState === 'loading') addEventListener('DOMContentLoaded', mounted, { once: true })
  else mounted()
}

function lxInlineUnavailable() {
  const no = () => Promise.resolve(false), empty = () => () => {}
  window.lx.nativeVideo = {
    capabilities: () => Promise.resolve({ available: false, protected: false, prefetch: false }),
    open: no, switch: no, play: no, pause: no, stop: no, seek: no, rate: no, volume: no, muted: no,
    state: no, onState: empty, fullscreen: no, isFullscreen: false, onFullscreen: empty,
  }
}

// Map the iframe's content viewport, excluding borders and padding, to CSS pixels of the WKWebView.
function lxInlineLayout(view, inside, full) {
  const outside = lxInlineBox(view, full), s = getComputedStyle(view)
  const [left, top, width, height] = outside.rect
  const sx = width / (view.offsetWidth || 1), sy = height / (view.offsetHeight || 1)
  const pad = name => parseFloat(s[name]) || 0
  const x = left + sx * (view.clientLeft + pad('paddingLeft')), y = top + sy * (view.clientTop + pad('paddingTop'))
  const w = Math.max(0, sx * (view.clientWidth - pad('paddingLeft') - pad('paddingRight')))
  const h = Math.max(0, sy * (view.clientHeight - pad('paddingTop') - pad('paddingBottom')))
  const map = ([a, b, c, d]) => {
    const fx = w / (inside.viewport[0] || 1), fy = h / (inside.viewport[1] || 1)
    return [x + a * fx, y + b * fy, c * fx, d * fy]
  }
  const rect = map(inside.rect), [a, b, c, d] = map(inside.clip), [u, v, m, n] = outside.clip
  const vv = window.visualViewport, vx = vv?.offsetLeft || 0, vy = vv?.offsetTop || 0
  const root = getComputedStyle(document.documentElement)
  const safe = side => parseFloat(root.getPropertyValue('--safe-' + side)) || 0
  const l = Math.max(vx, x, a, u, rect[0], safe('left')), t = Math.max(vy, y, b, v, rect[1], safe('top'))
  const right = Math.min(x + w, a + c, u + m, rect[0] + rect[2], vx + (vv?.width || innerWidth), innerWidth - safe('right'))
  let bottom = Math.min(y + h, b + d, v + n, rect[1] + rect[3], vy + (vv?.height || innerHeight), innerHeight - safe('bottom'))
  if (!full) {
    // A phone's stage continues behind the floating transport and tabs.
    const stageTop = document.getElementById('stage').getBoundingClientRect().top
    for (const bar of document.querySelectorAll('.shell .topbar, .shell .tabs')) {
      const r = bar.getBoundingClientRect()
      if (r.height && r.width && r.top > stageTop && r.left < right && r.right > l) bottom = Math.min(bottom, r.top)
    }
  }
  const clip = right > l && bottom > t ? [l, t, right - l, bottom - t] : [0, 0, 0, 0]
  return { rect, clip, viewport: outside.viewport }
}

function lxInlineGeometry(g) {
  const numbers = (list, size) => Array.isArray(list) && list.length === size && list.every(n => Number.isFinite(n) && Math.abs(n) <= 1e7)
  return g && numbers(g.rect, 4) && numbers(g.clip, 4) && numbers(g.viewport, 2) &&
    g.rect[2] >= 0 && g.rect[3] >= 0 && g.clip[2] >= 0 && g.clip[3] >= 0 && g.viewport.every(n => n >= 0)
}

function lxInlineCommand(op, value) {
  if (['play', 'pause', 'state', 'stop'].includes(op)) return value === undefined
  if (op === 'muted') return typeof value === 'boolean'
  if (!Number.isFinite(value)) return false
  return op === 'seek' ? value >= 0 && value <= 86400 : op === 'rate' ? value >= .5 && value <= 2 : op === 'volume' && value >= 0 && value <= 1
}

// Only the host knows which page, which document and which native session this picture belongs to.
// Only the local WKWebView knows whether this screen is playing browser audio.
if (window.webkit?.messageHandlers?.lxInlineVideo) {
  window.lxInlineAudio = {
    prepare(session, ticket) {
      if (!session || session !== lxInlineSession) return null
      const p = snap.playback
      const sound = here.on && p?.playing && p.browser?.sound
      if (sound) {
        // The pending pause belongs to the song. Changing or closing the
        // picture does not revoke a pause already sent to the music thread.
        const intent = p.browser.intent || 0
        if (here.handoff?.sound !== sound || here.handoff.intent !== intent) here.handoff = { sound, intent, pending: new Set() }
        here.handoff.pending.add(ticket)
        here.handoff.cancelledAt = null
      }
      return here.on
    },
    settled(ticket, paused) {
      const h = here.handoff
      if (!h || !h.pending.delete(ticket)) return
      if (paused) h.confirmed = true
      if (h.pending.size) return
      // Even a cancelled handoff needs a fresh music snapshot. A successful
      // one stays protected until the player reports the pause or a new sound.
      if (!h.confirmed) h.cancelledAt = snap.playback
      load(true).catch(() => {})
    },
    quiet() {
      const p = snap.playback
      return speaker.paused && !(here.on && p?.playing && p.browser?.sound)
    },
  }
}
let lxInlinePlaying, lxInlineSession
function lxInlineHost(view, page, current, windowVideo) {
  const handler = window === window.top && window.webkit?.messageHandlers?.lxInlineVideo
  const root = document.documentElement
  let port, caps, session, turn, inside, observer, mask, last, full = false, disposed = false
  const valid = () => !disposed && view.isConnected && current()
  const post = async message => {
    try { return await handler.postMessage(message) } catch (_) { return false }
  }
  function resize() {
    if (!session) return
    if (!valid()) return dispose()
    const layout = lxInlineLayout(view, inside, full), text = JSON.stringify(layout)
    if (text === last) return
    last = text
    const [x, y, w, h] = layout.clip
    // A reverse winding cuts a hole in both still and moving backgrounds. Nothing overlays the controls.
    mask.sheet.cssRules[0].style.clipPath = w && h
      ? 'polygon(0 0,100% 0,100% 100%,0 100%,0 0,' + [[x,y],[x,y+h],[x+w,y+h],[x+w,y],[x,y]].map(([a,b]) => a+'px '+b+'px').join(',') + ')'
      : 'none'
    post({ op: 'layout', session, ...layout })
  }
  function fullscreen(on) {
    if (full === on) return true
    if (on) {
      if (document.hidden || document.fullscreenElement || navigator.userActivation && !navigator.userActivation.isActive) return false
      if (!lxInlineLayout(view, inside, false).clip[2]) return false
    }
    full = on
    root.classList.toggle('lx-inline-whole', on)
    view.classList.toggle('lx-inline-expanded', on)
    if (windowVideo) windowVideo.postMessage(on ? 'video-enter' : 'video-exit')
    port.postMessage({ turn, full })
    observer.schedule()
    return true
  }
  const back = () => fullscreen(false)
  const music = e => {
    if (session && e.isTrusted && e.target === speaker && !speaker.paused) post({ op: 'pause', session })
  }
  const escape = e => { if (full && e.key === 'Escape') back() }
  const state = e => {
    const d = e.detail
    if (!session || d?.session !== session || !['loading','playing','paused','ended','error','stopped'].includes(d.state)) return
    if (!valid()) return dispose()
    const value = { session, state: d.state }
    for (const k of ['position','duration','buffered','rate','volume']) if (Number.isFinite(d[k])) value[k] = d[k]
    for (const k of ['paused','muted']) if (typeof d[k] === 'boolean') value[k] = d[k]
    if (typeof d.error === 'string') value.error = d.error
    const closed = d.state === 'stopped' || d.state === 'error'
    port.postMessage({ turn, state: value, closed })
    if (closed) close(false)
  }
  function close(stop = true) {
    if (!session) return false
    const old = session, ended = turn
    session = null
    lxInlinePlaying = null
    lxInlineSession = null
    fullscreen(false)
    observer.close()
    mask.remove()
    observer = mask = inside = last = null
    root.classList.remove('lx-inline')
    removeEventListener('lx-inline-state', state)
    removeEventListener('lx-video-back', back)
    removeEventListener('play', music, true)
    removeEventListener('keydown', escape)
    if (!stop) return false
    // stop() tears down the picture immediately. Report the stop only once the native host confirms it.
    return post({ op: 'stop', session: old, value: null }).then(ok => {
      if (!disposed && turn === ended) port.postMessage({ turn, closed: true, state: ok === true ? { session: old, state: 'stopped' } : null })
      return ok === true
    })
  }
  function dispose() {
    disposed = true
    close()
    port?.close()
    removeEventListener('pagehide', dispose)
  }
  function open(m) {
    const v = m.value, ref = v?.ref
    if (!v || !lxInlineGeometry(m.extra)) return false
    const { ref: _, ...options } = v
    const input = lxInlineSource(ref, options)
    if (!input || !caps.available || input.protected && !caps.protected) return false
    const next = Array.from(crypto.getRandomValues(new Uint8Array(16)), n => n.toString(16).padStart(2, '0')).join('')
    if (lxInlinePlaying && lxInlinePlaying !== close) lxInlinePlaying()
    if (!session) {
      lxInlinePlaying = close
      mask = document.createElement('style')
      mask.textContent = '.lx-inline body::before, .lx-inline #motion {}'
      document.head.append(mask)
      root.classList.add('lx-inline')
      observer = lxInlineWatch(view, resize)
      addEventListener('lx-inline-state', state)
      addEventListener('lx-video-back', back)
      addEventListener('play', music, true)
      addEventListener('keydown', escape)
    }
    const previous = session
    session = lxInlineSession = next
    turn = m.turn
    inside = m.extra
    last = null
    // Fullscreen belongs to the page. A concurrent switch may have overtaken
    // the previous turn's enter or exit notification in the iframe.
    port.postMessage({ turn, full })
    // WebKit dispatches these messages in order. Stop the old session before attempting
    // a switch, even if the new open fails or its reply arrives after page teardown.
    if (previous) post({ op: 'stop', session: previous, value: null })
    const answer = post({ op: 'open', page, session, ...input })
    resize()
    return answer.then(ok => {
      if (session !== next) return false
      if (ok !== true) close()
      return ok === true
    })
  }
  function command(m) {
    if (!valid()) { dispose(); return false }
    const { op, value } = m
    if (op === 'open') return open(m)
    if (!session || m.turn !== turn) return false
    if (op === 'layout') {
      if (lxInlineGeometry(value)) { inside = value; observer.schedule() }
      return
    }
    if (op === 'fullscreen') return typeof value === 'boolean' && fullscreen(value)
    if (!lxInlineCommand(op, value)) return false
    if (op === 'stop') return close()
    const before = session
    return post({ op, session, value: value ?? null }).then(ok => session === before && ok === true)
  }
  function connect(e) {
    if (port || !valid() || e.source !== view.contentWindow || e.origin !== 'null' || !e.isTrusted || e.ports.length !== 1) return
    port = e.ports[0]
    addEventListener('pagehide', dispose)
    port.onmessage = async ({ data }) => {
      if (!data || disposed) return
      if (!caps && data.op === 'capabilities') {
        if (!valid()) return dispose()
        const c = await post({ op: 'capabilities', page })
        if (!valid()) return dispose()
        const available = c?.available === true
        caps = { available, protected: available && c.protected === true, prefetch: false }
        port.postMessage({ capabilities: caps })
        return
      }
      if (!caps) return
      const result = await command(data)
      if (data.id && !disposed) port.postMessage({ id: data.id, ok: result === true })
    }
  }
  const script = handler
    ? ';(' + lxInlineFrame + ')(' + lxInlineSource + ',' + lxInlineBox + ',' + lxInlineWatch + ',' + lxInlineCommand + ');'
    : ';(' + lxInlineUnavailable + ')();'
  return { script, connect, valid, dispose, refresh: () => observer?.schedule() }
}
