// Old Android WebViews can play MSE audio but cannot run the SIMD decoder.
// A single request carries one independent, video-only fMP4 fragment to the
// bundled library. A new player is not kept alive when the window is idle.
self.onmessage = ({ports:[port]}) => {
  if (!port) return
  self.onmessage=null
  let init,scale,w,h,retained=[],queue=[],generation=0,active,clock=0,credits=3,resume
  const fail=e=>{port.postMessage({error:String(e.message).slice(0,120)});close()}
  function box(a,begin,end,type) {
    const v=new DataView(a.buffer,a.byteOffset,a.byteLength)
    for(let p=begin;p+8<=end;) {
      const n=v.getUint32(p)
      if(n<8 || p+n>end) break
      if(String.fromCharCode(a[p+4],a[p+5],a[p+6],a[p+7])===type) return [p+8,p+n]
      p+=n
    }
    throw Error('Missing '+type)
  }
  function configure(a) {
    const v=new DataView(a.buffer,a.byteOffset,a.byteLength)
    const track=box(a,...box(a,0,a.length,'moov'),'trak')
    const mdhd=box(a,...box(a,...track,'mdia'),'mdhd')[0]
    scale=v.getUint32(mdhd+(a[mdhd]===1?20:12))
    const end=box(a,...track,'tkhd')[1]
    const width=v.getUint16(end-8),height=v.getUint16(end-4)
    if(!scale || !width || !height) throw Error('Bad video dimensions')
    // Cap the pixel traffic on old devices; let native mpv scale the frame.
    const ratio=Math.min(1,640/Math.max(width,height))
    w=2*Math.round(width*ratio/2); h=2*Math.round(height*ratio/2)
    init=a
  }
  function fragment(a) {
    const v=new DataView(a.buffer,a.byteOffset,a.byteLength)
    const traf=box(a,...box(a,0,a.length,'moof'),'traf')
    const t=box(a,...traf,'tfdt')[0], r=box(a,...traf,'trun')[0]
    let dts=a[t]===1?v.getUint32(t+4)*4294967296+v.getUint32(t+8):v.getUint32(t+4)
    const count=v.getUint32(r+4),times=[]
    if(!count || count>240 || (v.getUint32(r)&0xffffff)!==0xf01) throw Error('Unsupported video run')
    for(let i=0,p=r+12;i<count;i++,p+=16) {
      times.push((dts+v.getInt32(p+12))/scale)
      dts+=v.getUint32(p)
    }
    return {a,times:times.sort((a,b)=>a-b),end:dts/scale}
  }
  const signal=()=>{if(resume){resume();resume=null}}
  function reset() {
    generation++;credits=3
    if(active && active.reader){active.reader.cancel().catch(()=>{});active.reader=null}
    signal()
  }
  async function pump() {
    if(active || !queue.length || credits<=0) return
    const task={gen:generation}
    active=task
    try {
      const {a,times}=queue.shift()
      const bytes=new Uint8Array(init.length+a.length)
      bytes.set(init); bytes.set(a,init.length)
      const spec=w+'x'+h+'x'+times.length
      const win=location.hostname==='lx-view.invalid'
      const options={
        method:'POST',credentials:'same-origin',headers:{'X-LX-Video':'1'},body:bytes
      }
      let result
      for(let i=0;i<15;i++) {
        result=await fetch('/api/video/frames?'+spec,options)
        if(result.status!==409 || task.gen!==generation) break
        await new Promise(r=>setTimeout(r,60))
      }
      if(!result.ok) throw Error('Native video '+result.status+' '+(await result.text()).slice(0,64))
      const key=win?await result.text():''
      if(task.gen!==generation){if(win) await fetch('/api/video/drop?'+key);else await result.body.cancel(); return}
      const reader=task.reader=win?{
        async read(){
          while(task.gen===generation) {
            const part=await fetch('/api/video/pull?'+key)
            if(part.status===202){await new Promise(r=>setTimeout(r,8));continue}
            if(!part.ok) throw Error('Video read '+part.status)
            return {value:new Uint8Array(await part.arrayBuffer())}
          }
          return {done:true}
        },
        async cancel(){await fetch('/api/video/drop?'+key)}
      }:result.body.getReader()
      let chunk,offset=0
      for(const time of times) {
        if(credits<=0 && task.gen===generation) await new Promise(resolve=>{resume=resolve})
        if(task.gen!==generation) return
        const rgba=new Uint8ClampedArray(w*h*4)
        let pos=0
        while(pos<rgba.length) {
          if(!chunk || offset===chunk.length) {
            const part=await reader.read()
            if(part.done) throw Error('Native frame missing')
            chunk=part.value; offset=0
          }
          const n=Math.min(chunk.length-offset,rgba.length-pos)
          rgba.set(chunk.subarray(offset,offset+n),pos)
          pos+=n;offset+=n
        }
        if(task.gen!==generation) return
        if(time<clock-.12) continue
        credits--
        port.postMessage({rgba,w,h,time},[rgba.buffer])
      }
    } catch(e) { if(task.gen===generation){queue=[];fail(e)} }
    finally {
      if(task.reader) await task.reader.cancel().catch(()=>{})
      active=null
      pump()
    }
  }
  port.onmessage=({data})=>{
    try {
      if(data.evict!==undefined) {retained=retained.filter(s=>s.end>data.evict);return}
      if(data.clock!==undefined) {
        clock=data.clock
        if(data.ack) credits=Math.min(3,credits+1)
        signal()
      } else if(data.reset || data.seek!==undefined) {
        reset()
        clock=data.seek||0
        if(data.reset) retained=[]
        queue=retained.filter(s=>s.end>clock)
        port.postMessage(data.reset?{reset:true}:{seeked:true})
      } else {
        if(!(data instanceof Uint8Array)||data.length>8*1024*1024) throw Error('Bad video fragment')
        if(!init) configure(data)
        else {
          if(retained.length>=96 || retained.reduce((n,s)=>n+s.a.length,data.length)>48*1024*1024)throw Error('Buffer limit')
          const part=fragment(data)
          retained.push(part);queue.push(part)
        }
        port.postMessage({done:true})
      }
      pump()
    } catch(e){fail(e)}
  }
}
