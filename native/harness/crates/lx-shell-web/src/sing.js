// Singing along: the words with what comes next, and below them a band that runs towards a line. Every bar on it is a
// word, as long as it is sung and as high as its note. The same figures as `sing.rs` of the Windows window.
const Sing = (() => {
  const BEFORE = 2000, AFTER = 5600, PAUSE = 1800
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
    if (!all.length || w < 40 || h < 60) return { wait: 250 }
    const font = (size, weight) => { c.font = `${weight} ${size}px ${face}` }
    const now = turn(o.at), clocked = performance.now(), step = Math.min(0.1, (clocked - last) / 1000)
    last = clocked
    shown = o.still || Math.abs(now - shown) > 2 ? now : shown + (now - shown) * (1 - Math.exp(-step * 9))
    if (Math.abs(now - shown) < 0.004) shown = now

    // The words.
    const band = Math.min(230, h * 0.4), hall = h - band - 14
    const big = Math.min(58, Math.max(narrow.matches ? 25 : 30, w * 0.043), hall * 0.24) * o.scale, gap = Math.min(big * 1.75, hall * 0.27)
    const middle = hall * 0.42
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
      c.globalAlpha = (0.42 + 0.58 * near) * edge * (i < now ? 0.6 : 1); c.fillStyle = '#fff'
      if (near > 0.2) { c.shadowColor = 'rgba(0,0,0,.4)'; c.shadowBlur = 10 * zoom }
      c.fillText(text, x, y); c.shadowBlur = 0
      if (o.at > line.at && !(past && near < 0.3)) {
        let done = ''
        for (const word of line.words) {
          const part = unit((o.at - word.at) / Math.max(1, word.len))
          if (part >= 1) { done += word.text; continue }
          if (part > 0) { c.save(); c.beginPath(); c.rect(0, y - size, x + c.measureText(done).width + c.measureText(word.text.trimEnd()).width * part, size * 2); c.clip(); c.fillStyle = o.accent; c.globalAlpha *= 1 / (0.42 + 0.58 * near); c.fillText(text, x, y); c.restore(); done = null }
          break
        }
        if (done) { c.save(); c.beginPath(); c.rect(0, y - size, x + c.measureText(done).width, size * 2); c.clip(); c.fillStyle = o.accent; c.globalAlpha *= 1 / (0.42 + 0.58 * near); c.fillText(text, x, y); c.restore() }
      }
      // When the next lines start.
      if (i > now || o.at < line.at - 3000) {
        font(Math.max(11, size * 0.3), 500); c.globalAlpha = 0.45 * edge; c.fillStyle = '#fff'; c.textAlign = 'right'
        const room = c.measureText('00:00').width + 12
        if (x > room) c.fillText(clock(line.at), x - 14, y)
        c.textAlign = 'left'
      }
      // Counting down before the voice comes in.
      const left = line.at - o.at, before = i ? all[i - 1].end : 0
      if (i === now && left > 0 && line.at - before > PAUSE) {
        const r = Math.min(8, Math.max(4.5, big * 0.13)), top = y - size * 0.5 - r * 3.4
        for (let k = 0; k < 3; k++) {
          const on = unit((left - k * 1000) / 250)
          c.globalAlpha = 0.25 + 0.75 * on; c.fillStyle = on > 0 ? o.accent : '#fff'
          c.beginPath(); c.arc(x + r + k * r * 3.4, top, r * (0.75 + 0.25 * on), 0, 7); c.fill()
        }
        font(Math.max(13, big * 0.34), 600); c.globalAlpha = 0.9; c.fillStyle = '#fff'
        c.fillText(say(left > 3000 ? `${Math.ceil(left / 1000)} 秒后开始唱` : `${Math.ceil(left / 1000)}`), x + r * 10.6, top)
      }
    }

    // The band.
    const head = 22, foot = 24, top = h - band, floor = h - foot - 6, field = floor - top - head
    const scale = w / (narrow.matches ? 5200 : BEFORE + AFTER), start = w * 0.27, X = t => start + (t - o.at) * scale
    const each = field / (high - low), thick = Math.min(13, Math.max(6, each * 0.95))
    const Y = p => floor - Math.min(1, Math.max(0, (p - low) / (high - low))) * (field - thick) - thick / 2
    c.globalAlpha = 1; c.fillStyle = 'rgba(0,0,0,.2)'; c.beginPath(); c.roundRect(0, top, w, band, 14); c.fill()
    c.save(); c.beginPath(); c.roundRect(0, top, w, band, 14); c.clip()
    c.fillStyle = '#fff'; c.globalAlpha = 0.07
    for (let i = 0; i < 5; i++) c.fillRect(0, Math.round(top + head + field * i / 4), w, 1)
    c.textBaseline = 'middle'
    let free = -1e9
    for (const [i, line] of all.entries()) {
      if (X(line.end) < -60) continue
      if (X(line.at) > w + 60) break
      const x = X(line.at)
      // The place where a line begins, with the time until then.
      c.globalAlpha = line.at > o.at ? 0.5 : 0.16; c.fillStyle = '#fff'; c.fillRect(x - 0.5, top + 6, 1, floor - top - 2)
      if (line.at > o.at) { font(12, 600); c.globalAlpha = 0.92; c.fillText(say(`${((line.at - o.at) / 1000).toFixed(1)} 秒`), x + 6, top + 13) }
      const bars = line.notes.length ? line.notes : line.words.map(q => ({ at: q.at, len: q.len, pitch: (low + high) / 2 }))
      for (const n of bars) {
        const a = X(n.at), wide = Math.max(thick, n.len * scale - 2), y = Y(n.pitch) - thick / 2, part = unit((o.at - n.at) / n.len)
        c.globalAlpha = part >= 1 ? 0.34 : 0.62; c.fillStyle = part >= 1 ? o.accent : '#fff'
        c.beginPath(); c.roundRect(a, y, wide, thick, thick / 2); c.fill()
        if (part > 0 && part < 1) {
          c.save(); c.beginPath(); c.roundRect(a, y, wide, thick, thick / 2); c.clip()
          c.globalAlpha = 1; c.fillStyle = o.accent; c.fillRect(a, y, start - a, thick); c.restore()
        }
      }
      font(12.5, 500)
      for (const q of line.words) {
        const a = X(q.at), text = q.text.trim()
        if (a < Math.max(free, -30) || !text) continue
        const sung = o.at >= q.at && o.at < q.at + q.len
        c.globalAlpha = sung ? 1 : o.at >= q.at ? 0.35 : 0.72; c.fillStyle = sung ? o.accent : '#fff'
        c.fillText(text, a, h - foot / 2 - 1)
        free = a + c.measureText(text).width + 3
      }
    }
    // What the singer sang.
    const own = o.voice || []
    c.fillStyle = '#7CF5B4'; c.globalAlpha = 0.95
    for (const v of own) { const x = X(v.at); if (x > -5) { c.beginPath(); c.arc(x, Y(v.pitch), 2.4, 0, 7); c.fill() } }
    c.globalAlpha = 1; c.fillStyle = o.accent; c.fillRect(start - 1, top, 2, floor - top + 4)
    const live = own.at(-1)
    if (live && o.at - live.at < 200) { c.fillStyle = '#fff'; c.beginPath(); c.arc(start, Y(live.pitch), 6, 0, 7); c.fill() }
    if (o.note) { font(12, 500); c.globalAlpha = 0.8; c.fillStyle = '#fff'; c.textAlign = 'right'; c.fillText(o.note, w - 12, top + 13); c.textAlign = 'left' }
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
  async function start(device) {
    if (!navigator.mediaDevices?.getUserMedia) return toast(say('浏览器只允许 https 或本机地址使用麦克风'))
    stop()
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: { deviceId: device ? { exact: device } : undefined, echoCancellation: false, noiseSuppression: false, autoGainControl: false } })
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
  return { start, stop, pick, pitch, trace, on: () => !!stream, score: () => count > 60 ? Math.round(hits / count * 100) : null }
})()
