// What web views before Chrome 105 do not have, for the page that make.mjs turns into older script and styles.
// What stands between `/*CAR*/` and `/*END*/` is left out for Safari before 16.4, which has `mid.js` besides.
{
  const add = (on, name, does) => { if (!(name in on)) Object.defineProperty(on, name, { value: does, writable: true, configurable: true }) }
  const at = function (n) { n = Math.trunc(n) || 0; return this[n < 0 ? this.length + n : n] }
  for (const kind of [Array, String, Uint8Array, Float32Array]) add(kind.prototype, 'at', at)
  add(Array.prototype, 'flat', function (deep = 1) { return this.reduce((all, x) => all.concat(Array.isArray(x) && deep > 1 ? x.flat(deep - 1) : x), []) })
  add(Array.prototype, 'flatMap', function (f, self) { return this.map(f, self).flat() })
  add(Object, 'fromEntries', list => { const out = {}; for (const [k, v] of list) out[k] = v; return out })
  add(Object, 'hasOwn', (o, k) => Object.prototype.hasOwnProperty.call(o, k))
  add(String.prototype, 'replaceAll', function (what, by) {
    return what instanceof RegExp ? this.replace(what, by) : typeof by === 'function' ? this.split(what).reduce((a, b) => a + by(what) + b) : this.split(what).join(by)
  })
  add(String.prototype, 'trimStart', function () { return this.replace(/^\s+/, '') })
  add(String.prototype, 'trimEnd', function () { return this.replace(/\s+$/, '') })
  add(String.prototype, 'matchAll', function* (what) { const r = new RegExp(what.source, what.flags); for (let m; (m = r.exec(this));) { yield m; if (!m[0]) r.lastIndex++ } })
  add(Promise.prototype, 'finally', function (f) { return this.then(v => Promise.resolve(f()).then(() => v), e => Promise.resolve(f()).then(() => { throw e })) })
  add(Promise, 'allSettled', list => Promise.all([...list].map(p => Promise.resolve(p).then(value => ({ status: 'fulfilled', value }), reason => ({ status: 'rejected', reason })))))
  // Before Chrome 61 only the window could be told where to scroll to.
  add(Element.prototype, 'scrollTo', function (to, y) { const at = typeof to === 'object' ? to : { left: to, top: y }; if (at.left !== undefined) this.scrollLeft = at.left; if (at.top !== undefined) this.scrollTop = at.top })
  // Files that were chosen, such as a source.
  for (const [name, how] of [['text', 'readAsText'], ['arrayBuffer', 'readAsArrayBuffer']]) add(Blob.prototype, name, function () { return new Promise((done, no) => { const r = new FileReader(); r.onload = () => done(r.result); r.onerror = () => no(r.error); r[how](this) }) })
  for (const [name, is] of [['ariaLabel', 'aria-label'], ['role', 'role']]) if (!(name in Element.prototype)) Object.defineProperty(Element.prototype, name, { get() { return this.getAttribute(is) }, set(v) { v === null ? this.removeAttribute(is) : this.setAttribute(is, v) }, configurable: true })
  add(window, 'queueMicrotask', f => { Promise.resolve().then(f) })
  add(window, 'globalThis', window)
  /*CAR*/
  // What the page asks its own server. Before Chrome 72 it did not say who it was, and an app or a page behind a
  // token was refused everything. And as this page tells no other site where it comes from, commands came from
  // `null` until Chrome 80, as if another site had sent them.
  const ask = window.fetch, own = what => new URL(what && what.url || what, location.href).origin === location.origin
  window.fetch = (what, how) => ask.call(window, what, own(what) ? Object.assign({ credentials: 'same-origin', referrerPolicy: 'origin' }, how) : how)
  navigator.sendBeacon = (what, body) => { fetch(what, { method: 'POST', body, keepalive: true }).catch(() => {}); return true }
  /*END*/
  add(Symbol, 'asyncIterator', Symbol('asyncIterator'))
  for (const kind of [Element, Document, DocumentFragment]) add(kind.prototype, 'replaceChildren', function (...all) { while (this.lastChild) this.removeChild(this.lastChild); this.append(...all) })
  add(Element.prototype, 'toggleAttribute', function (name, on = !this.hasAttribute(name)) { on ? this.setAttribute(name, '') : this.removeAttribute(name); return on })
  add(CanvasRenderingContext2D.prototype, 'roundRect', function (x, y, w, h, r = 0) {
    const [a, b = a, c = a, d = b] = [].concat(r).map(v => Math.min(v, w / 2, h / 2))
    this.moveTo(x + a, y); this.arcTo(x + w, y, x + w, y + h, b); this.arcTo(x + w, y + h, x, y + h, c); this.arcTo(x, y + h, x, y, d); this.arcTo(x, y, x + w, y, a); this.closePath()
  })
  if (!window.ResizeObserver) window.ResizeObserver = class {
    constructor(f) { this.f = f; this.all = new Map(); this.clock = 0 }
    observe(el) { this.all.set(el, ''); this.clock = this.clock || setInterval(() => this.look(), 250); this.look() }
    unobserve(el) { this.all.delete(el); if (!this.all.size) this.disconnect() }
    disconnect() { clearInterval(this.clock); this.clock = 0; this.all.clear() }
    look() {
      const now = []
      for (const [el, was] of this.all) { const w = el.clientWidth, h = el.clientHeight; if (was !== w + ',' + h) { this.all.set(el, w + ',' + h); now.push({ target: el, contentRect: { width: w, height: h } }) } }
      if (now.length) this.f(now, this)
    }
  }

  if (!navigator.clipboard) Object.defineProperty(navigator, 'clipboard', { value: { writeText: async text => {
    const box = document.createElement('textarea'); box.value = text; box.style.cssText = 'position:fixed;opacity:0'
    document.body.appendChild(box); box.select(); const done = document.execCommand('copy'); box.remove()
    if (!done) throw Error('copy')
  } } })

  // ---- Lengths and colours that the styles cannot work out themselves.
  const sums = /*SUMS*/[], marks = /*HAS*/[]
  const root = document.documentElement, sheet = document.createElement('style')
  root.appendChild(sheet)
  const pen = document.createElement('canvas').getContext('2d')
  const split = text => { const out = ['']; let deep = 0; for (const c of text) { if (c === ',' && !deep) { out.push(''); continue } deep += c === '(' ? 1 : c === ')' ? -1 : 0; out[out.length - 1] += c } return out.map(s => s.trim()) }
  const colour = text => {
    if (text === 'transparent') return [0, 0, 0, 0]
    pen.fillStyle = '#000'; pen.fillStyle = text
    const c = pen.fillStyle
    return c[0] === '#' ? [1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16)).concat(1) : c.match(/[\d.]+/g).map(Number)
  }
  /** `in srgb, A 20%, B` without any variables left in it. */
  const mix = text => {
    const [, a, b] = split(text), share = s => { const m = s.match(/\s([\d.]+)%$/); return [m ? s.slice(0, m.index) : s, m && m[1] / 100] }
    let [ca, pa] = share(a), [cb, pb] = share(b)
    if (pa === null) pa = pb === null ? .5 : 1 - pb
    if (pb === null) pb = 1 - pa
    ca = colour(ca); cb = colour(cb)
    const alpha = (ca[3] * pa + cb[3] * pb) / (pa + pb)
    const part = i => alpha ? Math.round((ca[i] * ca[3] * pa + cb[i] * cb[3] * pb) / (pa + pb) / alpha) : 0
    return `rgba(${part(0)},${part(1)},${part(2)},${+(alpha * Math.min(1, pa + pb)).toFixed(4)})`
  }
  const length = text => {
    const plain = text.replace(/calc\(/g, '(').replace(/(-?[\d.]+)(px|vw|vh)/g, (_, n, unit) => `(${unit === 'px' ? n : n * (unit === 'vw' ? innerWidth : innerHeight) / 100})`)
      .replace(/\bclamp\(/g, 'K(').replace(/\bmin\(/g, 'Math.min(').replace(/\bmax\(/g, 'Math.max(')
    if (/[^\d\s().,+*/K-]/.test(plain.replace(/Math\.(min|max)/g, ''))) return text
    return Function('K', `return ${plain}`)((lo, v, hi) => Math.max(lo, Math.min(v, hi))) + 'px'
  }
  const filled = (text, style, deep = 0) => {
    const at = text.indexOf('var('); if (at < 0 || deep > 20) return text
    let to = at + 4; for (let open = 1; open; to++) open += text[to] === '(' ? 1 : text[to] === ')' ? -1 : 0
    const [name, other = ''] = split(text.slice(at + 4, to - 1))
    return filled(text.slice(0, at) + (style.getPropertyValue(name).trim() || other) + text.slice(to), style, deep + 1)
  }
  const mixed = text => {
    for (let at; (at = text.lastIndexOf('color-mix(')) >= 0;) {
      let to = at + 10; for (let open = 1; open; to++) open += text[to] === '(' ? 1 : text[to] === ')' ? -1 : 0
      text = text.slice(0, at) + mix(text.slice(at + 10, to - 1)) + text.slice(to)
    }
    return text
  }
  let said = ''
  function work() {
    const style = getComputedStyle(root)
    const now = `:root{${sums.map((sum, i) => { const text = filled(sum, style); return `--o${i}:${text.startsWith('color-mix') ? mixed(text) : length(text)}` }).join(';')}}`
    if (now !== said) sheet.textContent = said = now
  }
  // The theme is put on the page with colours that are still to be mixed, and stops with two places.
  const put = CSSStyleDeclaration.prototype.setProperty
  CSSStyleDeclaration.prototype.setProperty = function (name, value, ...more) {
    if (typeof value === 'string' && value.includes('color-mix(')) value = mixed(filled(value, getComputedStyle(root))).replace(/(rgba\([^()]*\)) 0 0\)/g, '$1, $1)')
    return put.call(this, name, value, ...more)
  }
  addEventListener('resize', work)
  new MutationObserver(work).observe(root, { attributes: true, attributeFilter: ['style', 'class'] })
  work()

  /*CAR*/
  // ---- The frame around what has the focus is for keys, not for fingers.
  for (const [type, on] of [['pointerdown', true], ['mousedown', true], ['keydown', false]]) addEventListener(type, () => { if (root.classList.contains('touched') !== on) root.classList.toggle('touched', on) }, true)

  // ---- Sliders. Those of old take a short tap, and a finger that begins right on the knob; anything else is lost.
  let held = null
  const slide = (bar, t) => {
    const r = bar.getBoundingClientRect(), up = r.height > r.width, long = (up ? r.height : r.width) - 16, from = up ? r.bottom - 8 - t.clientY : t.clientX - r.left - 8
    const lo = +(bar.min || 0), hi = +(bar.max || 100), was = bar.value
    bar.value = lo + Math.max(0, Math.min(1, from / long)) * (hi - lo)
    if (bar.value !== was) bar.dispatchEvent(new Event('input', { bubbles: true }))
  }
  document.addEventListener('touchstart', e => {
    const bar = e.target, t = e.touches[0]
    if (held || e.touches.length > 1 || !bar.matches || !bar.matches('input[type=range]') || bar.disabled) return
    e.preventDefault()
    // In a page that scrolls, a finger on its way up or down did not mean the slider.
    held = { bar, x: t.clientX, y: t.clientY, was: bar.value, sure: !!bar.closest('.now') }
    if (held.sure) slide(bar, t)
  }, { capture: true, passive: false })
  document.addEventListener('touchmove', e => {
    if (!held) return
    const t = e.touches[0], r = held.bar.getBoundingClientRect(), x = Math.abs(t.clientX - held.x), y = Math.abs(t.clientY - held.y)
    if (!held.sure) { if (Math.max(x, y) < 8) return; if (r.height > r.width ? x > y : y > x) { held = null; return } held.sure = true }
    slide(held.bar, t)
  }, { capture: true, passive: true })
  document.addEventListener('touchend', e => {
    if (!held) return
    const { bar, was } = held; held = null
    slide(bar, e.changedTouches[0])
    if (bar.value !== was || bar.closest('.now')) bar.dispatchEvent(new Event('change', { bubbles: true }))
  }, true)
  document.addEventListener('touchcancel', () => { if (held) held.bar.value = held.was; held = null }, true)

  /*END*/
  // ---- `:has(…)`, and boxes that keep their shape.
  let due = 0
  function look() {
    due = 0
    marks.forEach(([box, what], i) => { for (const el of document.querySelectorAll(box)) { const on = what[0] === '+' ? !!el.nextElementSibling && el.nextElementSibling.matches(what.slice(2)) : !!el.querySelector(what); if (on !== el.classList.contains('has' + i)) el.classList.toggle('has' + i, on) } })
    /*CAR*/
    for (const el of document.querySelectorAll('.btn>svg,small,.link-btn>*,[data-g]>*,button>*,label>*,.nav-row>*')) {
      const words = n => n && n.nodeType === 3 && n.data.trim(), l = words(el.previousSibling), r = words(el.nextSibling)
      if (!l && !r && !el.classList.contains('tx-l') && !el.classList.contains('tx-r')) continue
      const flex = /flex/.test(getComputedStyle(el.parentNode).display)
      if (el.classList.contains('tx-l') !== !!(flex && l)) el.classList.toggle('tx-l', !!(flex && l))
      if (el.classList.contains('tx-r') !== !!(flex && r)) el.classList.toggle('tx-r', !!(flex && r))
    }
    for (const el of document.querySelectorAll('.fx-eq input,.fx-row input[type=range],.s-row input[type=range],.key-pop input[type=range]')) if (!el.classList.contains('drawn')) paintRange(el)
    for (const el of document.querySelectorAll('.lyr-film')) {
      const [w, h = 1] = getComputedStyle(el).getPropertyValue('--ratio').split('/'), tall = w > 0 ? Math.round(el.offsetWidth / w * h) + 'px' : ''
      if (el.style.height !== tall) el.style.height = tall
    }
    /*END*/
    /*MORE*/
  }
  const soon = () => { due = due || setTimeout(look, 60) }
  addEventListener('resize', soon)
  document.addEventListener('DOMContentLoaded', () => { new MutationObserver(all => { if (!all.every(m => m.type === 'childList' && !m.target.firstElementChild && [...m.addedNodes, ...m.removedNodes].every(n => n.nodeType === 3))) soon() }).observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['class'] }); look() })
}
