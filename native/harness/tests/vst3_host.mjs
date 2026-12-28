// Stands in for lx-vst3-host with made-up plugins, chosen by their file name. The songs it is used with have
// the voice in the middle (left: voice + bass, right: voice + 0.4 bass), so it can tell them apart exactly.
import { appendFileSync, writeFileSync } from 'node:fs'
import { connect } from 'node:net'
import { basename, dirname, join } from 'node:path'

const kinds = {
  // Leaves the band once it is told to, and says how late it is.
  'Vocal Remover': { late: 2000, says: 2000, gives: 'band', knobs: ['Music Level', 'Voice Mute'] },
  // Leaves the voice, and does not say that it is late.
  'Stem Isolator': { late: 3000, says: 0, gives: 'voice', knobs: [] },
  // Is called like one and does nothing.
  'Vocal Killer': { late: 0, says: 0, gives: 'song', knobs: [] },
  // Writes down what it hears.
  Tap: { late: 0, says: 0, gives: 'song', knobs: [], tap: true },
}
const [, , , address, token] = process.argv
const [host, port] = address.split(':')
const socket = connect(+port, host, () => socket.write(JSON.stringify({ token }) + '\n'))
let chain = []
const nameOf = path => basename(path).replace(/\.vst3$/i, '')
const load = ({ id, path, sample_rate, state }) => {
  const name = nameOf(path), kind = kinds[name]
  if (!kind) throw Error('not a plugin')
  const p = { id, name, kind, rate: sample_rate, muted: state ? JSON.parse(Buffer.from(state)).muted : false, file: join(dirname(path), 'tap.f32') }
  p.clear = () => { p.held = [new Float32Array(kind.late), new Float32Array(kind.late)]; if (kind.tap) { writeFileSync(p.file, ''); writeFileSync(p.file + '.rate', String(p.rate)) } }
  p.clear()
  return p
}
const run = (p, [left, right]) => {
  const n = left.length, out = [new Float32Array(n), new Float32Array(n)]
  if (p.kind.tap) {
    const both = new Float32Array(n * 2)
    for (let i = 0; i < n; i++) { both[i * 2] = left[i]; both[i * 2 + 1] = right[i] }
    appendFileSync(p.file, Buffer.from(both.buffer))
  }
  for (let i = 0; i < n; i++) {
    const bass = (left[i] - right[i]) / 0.6, voice = left[i] - bass
    const [l, r] = p.kind.gives === 'voice' ? [voice, voice] : p.kind.gives === 'band' && p.muted ? [bass, bass * 0.4] : [left[i], right[i]]
    out[0][i] = l; out[1][i] = r
  }
  if (!p.kind.late) return out
  return out.map((now, c) => {
    const all = new Float32Array(p.held[c].length + n)
    all.set(p.held[c]); all.set(now, p.held[c].length)
    p.held[c] = all.slice(n)
    return all.slice(0, n)
  })
}
const late = () => chain.reduce((sum, p) => sum + p.kind.says, 0)
const answer = c => {
  const p = chain.find(p => p.id === c.plugin_id) ?? chain[0]
  switch (c.command) {
    case 'probe':
      if (!kinds[nameOf(c.path)]) throw Error('not a plugin')
      return { info: { name: nameOf(c.path), vendor: 'Test', category: 'Fx' } }
    case 'load_chain':
      chain = c.plugins.map(load)
      return { plugins: chain.map(p => ({ id: p.id, latency_samples: p.kind.says })), latency_samples: late() }
    case 'parameters':
      return p.kind.knobs.map((name, id) => ({ id, name, step_count: name.endsWith('Mute') ? 1 : 0, value: 0 }))
    case 'set_parameter':
      if (p.kind.knobs[c.id] === 'Voice Mute') p.muted = c.value > 0.5
      return { latency_samples: p.kind.says }
    case 'save_state': return { state: [...Buffer.from(JSON.stringify({ muted: p.muted }))] }
    // Whoever opens the window of a made-up plugin turns its switch.
    case 'editor': if (c.open) p.muted = !p.muted; return null
    case 'reset': chain.forEach(p => p.clear()); return null
    default: return null
  }
}
let data = Buffer.alloc(0)
socket.on('data', part => {
  data = Buffer.concat([data, part])
  for (let end; (end = data.indexOf(10)) >= 0;) {
    const c = JSON.parse(data.subarray(0, end)), size = c.command === 'process_binary' ? c.frames * 8 : 0
    if (data.length < end + 1 + size) return
    const body = data.subarray(end + 1, end + 1 + size)
    data = data.subarray(end + 1 + size)
    if (!size) {
      let reply
      try { reply = { ok: true, result: answer(c) } } catch (e) { reply = { ok: false, error: e.message } }
      socket.write(JSON.stringify(reply) + '\n')
      continue
    }
    const pcm = new Float32Array(new Uint8Array(body).buffer), n = c.frames
    const [l, r] = chain.reduce((sound, p) => run(p, sound), [pcm.slice(0, n), pcm.slice(n)])
    socket.write(JSON.stringify({ ok: true, result: { latency_samples: late(), binary_bytes: size } }) + '\n')
    socket.write(Buffer.concat([Buffer.from(l.buffer), Buffer.from(r.buffer)]))
  }
})
socket.on('close', () => process.exit())
socket.on('error', () => process.exit())
