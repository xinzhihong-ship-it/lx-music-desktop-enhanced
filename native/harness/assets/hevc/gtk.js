// The GTK application has no hardware compositor in some sessions. WebKitGTK
// can advertise HEVC while its pipeline never produces an image. In those
// sessions use the direct canvas decoder, leaving AVC and audio on MediaSource.
const lxGtkCanvas = typeof WebAssembly !== 'undefined' &&
  WebAssembly.validate(new Uint8Array([0,97,115,109,1,0,0,0,1,5,1,96,0,1,123,3,2,1,0,10,10,1,8,0,65,0,253,15,253,98,11]))

// Snapshot responses may carry a large, transient iframe reply. Avoid pulling
// the same reply concurrently and discarding every response on slow desktops.
if (lxGtkCanvas) {
  const read = load, command = sendCmd
  let tail = Promise.resolve(), pending
  const enqueue = fn => {
    const next = tail.then(fn, fn)
    tail = next.then(() => {}, () => {})
    return next
  }
  const player = () => document.querySelector('.own-frame iframe[data-gtk-video]')
  load = function(calm) {
    if (!player()) return read(calm)
    if (!pending) pending = enqueue(() => read(false)).finally(() => { pending = null })
    return pending
  }
  const jobs = new Map()
  sendCmd = function(p) {
    const view = player()
    if (!view || p.cmd !== 'ui') return command(p)
    const action = p.action
    const press = action.op === 'press' && action.run && action.run === view.act?.run
    if (!press && action.op !== 'look') return command(p)
    const msg = action.value
    // Only fold repeat polls and retransmissions. Never fold user controls.
    const key = !press ? JSON.stringify(action) :
      msg?.type === 'ping' || msg?.type === 'range' && msg.id ? JSON.stringify(msg) : null
    const prev = key && jobs.get(key)
    if (prev && prev.view === view) return prev.next
    const next = enqueue(() => {
      if (press) {
        if (!view.isConnected) return {ok:false}
        action.run = view.act.run
      }
      return command(p)
    }).finally(() => { if (key && jobs.get(key)?.next === next) jobs.delete(key) })
    if (key) jobs.set(key, {view, next})
    return next
  }
}
