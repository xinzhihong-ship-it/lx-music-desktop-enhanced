// Exercise the iOS bridge without a native HEVC decoder or VideoEncoder.
import assert from 'node:assert/strict'
import vm from 'node:vm'
import { readFileSync } from 'node:fs'
const read=name=>readFileSync(new URL(name,import.meta.url),'utf8')
const page={}
vm.runInNewContext(read('bridge.js')+'\n'+read('ios-frame.js'),page)
const video=Object.assign(new EventTarget(),{
  dataset:{},currentTime:0,paused:true,after(node){this.canvas=node}
})
let port, onReady, draw, removed=false, pixels=0, released=false
class ManagedMediaSource extends EventTarget {
  static isTypeSupported(mime){return mime.includes('mp4a')}
  addSourceBuffer(mime){return {mime}}
}
const frame={
  window:{ManagedMediaSource,WebAssembly,MessageChannel},MessageChannel,Event,EventTarget,queueMicrotask,
  addEventListener(name,fn){if(name==='DOMContentLoaded')onReady=fn},
  removeEventListener(){},
  requestAnimationFrame(fn){draw=fn;return 1},cancelAnimationFrame(){draw=null},
  ImageData:class {constructor(bytes){this.bytes=bytes}},
  document:{createDocumentFragment:()=>new EventTarget(),querySelector:()=>video,createElement:()=>({
    dataset:{},style:{},setAttribute(){},remove(){removed=true},
    getContext:()=>({putImageData(img){pixels=img.bytes[0]}})
  })},
  parent:{postMessage(_,origin,ports){if(ports)port=ports[0];else released=true}}
}
vm.runInNewContext('('+page.lxDirectFrame.toString()+')()',frame)
onReady()
assert.equal(video.dataset.lxHevc,'auto')
const hevc='video/mp4; codecs="hvc1.1.6.L120.B0"'
assert.equal(ManagedMediaSource.isTypeSupported(hevc),false)
video.dataset.lxHevc='soft'
assert.equal(ManagedMediaSource.isTypeSupported(hevc),true)
const ms=new ManagedMediaSource()
ms.duration=178
assert.equal(ms.addSourceBuffer('audio/mp4').mime,'audio/mp4')
const sb=ms.addSourceBuffer(hevc)
const once=(obj,name)=>new Promise(resolve=>obj.addEventListener(name,resolve,{once:true}))
let done=once(sb,'updateend')
const receive=once(port,'message')
port.start()
const bytes=new Uint8Array([1,2,3,4])
sb.appendBuffer(bytes.subarray(1,3))
assert.deepEqual([...(await receive).data],[2,3])
assert.equal(bytes.length,4)
const picture=(time,n)=>port.postMessage({time,rgba:new Uint8ClampedArray([n,4,5,255]),w:1,h:1})
picture(0,10)
picture(.1,20)
port.postMessage({done:true})
await done
draw()
assert.equal(pixels,10)
video.currentTime=.11
video.paused=false
video.dispatchEvent(new Event('playing'))
draw()
assert.equal(pixels,20)
assert.equal(video.canvas.dataset.lxFrames,'2')
video.currentTime=0
video.dispatchEvent(new Event('seeking'))
picture(.15,30)
port.postMessage({seeked:true})
picture(0,40)
done=once(sb,'updateend')
port.postMessage({done:true})
await done
draw()
assert.equal(pixels,40)
done=once(sb,'updateend')
sb.remove(0,3)
await done
done=once(sb,'updateend')
sb.remove(0,178)
port.postMessage({reset:true})
await done
ms.dispatchEvent(new Event('sourceclose'))
assert.ok(removed && released)
port.close()
console.log('OK: iOS audio clock, direct frames, buffer updates, cleanup without VideoEncoder')
