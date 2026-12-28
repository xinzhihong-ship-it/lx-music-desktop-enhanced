import assert from 'node:assert/strict'
import vm from 'node:vm'
import { readFileSync } from 'node:fs'
const read = name => readFileSync(new URL(name, import.meta.url), 'utf8')
const frame = {
  isConnected:true, act:{run:'first'},
  setAttribute(k) { this[k] = true },
  contentWindow:{}
}
let current, receiver, workerURL, finish
const sent = [], reads = []
const shell = {
  WebAssembly,
  document:{querySelector: () => current, body:{}},
  MutationObserver:class {observe() {}},
  addEventListener(name, fn) {if(name === 'message') receiver = fn},
  Worker:class {constructor(url) {workerURL=url} postMessage() {}},
  load(calm) {reads.push(calm);return new Promise(resolve=> {finish=resolve})},
  sendCmd(p) {sent.push(p.action.run);return {ok:true}}
}
vm.runInNewContext([read('bridge.js'),read('ios-frame.js'),read('gtk.js')].join('\n'), shell)
const code = shell.lxVideoHost(frame)
assert.equal(frame['data-gtk-video'],true)
receiver({source:frame.contentWindow, data:{lxHevc:'1'}, ports:[{}]})
assert.equal(workerURL,'/lx-gtk-hevc.js')
let ready
const media = {dataset:{}}
class MS {
  static isTypeSupported(mime) {return mime.includes('avc1')}
  addSourceBuffer(mime) {return mime}
}
vm.runInNewContext(code, {
  window:{MediaSource:MS,MessageChannel,WebAssembly},
  addEventListener(k,fn) {if(k==='DOMContentLoaded') ready=fn},
  document:{querySelector:()=>media}
})
ready()
assert.equal(media.dataset.lxHevc,'soft')
assert(MS.isTypeSupported('video/mp4; codecs="hvc1"'))
assert.equal(new MS().addSourceBuffer('avc1'),'avc1')
current=frame
const fetch1=shell.load(true)
assert.equal(fetch1,shell.load(false))
await Promise.resolve()
const press=value=>shell.sendCmd({cmd:'ui',action:{op:'press',run:frame.act.run,value}})
const request = press({type:'range', id:'abc'})
assert.equal(request,press({type:'range', id:'abc'}))
const controls=[press({type:'next'}),press({type:'next'})]
frame.act.run='second'
finish()
await Promise.all([fetch1,request,...controls])
assert.deepEqual(reads,[false])
assert.deepEqual(sent,['second','second','second'])
const last=press({type:'ping'})
frame.isConnected=false
assert.equal((await last).ok,false)
assert.equal(sent.length,3)
console.log('OK: Linux GTK canvas, AVC passthrough, snapshot coalescing, iframe actions and removal')
