// The native car header used to intercept taps on the fullscreen button.
import assert from 'node:assert/strict'
import vm from 'node:vm'
import { readFileSync } from 'node:fs'
const src=readFileSync(new URL('../../crates/lx-shell-web/src/own.js',import.meta.url),'utf8')
const start=src.indexOf('const frame = (box, b) =>')
const end=src.indexOf("\n  addEventListener('message'",start)
assert(start>=0 && end>start)
function mount({car=true,video=true,bar=460,stageBottom=600,removed=false,top=139}={}) {
  const stage={scrollTop:0,clientHeight:stageBottom,getBoundingClientRect:()=>({top:0,bottom:stageBottom})}
  let frame, raf
  const box={
    style:{},closest:()=>stage,replaceChildren:el=>{frame=el},
    getBoundingClientRect(){return {bottom:top-stage.scrollTop+Math.min(parseInt(this.style.maxHeight)||440,440)}}
  }
  const env={
    document:{
      documentElement:{classList:{contains:x=>car&&x==='car'},style:{getPropertyValue:()=>''}},
      createElement:()=>({isConnected:!removed,setAttribute(){}}),
      querySelector:()=>({getBoundingClientRect:()=>({top:bar,height:140})})
    },
    lxVideoHost:()=>'',videoWindow:null,requestAnimationFrame:f=>{raf=f},
    box,block:{act:{},name:video?'<video data-lx-hevc>':'<div>test</div>'}
  }
  vm.runInNewContext(src.slice(start,end)+'\nframe(box,block)',env)
  if(raf)raf()
  return {stage,box,frame}
}
const {stage,box}=mount()
assert.equal(stage.scrollTop,123)
assert.equal(box.getBoundingClientRect().bottom,456)
assert.equal(mount({stageBottom:460}).stage.scrollTop,123)
assert.equal(mount({stageBottom:300,bar:300}).box.style.maxHeight,'292px')
for(const values of [{video:false},{car:false},{removed:true},{top:8}])
  assert.equal(mount(values).stage.scrollTop,0)
console.log('OK: car video controls clear the bottom bar, other pages keep their scroll')
