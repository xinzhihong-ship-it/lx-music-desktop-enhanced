// Singing along: the words with what comes next, and below them a band that runs towards a line. Every bar on it is a
// word, as long as it is sung and as high as its note. The same figures as `karaoke.rs` of the windows.
const Sing = (() => {
  const BEFORE = 2000, AFTER = 5600, PAUSE = 1800
  // Room above the notes for the seconds until a line begins, and between them and the words. The same as in `karaoke.rs`.
  const HEAD = 22, REST = 6, between = (v, low, high) => Math.min(high, Math.max(low, v))
  function below(w, h, o) {
    const letters = Math.min(Math.max(between(w * 0.02, 17, 22), o.letters ? between(o.letters * 0.5, 17, 40) : 0) * (o.words || 1), h * 0.16), foot = letters * 1.7
    return { letters, foot, field: Math.max(24, Math.min(between(h * 0.2, 50, 112) * (o.tall || 1), h * 0.6 - HEAD - REST - foot)) }
  }
  /** The size at which most words of a line fit in front of the next: `all` has the room of each and its width at size 1. */
  function fitting(all, size) {
    const fits = all.map(([room, wide]) => (room - 4) / Math.max(0.01, wide)).sort((a, b) => a - b)
    return fits.length ? between(fits[Math.floor(fits.length / 5)], size * 0.62, size) : size
  }
  const unit = v => Math.min(1, Math.max(0, v))
  const bytes = new TextEncoder(), letters = new TextDecoder()
  let sheet = null, all = [], low = 0, high = 1, shown = 0, last = 0

  // What does not change while a song plays.
  function open(lines, lyrics) {
    sheet = lines
    const heights = []
    all = lines.map(l => {
      const raw = bytes.encode(lyrics[l.line]?.text ?? '')
      l.notes.forEach(n => heights.push(n.pitch))
      return { ...l, words: l.words.map(w => ({ ...w, text: letters.decode(raw.subarray(w.from, w.to)) })) }
    })
    heights.sort((a, b) => a - b)
    // A few wrong notes far away would press the others together.
    const at = part => heights[Math.min(heights.length - 1, Math.floor(heights.length * part))]
    low = heights.length ? at(0.02) : 60; high = heights.length ? at(0.98) : 60
    if (high - low < 12) { const middle = (low + high) / 2; low = middle - 6; high = middle + 6 }
    low -= 1.5; high += 1.5
  }
  /** The line that is sung, or the next one as soon as one is over. */
  function turn(at) {
    let i = 0
    while (i + 1 < all.length && at > Math.min(all[i].end + 400, all[i + 1].at)) i++
    return i
  }
  const note = at => all.flatMap(l => at >= l.at - 200 && at <= l.end + 200 ? l.notes : []).find(n => at >= n.at && at < n.at + n.len)
  const clock = ms => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, '0')}`

  function draw(canvas, lines, lyrics, o) {
    if (lines !== sheet) { open(lines, lyrics); shown = turn(o.at) }
    const zoom = devicePixelRatio || 1, w = canvas.clientWidth, h = canvas.clientHeight
    if (canvas.width !== Math.round(w * zoom) || canvas.height !== Math.round(h * zoom)) { canvas.width = Math.round(w * zoom); canvas.height = Math.round(h * zoom) }
    const c = canvas.getContext('2d'), face = getComputedStyle(canvas).fontFamily
    c.setTransform(zoom, 0, 0, zoom, 0, 0); c.clearRect(0, 0, w, h)
    const ink = o.ink || '#fff', letters = o.letters || 0
    const font = (size, weight) => { c.font = `${weight} ${size}px ${face}` }
    // Something soft behind the letters: a little on the page, more on a background nobody knows.
    const shade = on => { c.shadowColor = o.shade || 'rgba(0,0,0,.4)'; c.shadowBlur = on ? (o.shade ? 5 : 10) * zoom : 0 }
    if (!all.length || w < 40 || h < 60) {
      if (o.title) {
        font(100, 700)
        font(Math.min(letters, w * 88 / Math.max(1, c.measureText(o.title).width)), 700)
        c.textBaseline = 'middle'; c.textAlign = 'center'; c.fillStyle = o.accent; shade(true); c.fillText(o.title, w / 2, h / 2); shade(false)
      }
      return { wait: 250 }
    }
    const now = turn(o.at), clocked = performance.now(), step = Math.min(0.1, (clocked - last) / 1000)
    last = clocked
    shown = o.still || Math.abs(now - shown) > 2 ? now : shown + (now - shown) * (1 - Math.exp(-step * 9))
    if (Math.abs(now - shown) < 0.004) shown = now

    // The words.
    const { letters: small, foot, field } = below(w, h, o)
    const band = o.band === false ? 0 : HEAD + field + REST + foot, hall = h - (band ? band + 14 : 0)
    const big = (letters ? Math.min(letters, hall * 0.3) : Math.min(58, Math.max(narrow.matches ? 25 : 30, w * 0.043), hall * 0.24)) * o.scale, gap = Math.min(big * 1.75, hall * 0.27)
    const middle = hall * 0.42, least = letters ? 0.68 : 0.42
    c.textBaseline = 'middle'; c.textAlign = 'left'
    for (let i = Math.max(0, now - 2); i < Math.min(all.length, now + 5); i++) {
      const line = all[i], far = i - shown, near = 1 - unit(Math.abs(far))
      const y = middle + (far > 0 ? gap * 0.35 * unit(far) : 0) + far * gap * 0.86
      if (y < big * 0.3 || y > hall) continue
      const text = line.words.map(x => x.text).join('').trimEnd()
      font(100, 700)
      const wide = c.measureText(text).width / 100
      const size = Math.min(big * (0.56 + 0.44 * near), w * 0.88 / Math.max(1, wide))
      font(size, near > 0.5 ? 700 : 500)
      const x = (w - c.measureText(text).width) / 2, past = o.at >= line.end
      const edge = unit((hall - y) / (gap * 0.5)) * unit((y - big * 0.2) / (gap * 0.5))
      c.globalAlpha = (least + (1 - least) * near) * edge * (i < now ? 0.6 : 1); c.fillStyle = ink
      shade(near > 0.2 || o.shade); c.fillText(text, x, y); shade(false)
      if (o.at > line.at && !(past && near < 0.3)) {
        let done = ''
        for (const word of line.words) {
          const part = unit((o.at - word.at) / Math.max(1, word.len))
          if (part >= 1) { done += word.text; continue }
          if (part > 0) { c.save(); c.beginPath(); c.rect(0, y - size, x + c.measureText(done).width + c.measureText(word.text.trimEnd()).width * part, size * 2); c.clip(); c.fillStyle = o.accent; c.globalAlpha *= 1 / (least + (1 - least) * near); c.fillText(text, x, y); c.restore(); done = null }
          break
        }
        if (done) { c.save(); c.beginPath(); c.rect(0, y - size, x + c.measureText(done).width, size * 2); c.clip(); c.fillStyle = o.accent; c.globalAlpha *= 1 / (least + (1 - least) * near); c.fillText(text, x, y); c.restore() }
      }
      // When the next lines start.
      if (i > now || o.at < line.at - 3000) {
        font(Math.max(11, size * 0.3), 500); c.globalAlpha = 0.45 * edge; c.fillStyle = ink; c.textAlign = 'right'; shade(o.shade)
        const room = c.measureText('00:00').width + 12
        if (x > room) c.fillText(clock(line.at), x - 14, y)
        c.textAlign = 'left'; shade(false)
      }
      // Counting down before the voice comes in.
      const left = line.at - o.at, before = i ? all[i - 1].end : 0
      if (i === now && left > 0 && line.at - before > PAUSE) {
        const r = Math.min(8, Math.max(4.5, big * 0.13)), top = y - size * 0.5 - r * 3.4
        for (let k = 0; k < 3; k++) {
          const on = unit((left - k * 1000) / 250)
          c.globalAlpha = 0.25 + 0.75 * on; c.fillStyle = on > 0 ? o.accent : ink
          c.beginPath(); c.arc(x + r + k * r * 3.4, top, r * (0.75 + 0.25 * on), 0, 7); c.fill()
        }
        font(Math.max(13, big * 0.34), 600); c.globalAlpha = 0.9; c.fillStyle = ink; shade(o.shade)
        c.fillText(say(left > 3000 ? `${Math.ceil(left / 1000)} 秒后开始唱` : `${Math.ceil(left / 1000)}`), x + r * 10.6, top); shade(false)
      }
    }

    // The band.
    if (!band) return { wait: 0 }
    const head = HEAD, top = h - band, floor = h - foot - REST
    const scale = w / (narrow.matches ? 5200 : BEFORE + AFTER), start = w * 0.27, X = t => start + (t - o.at) * scale
    const each = field / (high - low), thick = Math.min(13, Math.max(5, each * 0.95))
    const Y = p => floor - Math.min(1, Math.max(0, (p - low) / (high - low))) * (field - thick) - thick / 2
    c.globalAlpha = 1; c.fillStyle = `rgba(0,0,0,${o.ground || .2})`; c.beginPath(); c.roundRect(0, top, w, band, 14); c.fill()
    c.save(); c.beginPath(); c.roundRect(0, top, w, band, 14); c.clip()
    c.fillStyle = (o.mark || '#fff'); c.globalAlpha = 0.07
    for (let i = 0; i < 5; i++) c.fillRect(0, Math.round(top + head + field * i / 4), w, 1)
    c.textBaseline = 'middle'
    let free = -1e9
    // Where the note begins, in the same row at the right.
    font(12, 500); const noted = o.note ? w - 12 - c.measureText(o.note).width : Infinity
    for (const [i, line] of all.entries()) {
      if (X(line.end) < -60) continue
      if (X(line.at) > w + 60) break
      const x = X(line.at)
      // The place where a line begins, with the time until then.
      c.globalAlpha = line.at > o.at ? 0.5 : 0.16; c.fillStyle = (o.mark || '#fff'); c.fillRect(x - 0.5, top + 6, 1, floor - top - 2)
      if (line.at > o.at && x < noted - 56) { font(12, 600); c.globalAlpha = 0.92; c.fillText(say(`${((line.at - o.at) / 1000).toFixed(1)} 秒`), x + 6, top + 13) }
      // As long as the notes are not known, thin lines only show how long the words are.
      const [bold, seen] = line.notes.length ? [thick, 1] : [2, 0.55]
      const bars = line.notes.length ? line.notes : line.words.map(q => ({ at: q.at, len: q.len, pitch: (low + high) / 2 }))
      for (const n of bars) {
        const a = X(n.at), wide = Math.max(bold, n.len * scale - 2), y = Y(n.pitch) - bold / 2, part = unit((o.at - n.at) / n.len)
        c.globalAlpha = (part >= 1 ? 0.34 : 0.62) * seen; c.fillStyle = part >= 1 ? o.accent : (o.mark || '#fff')
        c.beginPath(); c.roundRect(a, y, wide, bold, bold / 2); c.fill()
        if (part > 0 && part < 1) {
          c.save(); c.beginPath(); c.roundRect(a, y, wide, bold, bold / 2); c.clip()
          c.globalAlpha = seen; c.fillStyle = o.accent; c.fillRect(a, y, start - a, bold); c.restore()
        }
      }
      font(100, 500)
      const wide = line.words.map(q => c.measureText(q.text.trim()).width / 100)
      const size = fitting(line.words.flatMap((q, i) => wide[i] ? [[Math.max(q.len, (line.words[i + 1]?.at ?? 0) - q.at) * scale, wide[i]]] : []), small)
      for (const [i, q] of line.words.entries()) {
        // A word that has no room moves on a little; none is left out.
        const a = Math.max(free, X(q.at)), text = q.text.trim()
        if (!text) continue
        free = a + wide[i] * size + 3
        if (free < 0 || a > w) continue
        const sung = o.at >= q.at && o.at < q.at + q.len
        c.globalAlpha = sung ? 1 : o.at >= q.at ? 0.35 : 0.72; c.fillStyle = sung ? o.accent : (o.mark || '#fff')
        font(size, sung ? 700 : 500); c.fillText(text, a, h - foot / 2 - 1)
      }
    }
    // What the singer sang.
    const own = o.voice || []
    c.fillStyle = '#7CF5B4'; c.globalAlpha = 0.95
    for (const v of own) { const x = X(v.at); if (x > -5) { c.beginPath(); c.arc(x, Y(v.pitch), 2.4, 0, 7); c.fill() } }
    c.globalAlpha = 1; c.fillStyle = o.accent; c.fillRect(start - 1, top, 2, floor - top + 4)
    const live = own.at(-1)
    if (live && o.at - live.at < 200) { c.fillStyle = (o.mark || '#fff'); c.beginPath(); c.arc(start, Y(live.pitch), 6, 0, 7); c.fill() }
    if (o.note) { font(12, 500); c.globalAlpha = 0.8; c.fillStyle = (o.mark || '#fff'); c.textAlign = 'right'; c.fillText(o.note, w - 12, top + 13); c.textAlign = 'left' }
    c.restore(); c.globalAlpha = 1
    return { wait: 0 }
  }
  return { draw, note }
})()

// How high the user sings, from the microphone. Nothing is recorded or sent.
const Voice = (() => {
  let stream = null, context = null, ear = null, timer = 0, song = '', hits = 0, count = 0
  const trace = []
  // The time after which a wave repeats itself is one turn of the voice.
  function pitch(x, rate) {
    let power = 0
    for (const v of x) power += v * v
    if (power / x.length < 0.00006) return 0
    const half = x.length >> 1, longest = Math.min(half, Math.floor(rate / 75)), like = new Float32Array(longest + 1)
    for (let lag = Math.floor(rate / 1100); lag <= longest; lag++) {
      let same = 0, both = 0
      for (let i = 0; i < half; i++) { const a = x[i], b = x[i + lag]; same += a * b; both += a * a + b * b }
      like[lag] = both ? 2 * same / both : 0
    }
    let best = 0
    for (const v of like) if (v > best) best = v
    if (best < 0.75) return 0
    for (let i = 2; i < longest; i++) {
      if (like[i] < best * 0.9 || like[i] < like[i - 1] || like[i] < like[i + 1]) continue
      const a = like[i - 1], b = like[i], d = like[i + 1], bend = a - 2 * b + d
      return 69 + 12 * Math.log2(rate / (i + (bend ? (a - d) / bend / 2 : 0)) / 440)
    }
    return 0
  }
  function listen() {
    if (!ear || !snap?.playback.playing || snap.playback.loading) return
    const id = snap.playback.current_track?.id ?? ''
    if (id !== song) { song = id; hits = count = 0; trace.length = 0 }
    const x = new Float32Array(ear.fftSize)
    ear.getFloatTimeDomainData(x)
    let sung = pitch(x, context.sampleRate)
    // What is in the buffer is a little old.
    const at = lyricTime() - x.length / context.sampleRate * 500
    if (trace.length && at < trace.at(-1).at - 300) trace.length = 0
    while (trace.length && trace[0].at < at - 8000) trace.shift()
    if (!sung) return
    sung -= snap.song_key?.shift || 0
    // Everybody may sing in the octave that suits them.
    const wanted = Sing.note(at), near = wanted?.pitch ?? trace.at(-1)?.pitch ?? sung
    const heard = near + ((sung - near + 6) % 12 + 12) % 12 - 6
    if (wanted) { count++; if (Math.abs(heard - wanted.pitch) <= 1) hits++ }
    trace.push({ at, pitch: heard })
  }
  // The microphone that is chosen for recordings too, if the page is on the computer it belongs to.
  const wanted = async () => {
    const name = micHere() && snap.record?.settings.mic
    if (!name) return ''
    const all = (await navigator.mediaDevices.enumerateDevices()).filter(d => d.kind === 'audioinput' && !['default', 'communications'].includes(d.deviceId))
    const own = all.find(d => d.label === name) || all.find(d => d.label.startsWith(name) || d.label && name.startsWith(d.label))
    if (!own && all.some(d => d.label)) toast(say(`浏览器找不到「${name}」，音高先用系统的麦克风`))
    return own?.deviceId || ''
  }
  const open = device => navigator.mediaDevices.getUserMedia({ audio: { deviceId: device ? { exact: device } : undefined, echoCancellation: false, noiseSuppression: false, autoGainControl: false } })
  async function start(device) {
    if (!navigator.mediaDevices?.getUserMedia) return toast(say('浏览器只允许 https 或本机地址使用麦克风'))
    stop()
    try {
      stream = await open(device)
      // Browsers tell the names once one is open.
      const own = device ? '' : await wanted()
      if (own && own !== stream.getAudioTracks()[0].getSettings().deviceId) { stream.getTracks().forEach(t => t.stop()); stream = await open(own) }
    } catch (e) { return toast(say(e.name === 'NotAllowedError' ? '没有使用麦克风的权限，请在浏览器里允许' : '没有找到麦克风')) }
    context = new AudioContext()
    ear = context.createAnalyser(); ear.fftSize = 2048
    context.createMediaStreamSource(stream).connect(ear)
    timer = setInterval(listen, 35)
  }
  function stop() {
    clearInterval(timer); stream?.getTracks().forEach(t => t.stop()); context?.close()
    stream = context = ear = null; trace.length = 0; hits = count = 0
  }
  const pick = async () => {
    const all = (await navigator.mediaDevices.enumerateDevices()).filter(d => d.kind === 'audioinput'), now = stream?.getAudioTracks()[0]?.getSettings().deviceId
    menu('用哪个麦克风', all.map(d => [d.label || '麦克风', () => start(d.deviceId).then(render), d.deviceId === now]), { plain: true })
  }
  // The same scale as `level` in lx-runtime.
  function level() {
    if (!ear) return null
    const x = new Float32Array(1024)
    ear.getFloatTimeDomainData(x)
    return Math.max(0, Math.min(1, (20 * Math.log10(x.reduce((p, v) => Math.max(p, Math.abs(v)), 1e-5)) + 54) / 54))
  }
  return { start, stop, pick, level, pitch, trace, on: () => !!stream, score: () => count > 60 ? Math.round(hits / count * 100) : null }
})()

// The microphone: one choice for recordings, the pitch and finding songs, with a meter that shows whether it hears something.
/** The page is where the player is, so both mean the same microphones. */
const micHere = () => inApp || atHome()
const micList = r => [['', say(r.usual_mic ? `跟随系统（${r.usual_mic}）` : '跟随系统')], ...r.mics.map(m => [m, m]), ...(r.settings.mic && !r.mics.includes(r.settings.mic) ? [[r.settings.mic, say(`${r.settings.mic}（没有连接）`)]] : [])]
const micName = r => { const own = r.settings.mic; return (own && (!r.mics.length || r.mics.includes(own)) ? own : r.usual_mic) || say('麦克风') }
const micSet = async mic => { await sendCmd({ cmd: 'record', action: { op: 'set', settings: { mic } } }); if (Voice.on() && micHere()) Voice.start().then(render) }
const micItems = () => micList(snap.record).map(([id, name]) => [name, () => micSet(id), id === snap.record.settings.mic])
const micMeter = '<i class="mic-level" data-mic-level aria-hidden="true"></i>'
/** Whether it hears something. A recording has it already. */
function micTry() {
  // What the button says is what it does: a trial ends by itself while the menu is open.
  const on = !snap.record.testing
  return snap.record.on ? [] : [null, [on ? '试音' : '停止试音', () => { if (!on || !snap.record.on) sendCmd({ cmd: 'record', action: { op: 'test', on } }) }]]
}
function micMenu() {
  Mic.look()
  menu('用哪个麦克风', [...micItems(), ...micTry()], { plain: true })
}
const Mic = (() => {
  let source = null, host = null, looked = 0, shown = 0
  /** Which microphones there are now. */
  function look() {
    looked = Date.now()
    fetch('/api/command?have=' + have(), { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{"cmd":"record","action":{"op":"devices"}}' }).catch(() => {})
  }
  setInterval(() => {
    // The page for a stream has these drawings, but no state of the player.
    const all = document.hidden || typeof snap === 'undefined' || !snap ? [] : document.querySelectorAll('[data-mic-level]')
    const wanted = all.length && (snap.record?.on || snap.record?.testing)
    if (wanted && !source) { source = new EventSource('/api/microphone'); source.onmessage = e => { host = JSON.parse(e.data) } }
    if (!wanted && source) { source.close(); source = host = null }
    if (!document.hidden && Date.now() - looked > 8000 && document.querySelector('[data-mics], .mic-pick')) look()
    if (!all.length) return
    const goal = Voice.level() ?? (host ?? 0) / 100
    shown = Math.max(goal, shown - .06)
    for (const e of all) e.style.setProperty('--level', shown.toFixed(3))
  }, 60)
  return { look }
})()
