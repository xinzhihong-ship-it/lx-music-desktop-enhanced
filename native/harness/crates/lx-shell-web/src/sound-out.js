// The sound of videos comes from the output device chosen in the player, where the web view can do that. `lxSink`
// knows the device by its name. Pages of plugins are closed off and browsers never let those choose a device, so
// they hand their sound to the page around them, which plays it there. The web views of Mac and Linux tell nobody
// which devices there are; in the window of the app the player itself plays it (`by = 'player'`). As long as the usual
// device is chosen none of this is in use, and the web view plays as always.
const lxSink = (() => {
  const users = new Set()
  let name = '', id = '', turn = 0
  // Browsers may add what kind it is, such as " (Bluetooth)".
  const find = async want => {
    for (let i = 0; i < 30; i++) {
      const all = (await navigator.mediaDevices.enumerateDevices()).filter(d => d.kind === 'audiooutput' && !/^(default|communications)$/.test(d.deviceId))
      const one = all.find(d => d.label === want) || all.find(d => d.label.startsWith(want + ' ('))
      if (one) return one.deviceId
      // Nameless ones: the permission is still on its way.
      if (all.some(d => d.label)) break
      await new Promise(r => setTimeout(r, 120))
    }
    return ''
  }
  const can = () => !!(navigator.mediaDevices && navigator.mediaDevices.enumerateDevices && 'setSinkId' in HTMLMediaElement.prototype)
  const look = async () => {
    const mine = ++turn, to = name && api.by === 'player' ? 'player' : name && can() ? await find(name).catch(() => '') : ''
    if (mine !== turn) return
    if (to !== id) { id = to; users.forEach(f => f(id)) }
    if (name && !to) api.lost(name)
  }
  let busy = Promise.resolve()
  const api = {
    by: '',
    lost() {},
    get id() { return id },
    get ready() { return busy },
    choose(want) { want = want || ''; if (want === name) return busy; name = want; return busy = look() },
    use(f) { users.add(f); if (id) f(id); return () => users.delete(f) },
    lose() { if (name) api.lost(name) },
  }
  if (navigator.mediaDevices && navigator.mediaDevices.addEventListener) navigator.mediaDevices.addEventListener('devicechange', () => { if (name && api.by !== 'player') busy = look() })
  return api
})()

