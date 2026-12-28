// WebKit: draw the decoded picture directly. A simulator can accept the
// VideoEncoder configuration and then never produce its first encoded frame.
import { FMP4Demuxer, HEVCDecoder, extractParameterSetsFromInit, extractTfdt, toAnnexB } from '@hevcjs/core'
import wasmBinary from '@hevcjs/core/dist/wasm/hevc-decode.wasm'
self.HEVCDecoderModule = () => lxDecoderFactory({ instantiateWasm(imports, accept) {
  accept(new WebAssembly.Instance(new WebAssembly.Module(wasmBinary), imports))
} })

function picture(f, time) {
  const {width:w, height:h, chromaWidth:c, y, cb, cr} = f
  if (w*h > 4096*2160) throw Error('Picture too large')
  const rgba = new Uint8ClampedArray(w*h*4)
  const shift = f.bitDepth - 8
  for(let row=0, k=0; row<h; row++) {
    for(let x=0; x<w; x++, k++) {
      const j=(row>>1)*c+(x>>1)
      const a=298*((y[k]>>shift)-16)+128, u=(cb[j]>>shift)-128, v=(cr[j]>>shift)-128
      rgba[4*k]=(a+459*v)>>8
      rgba[4*k+1]=(a-55*u-136*v)>>8
      rgba[4*k+2]=(a+541*u)>>8
      rgba[4*k+3]=255
    }
  }
  return {w,h,time,rgba}
}

self.onmessage = ({ports:[port]}) => {
  if (!port) return
  self.onmessage=null
  let dec, demux, params, active, queue=[], retained=[], target=0, credits=3, scheduled=false
  const fail = e => { port.postMessage({error:String(e.message).slice(0,120)}); close() }
  function tick() {
    scheduled=false
    try {
      // One access unit per step. Keep bounded decoded frames and retain only
      // compressed samples while the player is paused or buffering.
      for (let n=0; n<8 && credits>0; n++) {
        if (!active) {
          if (!queue.length) return
          active={...queue.shift(),index:0,output:0,ready:[],flushed:false}
          dec.feed(params)
        }
        const a=active
        if (!a.ready.length) {
          if (a.index<a.samples.length) {
            dec.feed(toAnnexB(a.samples[a.index++].nalUnits))
            dec.takeSuppressedPictures()
            a.ready=dec.drain()
          } else if (!a.flushed) {
            a.flushed=true
            a.ready=dec.flush()
          } else { active=null; continue }
        }
        if (!a.ready.length) continue
        const frame=a.ready.shift()
        const time=a.times[a.output++]
        if (!Number.isFinite(time) || time < target-.12) continue
        const img=picture(frame,time)
        credits--
        port.postMessage(img,[img.rgba.buffer])
      }
      if (credits>0) schedule()
    } catch(e) { fail(e) }
  }
  function schedule() {
    if (!scheduled && credits>0 && (active || queue.length)) {
      scheduled=true
      setTimeout(tick,0)
    }
  }
  let busy=false
  port.onmessage=async ({data}) => {
    try {
      // Retain compressed pictures only for the same seek window as the audio.
      if (data && data.evict!==undefined) {
        retained=retained.filter(s=>s.end>data.evict)
        return
      }
      if (data && data.seek!==undefined) {
        target=Number(data.seek)||0
        const first=retained.findIndex(s=>s.end>target)
        if (first>=0) {
          queue=retained.slice(first)
          active=null
          dec.flush()
          credits=3
          schedule()
        } else credits=3
        port.postMessage({seeked:true})
        return
      }
      if (data && data.clock!==undefined) {
        target=Number(data.clock)||0
        credits=Math.min(3,credits+(data.ack?1:0))
        schedule()
        return
      }
      if (data && data.reset) {
        retained=[]; queue=[]; active=null; credits=3; target=0
        if (dec) dec.flush()
        port.postMessage({reset:true})
        return
      }
      if (busy || !(data instanceof Uint8Array) || data.length>16*1024*1024) throw Error('Invalid fragment')
      busy=true
      if (!dec) {
        demux=new FMP4Demuxer()
        await demux.parseInit(data)
        dec=await HEVCDecoder.create()
        params=toAnnexB(extractParameterSetsFromInit(data))
        if (!params.length || !demux.videoTrack?.timescale) throw Error('Missing hvcC')
      } else {
        const samples=demux.parseSegment(data)
        if (!samples.length || queue.length>=24) throw Error('Invalid video queue')
        const base=extractTfdt(data,samples[0].trackId)
        const offset=(base??samples[0].dts)-samples[0].dts
        const times=samples.map(s=>(s.pts+offset)/demux.videoTrack.timescale).sort((a,b)=>a-b)
        const end=times[times.length-1]+(samples[samples.length-1].duration||1)/demux.videoTrack.timescale
        const chunk={samples,times,end,size:data.length}
        if (retained.length>=96 || retained.reduce((n,s)=>n+s.size,data.length)>48*1024*1024) throw Error('Video window too large')
        retained.push(chunk)
        queue.push(chunk)
        schedule()
      }
      port.postMessage({done:true})
      busy=false
    } catch(e) { fail(e) }
  }
}
