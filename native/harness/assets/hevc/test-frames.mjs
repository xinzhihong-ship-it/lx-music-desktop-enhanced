// Optional offline integration test. Generate our own three seconds of moving
// test bars. No media is downloaded, checked in or retained by the test.
import {execFileSync} from 'node:child_process'
import {readFileSync} from 'node:fs'
import {createHash} from 'node:crypto'
import assert from 'node:assert/strict'
import vm from 'node:vm'
const bytes=execFileSync(process.env.FFMPEG || 'ffmpeg',[
  '-loglevel','error','-f','lavfi','-i','testsrc2=size=160x96:rate=25','-frames:v','75','-an',
  '-c:v','libx265','-threads','1','-x265-params',
  'log-level=error:pools=none:frame-threads=1:keyint=25:min-keyint=25:open-gop=0:bframes=0',
  '-tag:v','hvc1','-movflags','+empty_moov+frag_keyframe+default_base_moof','-f','mp4','pipe:1'
])
const offsets=[0]
for(let p=0;p<bytes.length;){
  const size=bytes.readUInt32BE(p)
  assert.ok(size>=8)
  const type=bytes.toString('ascii',p+4,p+8)
  if(type==='moof' || type==='mfra')offsets.push(p)
  p+=size
}
assert.equal(offsets.length,5)
const self={
  WebAssembly,MessageChannel,Uint8Array,ArrayBuffer,Uint8ClampedArray,DataView,
  console,setTimeout,clearTimeout,performance,TextDecoder,TextEncoder,URL,atob,btoa,
  WorkerGlobalScope:class {},location:{href:'http://127.0.0.1/lx-hevc.js'},close(){}
}
self.self=self
vm.runInNewContext(readFileSync(new URL('ios-worker.min.js',import.meta.url),'utf8'),self)
const {port1:worker,port2:client}=new MessageChannel()
self.onmessage({ports:[worker]})
let completed=0, frames=0, replay=false, replayFrames=0
const hashes=new Set()
const timeout=setTimeout(()=>{throw Error('No frame progress')},12000)
client.onmessage=({data})=>{
  if(data.error)throw Error(data.error)
  if(data.done){
    if(++completed<4)send()
    return
  }
  if(data.seeked){replay=true;return}
  assert.equal(data.w,160)
  assert.equal(data.h,96)
  if(replay){
    assert.ok(Math.abs(data.time-(1+replayFrames/25))<.01)
    if (++replayFrames<3) return
    assert.equal(completed,4)
    assert.ok(hashes.size>=70)
    client.close()
    worker.close()
    clearTimeout(timeout)
    console.log('OK: 75 HEVC pictures, three fragments, pixel changes, cached replay 1.00–1.08s')
  } else {
    assert.ok(Math.abs(data.time-frames/25)<.01)
    hashes.add(createHash('sha256').update(data.rgba).digest('hex'))
    if(++frames===75){
      client.postMessage({evict:1})
      client.postMessage({seek:1})
    } else client.postMessage({clock:data.time,ack:true})
  }
}
function send(){
  client.postMessage(new Uint8Array(bytes.subarray(offsets[completed],offsets[completed+1])))
}
send()