// In the page of a plugin, before its own scripts. Written out as text. With `own` it is for videos of the page it
// runs in, which are told by hand, and nothing else there is touched.
function lxSoundFrame(own) {
  const Context = window.AudioContext, play = HTMLMediaElement.prototype.play
  if (!Context) return null
  const connect = AudioNode.prototype.connect, disconnect = AudioNode.prototype.disconnect, sourceOf = Context.prototype.createMediaElementSource
  const TAP = `registerProcessor('lx-tap',class extends AudioWorkletProcessor{
constructor(){super();this.to=null;this.b=null;this.n=0;this.port.onmessage=e=>{if(this.to)this.to.close();this.to=e.data;this.n=0}}
process([i],[o]){
if(!this.to){for(let c=0;c<o.length;c++){const s=i[c]||i[0];if(s)o[c].set(s)}return true}
const b=this.b||(this.b=new Float32Array(1024)),l=i[0],r=i[1]||l
if(l){b.set(l,this.n);b.set(r,512+this.n)}else{b.fill(0,this.n,this.n+128);b.fill(0,512+this.n,640+this.n)}
if((this.n+=128)===512){this.to.postMessage(b,[b.buffer]);this.b=null;this.n=0}
return true}})`
  // Where to: '' the usual device, 'port' to another worklet, 'post' in pieces to the player.
  let on = '', main = null, code = ''
  const gates = new Map(), taps = new WeakMap(), playing = new Set()
  const tell = own ? own.say : (what, move) => parent.postMessage({ lxSound: what }, '*', move ? [move] : [])
  // All that a context plays goes through one node, behind which it is sent on or not.
  const gateOf = ctx => {
    let g = gates.get(ctx)
    if (!g) {
      const taken = new Set([...gates.values()].map(g => g.number))
      let number = 1
      while (taken.has(number)) number++
      gates.set(ctx, g = { ctx, node: ctx.createGain(), tap: null, loading: null, sent: '', number })
      connect.call(g.node, ctx.destination)
      ctx.addEventListener('statechange', () => { if (ctx.state === 'closed') { if (gates.delete(ctx) && on) tell({ gone: g.number }) } else if (on && ctx.state === 'running') tell('wake') })
      if (on) wire(g)
    }
    return g
  }
  // WebKit loads no worklet into a page that is closed off. This one runs with the page, and is as good for pieces.
  const pieces = g => {
    const tap = g.ctx.createScriptProcessor(1024, 2, 2)
    tap.onaudioprocess = e => {
      const l = e.inputBuffer.getChannelData(0), r = e.inputBuffer.getChannelData(1), a = e.outputBuffer
      if (!g.sent) { a.getChannelData(0).set(l); a.getChannelData(1).set(r); return }
      const out = new Int16Array(l.length * 2)
      let some = 0
      for (let i = 0; i < l.length; i++) { some |= out[2 * i] = Math.max(-1, Math.min(1, l[i])) * 32767; some |= out[2 * i + 1] = Math.max(-1, Math.min(1, r[i])) * 32767 }
      if (some) tell({ rate: g.ctx.sampleRate, from: g.number, pcm: out.buffer }, out.buffer)
    }
    connect.call(tap, g.ctx.destination); disconnect.call(g.node); connect.call(g.node, tap)
    g.tap = tap
  }
  const wire = async g => {
    if (on === 'post') { if (!g.tap) pieces(g); g.sent = on; return }
    if (on && !g.tap) {
      // Rather nothing for a moment than from the wrong place.
      if (!g.loading) {
        disconnect.call(g.node)
        code = code || URL.createObjectURL(new Blob([TAP], { type: 'text/javascript' }))
        g.loading = g.ctx.audioWorklet.addModule(code).then(() => {
          g.tap = new AudioWorkletNode(g.ctx, 'lx-tap', { outputChannelCount: [2], channelCount: 2, channelCountMode: 'explicit' })
          connect.call(g.tap, g.ctx.destination); connect.call(g.node, g.tap)
        }).catch(() => { if (g.ctx.state === 'closed') return; connect.call(g.node, g.ctx.destination); tell('failed') })
      }
      await g.loading
    }
    if (!g.tap || g.sent === on || g.ctx.state === 'closed') return
    g.sent = on
    if (!g.tap.port) return
    if (on) { const c = new MessageChannel(); g.tap.port.postMessage(c.port1, [c.port1]); tell({ rate: g.ctx.sampleRate, from: g.number }, c.port2) } else g.tap.port.postMessage(null)
  }
  if (!own) {
  AudioNode.prototype.connect = function (to, ...more) {
    if (to instanceof AudioDestinationNode && to.context instanceof Context) { connect.call(this, gateOf(to.context).node, ...more); return to }
    return connect.call(this, to, ...more)
  }
  AudioNode.prototype.disconnect = function (to, ...more) {
    const g = to instanceof AudioDestinationNode && gates.get(to.context)
    return g ? disconnect.call(this, g.node, ...more) : to === undefined ? disconnect.call(this) : disconnect.call(this, to, ...more)
  }
  }
  // What was taken once sounds only through `main`, also when it goes to the usual device again.
  const wake = () => { if (main && playing.size) { main.resume().catch(() => {}); if (on) tell('wake') } }
  const take = el => {
    if (taps.has(el)) return
    main = main || new Context()
    try { const s = sourceOf.call(main, el); taps.set(el, s); connect.call(s, gateOf(main).node) } catch (e) { taps.set(el, null) }
  }
  // Another context wants what this one has taken already.
  if (!own) Context.prototype.createMediaElementSource = function (el) {
    const s = taps.get(el)
    if (!s) { taps.set(el, null); return sourceOf.call(this, el) }
    const out = main.createMediaStreamDestination()
    disconnect.call(s); connect.call(s, out); taps.set(el, null)
    return this.createMediaStreamSource(out.stream)
  }
  // WebKit hands on the sound of a media element only when that came from an address; of a `blob:` or `data:`, all that
  // a closed off page may play, comes silence, and an element once taken never sounds by itself again. So a short tone
  // of our own goes first, unheard. Until it is known, and where it stays quiet, the video sounds as always.
  let passes = null
  const tone = () => {
    const n = 4000, b = new DataView(new ArrayBuffer(44 + 2 * n)), text = (at, s) => { for (let i = 0; i < s.length; i++) b.setUint8(at + i, s.charCodeAt(i)) }
    text(0, 'RIFF'); b.setUint32(4, 36 + 2 * n, true); text(8, 'WAVEfmt '); b.setUint32(16, 16, true); b.setUint16(20, 1, true); b.setUint16(22, 1, true)
    b.setUint32(24, 8000, true); b.setUint32(28, 16000, true); b.setUint16(32, 2, true); b.setUint16(34, 16, true); text(36, 'data'); b.setUint32(40, 2 * n, true)
    for (let i = 0; i < n; i++) b.setInt16(44 + 2 * i, (i & 8 ? 1 : -1) * 8000, true)
    return new Blob([b.buffer], { type: 'audio/wav' })
  }
  const probe = () => {
    passes = 'asking'
    const ctx = new Context(), el = new Audio(), url = URL.createObjectURL(tone()), tap = ctx.createScriptProcessor(1024, 1, 1)
    let late = 0
    const end = is => {
      if (passes !== 'asking') return
      passes = is; clearTimeout(late); el.pause(); URL.revokeObjectURL(url); ctx.close().catch(() => {})
      if (on !== 'post') return
      if (is) playing.forEach(hear); else if (is === false) tell('unheard')
    }
    tap.onaudioprocess = e => { if (e.inputBuffer.getChannelData(0).some(x => x)) end(true) }
    el.src = url
    // Not begun for want of a click: the next video asks again.
    const quiet = () => end(ctx.state === 'running' ? false : null)
    el.onended = () => setTimeout(quiet, 200)
    late = setTimeout(quiet, 2500)
    connect.call(sourceOf.call(ctx, el), tap); connect.call(tap, ctx.destination)
    ctx.resume().catch(() => {})
    play.call(el).catch(() => end(null))
  }
  const starts = el => {
    if (!playing.has(el)) {
      playing.add(el)
      const louder = () => hear(el)
      const ends = () => {
        if (!el.paused && !el.ended && el.networkState) return
        playing.delete(el); el.removeEventListener('volumechange', louder); for (const n of ['pause', 'ended', 'emptied']) el.removeEventListener(n, ends)
        setTimeout(() => { if (main && !playing.size) main.suspend().catch(() => {}) }, 1500)
      }
      el.addEventListener('volumechange', louder); for (const n of ['pause', 'ended', 'emptied']) el.addEventListener(n, ends)
    }
    hear(el)
  }
  // One without sound may play without a click, which a context may not.
  const hear = el => {
    if (el.muted || !el.volume) return
    if (!on) { if (taps.get(el)) wake(); return }
    if (on === 'post' && !own && !taps.get(el) && passes !== true) { if (passes === null) probe(); return }
    take(el); wake()
  }
  const set = to => {
    if (on === to) return
    on = to
    if (on) { if (on === 'post' && passes === false && playing.size) tell('unheard'); playing.forEach(hear) }
    gates.forEach(wire); wake()
  }
  if (own) return { set, starts }
  HTMLMediaElement.prototype.play = function () { starts(this); return play.call(this) }
  document.addEventListener('play', e => { if (e.target instanceof HTMLMediaElement) starts(e.target) }, true)
  for (const n of ['pointerdown', 'keydown']) addEventListener(n, wake, true)
  addEventListener('message', e => {
    if (e.source !== parent || !e.data || typeof e.data !== 'object' || !('lxSound' in e.data)) return
    e.stopImmediatePropagation()
    set(e.data.lxSound === 'post' ? 'post' : e.data.lxSound ? 'port' : '')
  })
  tell('ready')
  return null
}

