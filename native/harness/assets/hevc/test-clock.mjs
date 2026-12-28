// WebView 61 cannot attach a blob:null MediaSource in a sandbox.
// Exercise both ends of the private audio clock without giving the frame a URL.
import assert from 'node:assert/strict'
import vm from 'node:vm'
import { once } from 'node:events'
import { readFileSync } from 'node:fs'
const read=name=>readFileSync(new URL(name,import.meta.url),'utf8')
const fire=(v,e)=>v.dispatchEvent(new Event(e))
let host, audio, ready, closed, created
class MS extends EventTarget {
  addSourceBuffer(mime){
    assert.equal(mime,'audio/mp4; codecs="mp4a.40.2"')
    const sb=new EventTarget()
    sb.appendBuffer=bytes=>{assert.deepEqual(Array.from(bytes),[7,8]);fire(sb,'updateend')}
    sb.remove=()=>fire(sb,'updateend')
    return sb
  }
}
class Audio extends EventTarget {
  constructor(){
    super()
    audio=this
    Object.assign(this,{paused:true,readyState:4,currentTime:0,buffered:{length:1,start:()=>0,end:()=>3}})
  }
  set src(value){assert.equal(value,'blob:local');fire(created,'sourceopen')}
  play(){this.paused=false;this.currentTime=1.25;fire(this,'playing');return Promise.resolve()}
  pause(){this.paused=true;fire(this,'pause')}
  load(){}
  removeAttribute(){}
}
const v=Object.assign(new EventTarget(),{dataset:{lxHevc:'soft'},volume:.8,muted:true,playbackRate:1.5})
const page={Audio,MediaSource:MS,setInterval,clearInterval,Uint8Array,URL:{
  createObjectURL(ms){created=ms;return 'blob:local'},revokeObjectURL(){closed=true}
}}
vm.runInNewContext(read('bridge.js')+'\n'+read('ios-frame.js'),page)
const ctx={
  HTMLMediaElement:Audio,MediaSource:MS,MessageChannel,Event,DOMException,Uint8Array,
  addEventListener(_,fn){ready=fn},
  document:{querySelector:()=>v,createDocumentFragment:()=>new EventTarget()},
  parent:{postMessage(d,_,[port]){assert.equal(d.lxMediaClock,true);host=page.lxAudioClock(port)}}
}
vm.runInNewContext('('+page.lxClockFrame.toString()+')()',ctx)
ready()
try{
  const ms=new MS()
  v.srcObject=ms
  await once(ms,'sourceopen')
  ms.duration=10
  const sb=ms.addSourceBuffer('audio/mp4')
  sb.appendBuffer(new Uint8Array([6,7,8]).subarray(1))
  await once(sb,'updateend')
  assert.equal(v.buffered.end(0),3)
  assert.equal(sb.updating,false)
  await v.play()
  assert.equal(audio.muted,true)
  assert.equal(audio.playbackRate,1.5)
  assert.equal(v.currentTime,1.25)
  v.pause()
  await once(v,'pause')
  v.srcObject=null
  await new Promise(r=>setTimeout(r,25))
  assert.equal(closed,true)
  assert.equal(ms.readyState,'closed')
  assert.equal(Object.hasOwn(v,'play'),false)
  console.log('OK: legacy WebView audio clock, AAC, settings, play/pause and cleanup')
}finally{if(host)host()}
