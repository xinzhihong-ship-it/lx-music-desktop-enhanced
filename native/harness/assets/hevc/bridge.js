// One opt-in video per sandbox. Only a port crosses the boundary, never a URL or code.
function lxVideoHost(view) {
  const gtk = typeof lxGtkCanvas !== 'undefined' && lxGtkCanvas
  if (gtk) view.setAttribute('data-gtk-video', '')
  const direct = typeof lxDirectFrame === 'function' && (typeof lxBundledMpv !== 'undefined' && lxBundledMpv ||
    typeof navigator !== 'undefined' && / LXMPV\/1\b/.test(navigator.userAgent) && !window.VideoEncoder)
  const oldAudio = direct && typeof navigator !== 'undefined' && / LXMPV\/1\b/.test(navigator.userAgent)
    && /Chrome\/[56]\d\./.test(navigator.userAgent)
  let worker, current, closeAudio
  function end() {
    if (worker) worker.terminate()
    worker = current = null
  }
  const listen = e => {
    if (!view.isConnected) { if(closeAudio)closeAudio(); end(); removeEventListener('message', listen); return }
    if (e.source !== view.contentWindow || !e.data) return
    if (oldAudio && e.data.lxMediaClock === true && e.ports.length === 1) {
      if(closeAudio) closeAudio()
      closeAudio = lxAudioClock(e.ports[0])
      return
    }
    if (typeof e.data.lxHevc !== 'string') return
    const id = e.data.lxHevc
    if (!e.ports.length) { if (id === current) end(); return }
    end()
    const port = e.ports[0]
    try {
      worker = new Worker(gtk ? '/lx-gtk-hevc.js' : direct ? '/lx-mpv.js' : '/lx-hevc.js')
      current = id
      worker.onerror = () => { view.contentWindow?.postMessage({lxHevcFailed:id}, '*'); end() }
      worker.postMessage(null, [port])

    } catch (_) { port.postMessage({error:'Video worker unavailable'}); end() }
  }
  // The iframe is appended by the caller in the same task.
  const watch = new MutationObserver(() => {
    if (!view.isConnected) {
      watch.disconnect()
      if(closeAudio)closeAudio()
      removeEventListener('message', listen)
      end()
    }
  })
  watch.observe(document.body, {childList:true, subtree:true})
  addEventListener('message', listen)
  const clock = oldAudio ? '(' + lxClockFrame.toString() + ')();' : ''
  if (gtk) return '(' + lxDirectFrame.toString() + ')(true);'
  return clock + '(' + (direct ? lxDirectFrame : lxVideoFrame).toString() + ')();'
}

// Serialized into srcdoc; no closure, same-origin access or extra sandbox permissions.
function lxVideoFrame() {
  const MS = window.MediaSource || window.ManagedMediaSource
  if (!MS || !window.MessageChannel || !window.WebAssembly || !window.VideoEncoder) return
  const supported = MS.isTypeSupported.bind(MS)
  const avc = 'video/mp4; codecs="avc1.42E028"'
  if (!supported(avc)) return
  const video = () => document.querySelector('video[data-lx-hevc]')
  addEventListener('DOMContentLoaded', () => { if (video()) video().dataset.lxHevc = 'auto' })
  const soft = mime => /hvc1|hev1/i.test(mime) && video() && video().dataset.lxHevc === 'soft'
  const add = MS.prototype.addSourceBuffer
  MS.isTypeSupported = mime => soft(mime) || supported(mime)
  let count = 0
  MS.prototype.addSourceBuffer = function(mime) {
    if (!soft(mime)) return add.call(this, mime)
    const sb = add.call(this, avc)
    const id = String(++count)
    const {port1,port2} = new MessageChannel()
    const append = sb.appendBuffer.bind(sb)
    const stop = () => {
      removeEventListener('message', failed)
      parent.postMessage({lxHevc:id}, '*')
      port1.close()
    }
    const reject = error => {
      console.warn('LX HEVC',error)
      stop()
      sb.dispatchEvent(new Event('error'))
    }
    const failed = e => { if (e.source === parent && e.data && e.data.lxHevcFailed === id) reject('Worker unavailable') }
    addEventListener('message', failed)
    this.addEventListener('sourceclose', stop, {once:true})
    parent.postMessage({lxHevc:id}, '*', [port2])
    port1.onmessage = ({data}) => {
      try {
        if (!data) return sb.dispatchEvent(new Event('updateend'))
        if (data.error) return reject(data.error)
        if (data.init) {
          const bytes = new Uint8Array(data.init.length + data.segment.length)
          bytes.set(data.init)
          bytes.set(data.segment, data.init.length)
          append(bytes)
        } else append(data.segment)
      } catch (e) { reject(e.message) }
    }
    sb.appendBuffer = bytes => {
      const copy = new Uint8Array(bytes.buffer || bytes, bytes.byteOffset || 0, bytes.byteLength).slice()
      port1.postMessage(copy, [copy.buffer])
    }
    return sb
  }
}
