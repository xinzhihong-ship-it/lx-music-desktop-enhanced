// node assets/hevc/test.mjs
import assert from 'node:assert/strict'
import vm from 'node:vm'
import {readFileSync} from 'node:fs'
const bridge = readFileSync(new URL('bridge.js',import.meta.url),'utf8')
const events = new Map()
const addEventListener = (name,fn) => events.set(name, fn)
const removeEventListener = (name,fn) => { if(events.get(name)===fn) events.delete(name) }
const workers = []
let detach
class Worker {
  constructor(url) { assert.equal(url,'/lx-hevc.js'); workers.push(this) }
  terminate(){ this.done=true }
  postMessage(_,ports){ this.port=ports[0] }
}
class MutationObserver {
  constructor(callback){ detach=callback }
  observe(){}
  disconnect(){}
}
const page={Worker,MutationObserver,document:{body:{}},addEventListener,removeEventListener}
vm.runInNewContext(bridge,page)
const view = {contentWindow:{},isConnected:true}
const script = page.lxVideoHost(view)
const send = (source,id,ports) => events.get('message')({source, data:{lxHevc:id},ports})
send({},'1',[{}])
assert.equal(workers.length,0)
send(view.contentWindow,'1',[{}])
send(view.contentWindow,'2',[{}])
send(view.contentWindow,'1',[])
assert.equal(workers.length,2)
assert.ok(workers[0].done && !workers[1].done)
view.isConnected=false
detach()
assert.ok(workers[1].done && !events.has('message'))
const video = {dataset:{}}
const frame = {window:{MessageChannel,WebAssembly,VideoEncoder:class{}},document:{querySelector:()=>video},addEventListener,removeEventListener}
class MediaSource {
  static isTypeSupported(mime){ return mime.includes('avc1') }
  addSourceBuffer(mime){ return {mime} }
}
frame.window.MediaSource=MediaSource
vm.runInNewContext(script,frame)
events.get('DOMContentLoaded')()
assert.equal(video.dataset.lxHevc,'auto')
assert.equal(MediaSource.isTypeSupported('video/mp4; codecs="hvc1.1.6.L120.B0"'),false)
video.dataset.lxHevc='soft'
assert.equal(MediaSource.isTypeSupported('video/mp4; codecs="hev1.1.6.L120.B0"'),true)
assert.equal(MediaSource.isTypeSupported('video/webm'),false)
assert.equal(new MediaSource().addSourceBuffer('audio/mp4').mime,'audio/mp4')
console.log('OK: frame isolation, worker replacement, cleanup, opt-in, codec selection')
