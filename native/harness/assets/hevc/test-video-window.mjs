// Drive the host's fullscreen transitions, including native callbacks arriving late.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import vm from 'node:vm'
const src = readFileSync(new URL('../../crates/lx-shell-web/src/own.js', import.meta.url), 'utf8')
const start = src.indexOf('const iosVideo =')
const end = src.indexOf('const frame =', start)
assert(start > 0 && end > start)
function host(ios, whole = false) {
  const commands = [], states = [], events = {}, classes = new Set()
  const handler = {postMessage: m => commands.push(m)}
  const view = {
    isConnected: true,
    contentWindow: {postMessage: m => states.push(m.lxWindowFullscreen)},
    classList: {add: c => classes.add(c), remove: (...args) => args.forEach(c => classes.delete(c))},
    getBoundingClientRect: () => ({width: 330, height: 240, top: 15, bottom: 255})
  }
  const activation = {isActive: false}
  let change
  const env = {
    view, macWindow: ios ? null : handler, innerHeight: 600,
    window: {webkit: {messageHandlers: ios ? {lxVideoWindow: handler} : {}}},
    document: {hasFocus: () => true, documentElement: {classList: {contains: c => whole && c === 'whole'}}},
    navigator: {userActivation: activation},
    MutationObserver: class {
      constructor(cb) { change = cb }
      observe() {}
      disconnect() {}
    },
    addEventListener: (name, fn) => { events[name] = fn }
  }
  vm.runInNewContext(src.slice(start, end), env)
  env.enterVideo(view)
  assert.equal(commands.length, 0)
  assert.equal(classes.size, 0)
  activation.isActive = true
  env.enterVideo(view)
  assert(classes.has(ios ? 'ios-video' : 'window-video'))
  return { commands, states, classes, exit: env.exitVideo,
    back: () => events['lx-video-back'](),
    ack: detail => events['lx-window-fullscreen']({detail}),
    remove() {view.isConnected = false; change()} }
}
for (const ios of [true, false]) {
  const normal = host(ios)
  normal.ack(true)
  if (ios) normal.back()
  else normal.exit()
  normal.ack(false)
  assert.deepEqual(normal.commands, ['video-enter', 'video-exit'])
  assert.deepEqual(normal.states, [true, false])
  assert.equal(normal.classes.size, 0)
  const interrupted = host(ios)
  interrupted.remove()
  interrupted.ack(true)
  interrupted.ack(false)
  assert.deepEqual(interrupted.commands, ['video-enter', 'video-exit'])
  assert.deepEqual(interrupted.states, [false])
  assert.equal(interrupted.classes.size, 0)
}
const whole = host(false, true)
whole.exit()
assert.deepEqual(whole.commands, [])
assert.deepEqual(whole.states, [true, false])
console.log('OK: fullscreen gesture, native back, iframe removal, pre-existing Mac fullscreen')
