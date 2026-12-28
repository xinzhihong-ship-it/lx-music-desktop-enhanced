// iOS and older Android app views. Keep audio, playback, rate and seeking on ManagedMediaSource.
// The canvas never receives input. Native HEVC and AVC keep their normal buffers.
function lxDirectFrame(gtk = false) {
  const MS = window.MediaSource || window.ManagedMediaSource
  if (!MS || !window.MessageChannel || !window.WebAssembly) return
  const supported = MS.isTypeSupported.bind(MS)
  const video = () => document.querySelector('video[data-lx-hevc]')
  addEventListener('DOMContentLoaded', () => { if (video()) video().dataset.lxHevc = gtk ? 'soft' : 'auto' })
  const soft = mime => /hvc1|hev1/i.test(mime) && video()?.dataset.lxHevc === 'soft'
  const add = MS.prototype.addSourceBuffer
  MS.isTypeSupported = mime => soft(mime) || supported(mime)
  let count = 0, dispose
  MS.prototype.addSourceBuffer = function(mime) {
    if (!soft(mime)) return add.call(this,mime)
    dispose?.()
    const v=video(), sb=document.createDocumentFragment(), id=String(++count)
    const canvas=document.createElement('canvas')
    canvas.style.cssText='position:absolute;inset:0;width:100%;height:100%;object-fit:contain;pointer-events:none'
    canvas.setAttribute('aria-hidden','true')
    const ctx=canvas.getContext('2d',{alpha:false})
    if (!ctx) throw Error('Canvas unavailable')
    v.after(canvas)
    const {port1,port2}=new MessageChannel()
    let frames=[], painted=0, raf=0, closed=false, resetting=false, seeks=0
    const clock = ack => port1.postMessage({clock:v.currentTime,ack})
    const render = () => {
      raf=0
      let image
      while (frames.length && (frames[0].time <= v.currentTime+.02 || (!painted && v.currentTime===0))) {
        image=frames.shift()
        clock(true)
        if (!painted) break
      }
      if (image) {
        const {rgba,w,h}=image
        if (canvas.width!==w || canvas.height!==h) { canvas.width=w; canvas.height=h }
        ctx.putImageData(new ImageData(rgba,w,h),0,0)
        canvas.dataset.lxFrames=String(++painted)
        canvas.dataset.lxTime=String(image.time)
      }
      if (frames.length && !v.paused) raf=requestAnimationFrame(render)
    }
    const wake = () => { if (!closed && !raf && frames.length) raf=requestAnimationFrame(render) }
    const seek = () => {
      if (!painted && v.currentTime<.05) return
      frames=[]
      seeks++
      port1.postMessage({seek:v.currentTime})
    }
    const stop = () => {
      if (closed) return
      closed=true
      cancelAnimationFrame(raf)
      frames=[]
      canvas.remove()
      v.removeEventListener('playing',wake)
      v.removeEventListener('seeking',seek)
      removeEventListener('message', failed)
      parent.postMessage({lxHevc:id},'*')
      port1.close()
      if (dispose===stop) dispose=null
    }
    dispose=stop
    const reject = error => {
      console.warn('LX HEVC',error)
      stop()
      sb.dispatchEvent(new Event('error'))
      v.pause()
    }
    const failed = e => { if (e.source===parent && e.data?.lxHevcFailed===id) reject('Worker unavailable') }
    v.addEventListener('playing',wake)
    v.addEventListener('seeking',seek)
    addEventListener('message',failed)
    this.addEventListener('sourceclose', stop, {once:true})
    parent.postMessage({lxHevc:id},'*',[port2])
    const done = () => sb.dispatchEvent(new Event('updateend'))
    port1.onmessage = ({data}) => {
      if (closed) return
      if (data.error) return reject(data.error)
      if (data.seeked) { seeks--; return }
      if (data.reset) { resetting=false; done(); return }
      if (data.done) return done()
      if (!resetting && !seeks) { frames.push(data); wake() }
    }
    sb.appendBuffer = bytes => {
      if (closed) throw Error('Video worker closed')
      const copy=new Uint8Array(bytes.buffer || bytes,bytes.byteOffset||0,bytes.byteLength).slice()
      port1.postMessage(copy,[copy.buffer])
    }
    const later = fn => Promise.resolve().then(fn)
    sb.remove = (start,end) => {
      if (closed) return later(done)
      if (end < this.duration-.01) {
        port1.postMessage({evict:end})
        return later(done)
      }
      resetting=true
      frames=[]
      port1.postMessage({reset:true})
    }
    return sb
  }
}