// Sends pieces to the player, one after the other: while one is on its way the next ones gather.
const lxSoundPost = lost => {
  const mark = Math.floor(Math.random() * 1e9) * 64, lines = new Map()
  return ({ rate, from, pcm }) => {
    if (!(pcm instanceof ArrayBuffer) || !(rate >= 8000 && rate <= 192000) || !(from >= 0 && from < 64)) return
    let line = lines.get(from)
    if (!line) lines.set(from, line = { wait: [], busy: false })
    line.wait.push({ rate, pcm })
    if (line.wait.length > 12) line.wait.splice(0, line.wait.length - 4)
    const next = async () => {
      if (line.busy || !line.wait.length) return
      line.busy = true
      // Only what has the same rate goes together, and nothing overtakes what came before.
      const { rate } = line.wait[0], other = line.wait.findIndex(p => p.rate !== rate)
      const some = line.wait.splice(0, other < 0 ? line.wait.length : other).map(p => p.pcm)
      try { const r = await fetch(`/api/loud?from=${mark + from}&rate=${rate}`, { method: 'POST', body: new Blob(some) }); if (!r.ok && lxSink.id) lost() } catch (e) {}
      line.busy = false; next()
    }
    next()
  }
}
// In the page around it: plays what comes from there.
const lxSoundHost = (view, lost) => {
  const OUT = `registerProcessor('lx-out',class extends AudioWorkletProcessor{
constructor(){super();this.q=[];this.have=0;this.at=0;this.run=false;this.off=0;this.dry=0;this.port.onmessage=e=>{e.data.onmessage=m=>{this.q.push(m.data);this.have+=512;if(this.have>sampleRate*.15)while(this.have>sampleRate*.04){this.q.shift();this.have-=512}}}}
process(x,[o]){
const want=sampleRate*.03,l=o[0],r=o[1]||l
if(!this.run){if(this.have<want){if(++this.dry===Math.ceil(sampleRate/64))this.port.postMessage('dry');return true}this.run=true}
this.dry=0
this.off+=((this.have-this.at-want)/want-this.off)*.01
const step=1+Math.max(-1,Math.min(1,this.off))*.003
for(let i=0;i<l.length;i++){
const h=this.q[0];if(!h){this.run=false;this.at=0;break}
const k=Math.floor(this.at),f=this.at-k,n=k<511?h:this.q[1]||h,m=k<511?k+1:n===h?k:0
l[i]=h[k]+(n[m]-h[k])*f;r[i]=h[512+k]+(n[512+m]-h[512+k])*f
this.at+=step;if(this.at>=512){this.at-=512;this.q.shift();this.have-=512}}
return true}})`
  const outs = new Set(), post = lxSoundPost(() => fails())
  let ready = false
  const tell = on => { if (ready && view.contentWindow) view.contentWindow.postMessage({ lxSound: on }, '*') }
  const close = () => { outs.forEach(o => { o.gone = true; o.ctx.close().catch(() => {}) }); outs.clear() }
  const fails = () => { tell(false); close(); lost() }
  const to = id => {
    if (!id) { tell(false); close(); return }
    if (id === 'player') { tell('post'); return }
    outs.forEach(o => o.ctx.setSinkId(id).catch(fails))
    tell(true)
  }
  const begin = async (rate, port, from) => {
    const o = { from, ctx: new AudioContext({ sampleRate: rate, latencyHint: 'interactive' }) }
    outs.add(o)
    try {
      await o.ctx.setSinkId(lxSink.id)
      const url = URL.createObjectURL(new Blob([OUT], { type: 'text/javascript' }))
      await o.ctx.audioWorklet.addModule(url); URL.revokeObjectURL(url)
      if (o.gone) return
      const node = new AudioWorkletNode(o.ctx, 'lx-out', { numberOfInputs: 0, outputChannelCount: [2] })
      node.port.onmessage = () => o.ctx.suspend().catch(() => {})
      node.connect(o.ctx.destination); node.port.postMessage(port, [port])
      o.ctx.resume().catch(() => {})
    } catch (e) { if (!o.gone) fails() }
  }
  const hear = e => {
    if (e.source !== view.contentWindow || !e.data || typeof e.data !== 'object' || !('lxSound' in e.data)) return
    e.stopImmediatePropagation()
    const what = e.data.lxSound
    if (what === 'ready') { ready = true; if (lxSink.id) tell(lxSink.id === 'player' ? 'post' : true) }
    else if (what === 'failed') fails()
    else if (what === 'unheard') lost()
    else if (what === 'wake') outs.forEach(o => { if (o.ctx.state !== 'running') o.ctx.resume().catch(() => {}) })
    else if (what && what.pcm) { if (lxSink.id === 'player') post(what) }
    else if (what && what.gone) outs.forEach(o => { if (o.from === what.gone) { o.gone = true; outs.delete(o); o.ctx.close().catch(() => {}) } })
    // With too many at a time all of them go to the usual device, rather than some nowhere.
    else if (what && what.rate >= 8000 && what.rate <= 384000 && e.ports[0]) { if (outs.size < 8) begin(what.rate, e.ports[0], what.from); else fails() }
  }
  addEventListener('message', hear)
  const end = lxSink.use(to)
  return () => { removeEventListener('message', hear); end(); close() }
}
// What goes wrong in it must not take the page of the plugin with it.
const lxSoundScript = () => `try{(${lxSoundFrame})()}catch(e){}`
