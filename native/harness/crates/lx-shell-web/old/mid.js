// What Safari before 16.4 does not have besides `old.js`, for iPhones and iPads that stay on iOS 15.
{
  // The height that is really there, bars of the browser taken off.
  const tall = () => document.documentElement.style.setProperty('--vh', innerHeight / 100 + 'px')
  addEventListener('resize', tall); tall()

  // Boxes over the page, since 15.4. They stand above everything, and what lies behind them takes no taps.
  if (!window.HTMLDialogElement) {
    let top = 1000, last = null
    const css = document.createElement('style'), all = HTMLElement.prototype
    css.textContent = 'dialog{display:none;position:fixed;top:0;right:0;bottom:0;left:0;margin:auto;color:var(--text-primary)}dialog[open]{display:block}dialog.pick[open]{height:auto;bottom:auto;margin:0 auto}.behind{position:fixed;top:0;right:0;bottom:0;left:0;background:rgba(0,0,0,.32)}.behind.none{background:none}.behind.sheet{background:rgba(0,0,0,.4)}'
    document.head.prepend(css)
    const is = el => el.localName === 'dialog'
    Object.defineProperty(all, 'showModal', { configurable: true, value() {
      if (!is(this) || this.hasAttribute('open')) return
      const behind = this.behind = document.createElement('div')
      behind.className = 'behind ' + (this.classList.contains('sheet') ? 'sheet' : this.classList.contains('menu') ? 'none' : '')
      behind.style.zIndex = ++top; this.style.zIndex = ++top
      // A tap beside the box is one on the box itself, as with the real ones.
      for (const kind of ['click', 'contextmenu']) behind.addEventListener(kind, e => { e.stopPropagation(); if (!this.dispatchEvent(new MouseEvent(kind, { bubbles: true, cancelable: true, clientX: e.clientX, clientY: e.clientY }))) e.preventDefault() })
      this.before(behind)
      this.came = document.activeElement
      this.returnValue = this.returnValue || ''
      this.setAttribute('open', '')
      // `fit-content` counts the padding twice there, so the middle is worked out here.
      if (this.classList.contains('pick')) {
        const middle = () => { this.style.top = Math.max(12, (innerHeight - (parseFloat(document.documentElement.style.getPropertyValue('--keys')) || 0) - this.offsetHeight) / 2) + 'px' }
        this.seen = new ResizeObserver(middle); this.seen.observe(this); middle()
        this.keys = new MutationObserver(middle); this.keys.observe(document.documentElement, { attributes: true, attributeFilter: ['style'] })
      }
      const first = this.querySelector('[autofocus]') || this.querySelector('input:not([type=hidden]),textarea,select')
      if (!first) this.tabIndex = -1, this.style.outline = 'none'
      ;(first || this).focus({ preventScroll: true })
    } })
    Object.defineProperty(all, 'close', { configurable: true, value(said) {
      if (!is(this) || !this.hasAttribute('open')) return
      if (said !== undefined) this.returnValue = String(said)
      this.removeAttribute('open'); this.behind?.remove(); this.behind = null; this.seen?.disconnect(); this.keys?.disconnect()
      if (this.came?.isConnected) this.came.focus?.({ preventScroll: true })
      setTimeout(() => this.dispatchEvent(new Event('close')))
    } })
    // `<form method="dialog">` closes its box with the value of the key that was pressed.
    addEventListener('click', e => { last = e.target.closest?.('button, input[type=submit]') }, true)
    addEventListener('submit', e => {
      const box = e.target.getAttribute('method') === 'dialog' && e.target.closest('dialog')
      if (!box) return
      e.preventDefault()
      const key = e.submitter || (last && last.form === e.target ? last : e.target.querySelector('button:not([type=button]), input[type=submit]'))
      last = null
      box.close(key ? key.value : undefined)
    })
    addEventListener('keydown', e => {
      const box = e.key === 'Escape' && !e.defaultPrevented && [...document.querySelectorAll('dialog[open]')].pop()
      if (box && box.dispatchEvent(new Event('cancel', { cancelable: true }))) box.close()
    })
  }
}