// WebView 61 rejects blob:null MediaSource URLs. Only the AAC track crosses
// this private channel. The sandbox cannot select a URL, MIME or host method.
function lxAudioClock(port) {
  const audio = new Audio(), ms = new MediaSource()
  const url = URL.createObjectURL(ms)
  let sb, tick, closed = false
  function close() {
    if (closed) return
    closed = true
    clearInterval(tick)
    port.close()
    audio.pause()
    audio.removeAttribute('src')
    audio.load()
    URL.revokeObjectURL(url)
  }
  function emit(type) {
    if (closed) return
    const ranges = []
    for (let i=0; i<audio.buffered.length; i++)
      ranges.push([audio.buffered.start(i),audio.buffered.end(i)])
    port.postMessage({type,ranges,t:audio.currentTime,paused:audio.paused,
      ended:audio.ended,readyState:audio.readyState,seeking:audio.seeking})
  }
  function fail() { emit('error'); close() }
  for(const event of ['playing','pause','waiting','ended','seeking','seeked','canplay',
    'timeupdate','durationchange','loadeddata','loadedmetadata','play','stalled'])
    audio.addEventListener(event,()=>{
      if(event==='playing' && !tick) tick=setInterval(()=>emit('tick'),40)
      if(event==='pause'||event==='ended'){ clearInterval(tick); tick=null }
      emit(event)
    })
  audio.onerror=fail
  ms.addEventListener('sourceopen',()=>emit('sourceopen'),{once:true})
  port.onmessage=({data:d})=>{
    if(closed) return
    try {
      switch(d.op) {
        case 'close': return close()
        case 'open':
          if(sb) return fail()
          sb=ms.addSourceBuffer('audio/mp4; codecs="mp4a.40.2"')
          sb.addEventListener('updateend',()=>emit('updateend'))
          sb.addEventListener('error',fail)
          break
        case 'append':
          if(!(d.bytes instanceof Uint8Array) || d.bytes.length>2097152) return fail()
          sb.appendBuffer(d.bytes)
          break
        case 'remove': sb.remove(d.from,d.to); break
        case 'end': ms.endOfStream(); break
        case 'duration': ms.duration=d.value; break
        case 'seek': audio.currentTime=d.value; break
        case 'settings':
          audio.muted=d.muted
          audio.volume=d.volume
          audio.playbackRate=d.rate
          break
        case 'play':
          audio.play().then(()=>emit('ok'),()=>emit('blocked'))
          break
        case 'pause': audio.pause(); break
      }
    } catch (_) { fail() }
  }
  audio.src=url
  return close
}

// Serialized with the frame adapter. Retain the real video element and
// its native playback path until the player selects software HEVC.
function lxClockFrame() {
  addEventListener('DOMContentLoaded',()=>{
    const v=document.querySelector('video[data-lx-hevc]')
    if(!v) return
    const native=Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype,'srcObject')
    let attached, dispose
    Object.defineProperty(v,'srcObject',{
      configurable:true,
      get(){return attached || (native && native.get.call(v)) || null},
      set(ms) {
        if(dispose) dispose()
        if(!ms || !(ms instanceof MediaSource) || v.dataset.lxHevc!=='soft') {
          if(native) native.set.call(v,ms)
          else if(ms) throw Error('Unsupported media object')
          return
        }
        attached=ms
        const {port1:port,port2}=new MessageChannel()
        const send=(op,params)=>port.postMessage(Object.assign({op},params))
        const settings=()=>send('settings',{muted:v.muted,volume:v.volume,rate:v.playbackRate})
        const props=['paused','ended','readyState','seeking']
        const sb=document.createDocumentFragment(), plays=[]
        let state={paused:true,ended:false,readyState:0,seeking:false,t:0,ranges:[]}
        let duration=NaN, status='closed'
        const event=(el,type)=>el.dispatchEvent(new Event(type))
        const set=(el,name,get,write)=>Object.defineProperty(el,name,{configurable:true,get,set:write})
        const ranges=()=>({length:state.ranges.length,start:i=>state.ranges[i][0],end:i=>state.ranges[i][1]})
        for(const key of props) set(v,key,()=>state[key])
        set(v,'buffered',ranges)
        set(v,'duration',()=>duration)
        set(v,'currentTime',()=>state.t,value=>{state.t=value;send('seek',{value})})
        v.play=()=>new Promise((resolve,reject)=>{plays.push({resolve,reject});settings();send('play')})
        v.pause=()=>send('pause')
        v.addEventListener('volumechange',settings)
        v.addEventListener('ratechange',settings)
        set(ms,'duration',()=>duration,value=>{duration=value;send('duration',{value})})
        set(ms,'readyState',()=>status)
        ms.endOfStream=()=>{status='ended';send('end')}
        const add=ms.addSourceBuffer.bind(ms)
        ms.addSourceBuffer=mime=>{
          if(!/^audio\/mp4/i.test(mime)) return add(mime)
          send('open')
          return sb
        }
        set(sb,'buffered',ranges)
        sb.appendBuffer=data=>{
          sb.updating=true
          const bytes=new Uint8Array(data.buffer||data,data.byteOffset||0,data.byteLength).slice()
          port.postMessage({op:'append',bytes},[bytes.buffer])
        }
        sb.remove=(from,to)=>{sb.updating=true;send('remove',{from,to})}
        dispose=()=>{
          send('close')
          port.close()
          v.removeEventListener('volumechange',settings)
          v.removeEventListener('ratechange',settings)
          for(const k of props.concat(['play','pause','buffered','currentTime','duration'])) delete v[k]
          for(const p of plays) p.reject(new DOMException('Closed','AbortError'))
          dispose=attached=null
          status='closed'
          event(ms,'sourceclose')
        }
        port.onmessage=({data})=>{
          if(attached!==ms)return
          state=data
          switch(data.type) {
            case 'sourceopen': status='open';return event(ms,'sourceopen')
            case 'updateend': sb.updating=false;return event(sb,'updateend')
            case 'error':
              for(const p of plays.splice(0))p.reject(Error('Audio failed'))
              event(sb,'error');return event(v,'error')
            case 'tick': return
            case 'ok': if(plays.length)plays.shift().resolve();return
            case 'blocked': if(plays.length)plays.shift().reject(new DOMException('Play','NotAllowedError'));return
            default: event(v,data.type)
          }
        }
        parent.postMessage({lxMediaClock:true},'*',[port2])
        settings()
      }
    })
  })
}
