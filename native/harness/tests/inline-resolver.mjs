// Check cleanup with the same script prelude that runs in QuickJS. No connection is made here.
// A separate Rust test verifies that the portable client closes a real blocked socket.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
const source = readFileSync(new URL('../crates/lx-runtime/src/lx_source/prelude.js', import.meta.url), 'utf8')
const tick = () => new Promise(resolve => setImmediate(resolve))
for (const mode of ['failed', 'won', 'threw', 'stopped', 'replaced']) {
  const scope = {}, timers = new Set(), requests = new Set(), replies = [], events = []
  const host = (op, text) => {
    if (op === 1) timers.add(Number(text.split(':')[0]))
    if (op === 2) timers.delete(Number(text))
    if (op === 3) requests.add(JSON.parse(text).id)
    if (op === 4) requests.delete(Number(text))
    if (op === 5) events.push(JSON.parse(text))
    if (op === 14) replies.push(text)
  }
  const deliver = runInNewContext(source, scope)(host, JSON.stringify({ plugin: true, inlineVideo: true, id: 'tester' }))
  const ask = (session, cancel = false) => deliver('ask', JSON.stringify({ inline: { session, ref: mode, cancel } }))
  let closed = 0
  scope.lx.nativeVideo(async (ref, onCancel) => {
    const jobs = []
    onCancel(async () => {
      closed++
      jobs.forEach(cancel => cancel())
      throw Error('private-cleanup')
    })
    const work = () => new Promise((resolve, reject) => {
      jobs.push(scope.lx.request('https://media.example/', {}, err => {
        if (ref === 'won') resolve({ url: 'https://media.example/' })
        else reject(err)
      }))
    })
    const jobsPending = [work(), work()]
    if (ref === 'threw') throw Error('private-source')
    return ref === 'won' ? Promise.race(jobsPending) : Promise.all(jobsPending)
  })
  ask('first')
  await tick()
  if (mode !== 'threw') assert.deepEqual([requests.size, timers.size], [2, 2])
  if (mode === 'replaced') ask('second')
  else if (mode === 'stopped') ask('first', true)
  else if (mode !== 'threw') deliver('response', JSON.stringify({ id: [...requests][0], error: 'private-response' }))
  await tick()
  if (mode === 'replaced') {
    assert.deepEqual([requests.size, timers.size, closed], [2, 2, 1])
    ask('second', true)
  }
  assert.deepEqual([requests.size, timers.size], [0, 0], mode)
  ask('first', true)
  await tick()
  assert.equal(closed, mode === 'replaced' ? 2 : 1)
  assert.equal(JSON.stringify(events).includes('private-'), false)
  assert.deepEqual(replies, mode === 'won' ? ['first\nhttps://media.example/'] :
    mode === 'stopped' || mode === 'replaced' ? [] : ['first\n'])
}
// Host callbacks may receive an object whose error formatter itself throws.
for (const issue of [{ get message() { throw Error('private-getter') } }, { toString() { throw Error('private-coercion') } }]) {
  const scope = {}, events = []
  let timer, request
  const deliver = runInNewContext(source, scope)((op, text) => {
    if (op === 1) timer = text.split(':')[0]
    if (op === 3) request = JSON.parse(text).id
    if (op === 5) events.push(JSON.parse(text))
  }, JSON.stringify({ plugin: true, inlineVideo: true, id: 'tester' }))
  scope.lx.nativeVideo(() => {})
  scope.setTimeout(() => { throw issue }, 1)
  deliver('timer', timer)
  scope.lx.request('https://media.example/', {}, () => { throw issue })
  deliver('response', JSON.stringify({ id: request, error: 'private-response' }))
  assert.deepEqual(events.filter(e => e.kind === 'error').map(e => e.message), Array(2).fill('插件回调出错，已隐藏详情'))
  assert.equal(JSON.stringify(events).includes('private-'), false)
}
{
  const scope = {}, acknowledgements = [], callbacks = []
  const deliver = runInNewContext(source, scope)((op, text) => {
    if (op !== 5) return
    const {report} = JSON.parse(text)
    if (report?.quiet) acknowledgements.push(report)
  }, JSON.stringify({ plugin: true, id: 'engine' }))
  const order = (turn, op, quiet) => deliver('ask', JSON.stringify({engine: {turn, op, quiet, value: true}}))
  scope.lx.engine({load() {}, pause(on, confirm) { callbacks.push(confirm) }})
  order(27, 'load')
  order(27, 'pause', 100)
  order(27, 'stop')
  order(28, 'load')
  order(28, 'pause', 101)
  callbacks[0]()
  scope.lx.playing({paused: true})
  assert.deepEqual(acknowledgements, [])
  callbacks[1]()
  callbacks[1]()
  assert.deepEqual(acknowledgements, [{turn: 28, quiet: 101, paused: true}])
}
console.log('Inline resolver: cleanup, exception redaction and per-request engine confirmation passed')
