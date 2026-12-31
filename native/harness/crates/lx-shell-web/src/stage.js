// One line of a song played as a picture: its words fly in (flow), stand in steps, or swell letter
// by letter (tilt). The same figures as `scene.rs` of the Windows window. Everything random follows
// from the time of the line, so a line looks the same whenever it comes back.
const Stage = (() => {
  const LEAD = 80, TILT_LEAD = 250, SPARK = 0.6, SINGING = 1.4
  const random = (seed, n) => { const x = Math.sin(seed + n) * 10000; return x - Math.floor(x) }
  const unit = v => Math.min(1, Math.max(0, v))
  const between = (from, to, part) => from + (to - from) * part
  const ease = t => 1 - (1 - unit(t)) ** 3
  const soft = t => 1 - (1 - unit(t)) ** 2
  const spring = t => t <= 0 ? 0 : 1 - Math.exp(-10 * t) * (Math.cos(10 * t) + Math.sin(10 * t))
  const MARK = /\p{P}/u, CJK = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]/u
  const count = text => [...text.trim()].length
  const seen = words => words.reduce((sum, w) => sum + count(w.text), 0)
  const sum = list => list.reduce((a, b) => a + b, 0)
  const encoder = new TextEncoder(), decoder = new TextDecoder()

  const split = text => text.match(/[^\s]+\s?|\s+/gu)?.flatMap(part => {
    const out = []
    let word = ''
    for (const c of part) {
      if (/\s/u.test(c)) { if (word) word += ' ' } else if (CJK.test(c)) { if (word) out.push(word); word = ''; out.push(c) } else word += c
    }
    return word ? [...out, word] : out
  }) || []

  function verse(lines, i) {
    const line = lines[i], start = line.time_ms
    let words = []
    if (line.words?.length) {
      // Positions of words are bytes. What stands between two words belongs to the first.
      const bytes = encoder.encode(line.text)
      words = line.words.map((w, n) => ({
        text: decoder.decode(bytes.subarray(n ? w.from : 0, line.words[n + 1]?.from ?? bytes.length)), start: start + w.start, end: start + w.start + w.duration,
      })).filter(w => w.text)
    }
    if (!words.length) {
      const parts = split(line.text), total = Math.max(1, sum(parts.map(count)))
      const next = lines.slice(i + 1).find(l => l.time_ms > start)?.time_ms ?? Infinity
      const span = Math.min(next - start, 1500 + total * 600) * 0.85
      let at = start
      words = parts.map(text => { const from = at; at += span * count(text) / total; return { text, start: Math.round(from), end: Math.round(at) } })
    }
    return { start, end: words.at(-1)?.end ?? start, words }
  }

  function units(words) {
    const out = []
    let from = 0
    words.forEach((word, i) => {
      if (i === from && out.length && !word.text.trim().replace(/\p{P}/gu, '')) { out.at(-1)[1] = i + 1; from = i + 1; return }
      const last = [...word.text].at(-1) || ' '
      if (i + 1 < words.length && !((/\s/u.test(last) || MARK.test(last)) && !/['’-]/.test(last))) return
      const length = i + 1 - from, pieces = length <= 6 ? 1 : Math.ceil(length / 4)
      for (let k = 0; k < pieces; k++) out.push([from + Math.floor(length * k / pieces), from + Math.floor(length * (k + 1) / pieces)])
      from = i + 1
    })
    return out
  }

  // Distances that keep the words apart while they are `large` times their size.
  function apart(out, widths, gap, large) {
    const grow = i => widths[i] * (out[i].scale * large - 1) / 2
    out.forEach((shape, i) => {
      const next = i + 1 < out.length ? grow(i + 1) + shape.x - out[i + 1].x : 0
      shape.margin = Math.max(2 * gap, grow(i) + next + gap)
    })
    return out
  }
  // Small letters scatter less, or they would cover each other.
  function shapes(seed, widths, size) {
    const loose = Math.min(1, size / 64)
    return apart(widths.map((_, i) => {
      const r = n => random(seed + i, n) - 0.5
      return { x: r(1) * 36 * loose, y: r(2) * 36 * loose, turn: r(3) * 10, scale: 1.2 + r(4) * 0.2, drift: r(5) * 10, margin: 0 }
    }), widths, size * 0.08, SINGING)
  }
  function pose(word, shape, at) {
    const start = word.start - LEAD, end = Math.max(word.end, word.start + 150)
    const since = (at - start) / 1000, after = (at - end) / 1000, singing = Math.max(0.08, (end - word.start) / 1000)
    const grown = shape.scale * SINGING, e = spring(since)
    const p = {
      x: shape.x + Math.sin(shape.y) * 100 * (1 - e), y: shape.y + Math.cos(shape.x) * 50 * (1 - e),
      scale: between(0.5, grown, e), turn: shape.turn + 20 * (1 - e),
      alpha: unit(since / 0.1) * between(0.5, 1, unit(since / singing)), glow: unit(since / Math.max(0.08, 0.3 * singing)),
    }
    if (after > 0) {
      const q = ease(after / 0.5)
      p.scale = between(grown, shape.scale, q)
      p.turn = shape.turn + shape.drift * unit(after / 5)
      p.alpha = between(1, 0.82, q) * between(1, 0.5, ease(after / 0.8))
      p.glow = 1 - unit(after / 0.9)
    }
    return p
  }

  function steps(v, height) {
    const all = units(v.words)
    if (!all.length) return []
    const seed = v.start / 1000, n = Math.min(all.length, Math.max(1, Math.floor(height * 0.65 / 100))), rows = []
    let k = 0, left = all.length, at = 0
    const next = () => random(seed, ++k)
    for (let i = 0; i < n; i++) {
      let take = left
      if (i + 1 < n) {
        const usual = left / (n - i)
        take = Math.min(Math.ceil(usual * 1.5), Math.max(1, Math.round(usual + (next() - 0.5) * usual)))
      }
      take = Math.max(1, Math.min(take, left - (n - i - 1)))
      const aside = 20 + next() * 80, onLeft = i % 2 === 0
      rows.push({ from: all[at][0], to: all[at + take - 1][1], x: onLeft ? -aside : aside, y: (i - (n - 1) / 2) * 2.5, scale: 0.8 + next() * 0.9, left: onLeft })
      at += take
      left -= take
    }
    return rows
  }

  function cut(words, all, n) {
    const total = seen(words), before = [0], parts = []
    for (const [from, to] of all) before.push(before.at(-1) + seen(words.slice(from, to)))
    let from = 0
    for (let k = 1; k < n; k++) {
      let best = Infinity, at = from + 1
      for (let c = from + 1; c <= all.length - (n - k); c++) {
        let far = Math.abs(before[c] - total * k / n)
        if (MARK.test([...words[all[c - 1][1] - 1].text.trim()].at(-1) || '')) far -= total * 0.15
        if (far < best) { best = far; at = c }
      }
      parts.push({ from: all[from][0], to: all[at - 1][1] })
      from = at
    }
    return [...parts, { from: all[from][0], to: all.at(-1)[1] }]
  }
  function partsOf(v, fits) {
    const all = units(v.words)
    if (!all.length) return []
    const seed = v.start / 1000
    const score = Math.log(seen(v.words) + 4) / Math.log(24) * (random(seed, 1) * 0.6 + 0.7) * 0.75
    let n = [0.45, 1.05, 1.7].findIndex(limit => score < limit) + 1 || 4, out
    for (;; n++) {
      out = cut(v.words, all, Math.min(n, all.length))
      const lean = out.map((_, i) => i).filter(i => random(seed, 100 + i) < 0.35)
      if (lean.length) out[lean[Math.floor(random(seed, 200) * lean.length)]].lean = true
      if (n >= 4 || n >= all.length || fits(out)) break
    }
    const [before, last] = out.slice(-2)
    if (last && !last.lean) {
      const short = seen(v.words.slice(last.from, last.to))
      last.tail = short <= 2 && short * 2 <= seen(v.words.slice(before.from, before.to))
    }
    return out
  }
  const swell = (since, length) => {
    const d = Math.min(0.9, Math.max(0.2, length))
    return since < 0 ? 0 : since <= d ? Math.sin(since / d * Math.PI) : 0.25 * unit((since - d) / (d * 1.2))
  }

  // Letters 1px high, by weight.
  const widths = new Map()
  let family = ''
  const FONTS = { heavy: ['', 800], usual: ['', 400], lean: ['italic ', 300] }
  const width = (c, kind, text) => {
    const key = kind + text
    if (!widths.has(key)) {
      if (widths.size > 2000) widths.clear()
      c.font = `${FONTS[kind][0]}${FONTS[kind][1]} 100px ${family}`
      widths.set(key, c.measureText(text).width / 100)
    }
    return widths.get(key)
  }

  function play(c, scene, style, v, at, w, h, scale, gone) {
    const usual = Math.min(64, Math.max(narrow.matches ? 26 : 36, w * 0.045)) * scale
    const texts = v.words.map(x => x.text.trimEnd())
    const wides = size => v.words.map((x, i) => width(c, 'heavy', texts[i]) * size + (x.text.endsWith(' ') ? size * 0.28 : 0))
    const { glyphs, guides, sparks } = scene
    if (style === 'steps') {
      const size = usual * (seen(v.words) > 40 ? 0.64 : 0.8), rows = steps(v, h), all = wides(size)
      const made = rows.map(row => {
        const seed = v.words[row.from].start / 1000, wide = all.slice(row.from, row.to)
        const list = apart(wide.map((_, i) => {
          const r = n => random(seed + i * 7.13, n) - 0.5
          return { x: r(1) * 12, y: r(2) * 12, turn: r(3) * 6, scale: row.scale, drift: r(8) * 20, margin: 0 }
        }), wide, size * 0.1, 1.2)
        list.at(-1).margin = 0
        return { list, long: sum(wide) + sum(list.map(s => s.margin)) + 16, pad: Math.max(0, size * (row.scale * SINGING - 1) / 2) }
      })
      const tall = size * 1.25 + 6, full = sum(made.map(m => tall + m.pad * 2 + 10))
      const widest = Math.max(1, ...made.map((m, i) => m.long + Math.abs(rows[i].x) * 2 + 40))
      const grow = Math.min(1, w / widest, h * 0.96 / full) * (1 + 0.05 * (1 - gone))
      let y = -full / 2
      rows.forEach((row, n) => {
        const { list, long, pad } = made[n], words = v.words.slice(row.from, row.to), last = words.at(-1)
        const since = (at - (words[0].start - LEAD)) / 1000, end = (at - Math.max(last.end, last.start + 150)) / 1000
        const e = spring(since), side = row.left ? -40 : 40, s = 0.85 + 0.15 * e, alpha = unit(since / 0.1) * gone
        const cx = row.x + side * (1 - e), cy = y + pad + tall / 2 + row.y
        const place = (px, py) => [w / 2 + (cx + px * s) * grow, h / 2 + (cy + py * s) * grow]
        const reach = ease(since / 0.4)
        if (since > 0) guides.push({ left: row.left, lit: end <= 0, alpha: (end > 0 ? 0.22 : 1) * reach * alpha, corner: place((long / 2 + 16) * (row.left ? -1 : 1), tall / 2 + 8), reach: [(long + 36) * reach * s * grow, 32 * reach * s * grow] })
        let x = -long / 2 + 8
        words.forEach((word, i) => {
          const p = pose(word, list[i], at), wide = all[row.from + i], [gx, gy] = place(x + wide / 2 + p.x, p.y)
          glyphs.push({ text: texts[row.from + i], kind: 'heavy', x: gx, y: gy, size, scale: p.scale * s * grow, turn: p.turn, alpha: p.alpha * alpha, glow: p.glow })
          sparks.push([gx, gy, wide * grow, size * 1.25 * grow, word.start, row.from + i + 1 === v.words.length])
          x += wide + list[i].margin
        })
        y += tall + pad * 2 + 10
      })
    } else if (style === 'tilt') {
      const room = w * 0.85
      let size = Math.min(w * 0.06875, 90) * scale
      if (narrow.matches) size = Math.max(size, 34 * scale)
      const long = (part, size) => {
        const text = v.words.slice(part.from, part.to).map(x => x.text).join('').trim()
        return (width(c, part.lean ? 'lean' : 'usual', text) + [...text].length * (part.lean ? 0.15 : 0.08)) * size * (part.tail ? 1.18 : 1)
      }
      const widest = (list, size) => Math.max(1, ...list.map(p => long(p, size)))
      const list = partsOf(v, list => widest(list, size) <= room)
      size *= Math.min(1, Math.max(0.3, room / widest(list, size)))
      const tall = p => size * (p.tail ? 1.18 : 1) * (p.lean ? 1.25 : 1.35)
      const full = sum(list.map(tall)) + 14 * Math.max(0, list.length - 1), fit = Math.min(1, h * 0.96 / Math.max(1, full))
      let y = -full / 2
      for (const part of list) {
        const { lean } = part, since = (at - (v.words[part.from].start - TILT_LEAD)) / 1000, come = soft(since / (lean ? 0.6 : 0.55))
        const s = lean ? 0.92 + 0.08 * come : 1, each = size * (part.tail ? 1.18 : 1), [gap, blank] = lean ? [0.15, 0.35] : [0.08, 0.25]
        const kind = lean ? 'lean' : 'usual', letters = []
        let x = 0
        v.words.slice(part.from, part.to).forEach((word, n) => {
          const text = word.text.trimEnd(), one = (word.end - word.start) / Math.max(1, [...text].length);
          [...text].forEach((char, i) => {
            if (/\s/u.test(char)) { x += each * blank; return }
            const wide = width(c, kind, char) * each
            letters.push([char, x + wide / 2, word.start + i * one, one, i ? -1 : part.from + n])
            x += wide + each * gap
          })
          if (text !== word.text) x += each * blank
        })
        const half = (x - each * gap) / 2, middle = y + tall(part) / 2 + (lean ? 24 : 20) * (1 - come) - 12 * (1 - gone)
        letters.forEach(([text, px, start, one, first], k) => {
          const shown = soft((since - k * (lean ? 0.05 : 0.04)) / 0.5), shift = lean ? each / 6 * (2 - shown) * (k % 2 ? 1 : -1) : 0
          const gx = w / 2 + (px - half) * s * fit, gy = h / 2 + (middle + shift * s) * fit
          if (first >= 0) sparks.push([gx, gy, each * fit, each * fit, v.words[first].start, first + 1 === v.words.length])
          glyphs.push({ text, kind, x: gx, y: gy, size: each, scale: (1 + swell((at - start) / 1000, one / 1000) * (lean ? 0.18 : 0.15)) * s * fit, turn: 0, alpha: shown * come * gone, glow: 0 })
        })
        y += tall(part) + 14
      }
    } else {
      let size = usual, all, list, rows
      for (;; size *= 0.9) {
        all = wides(size); list = shapes(v.start, all, size); rows = []
        all.forEach((wide, i) => {
          wide += list[i].margin
          const row = rows.at(-1)
          if (row && row.long + wide <= w * 0.8) { row.to = i + 1; row.long += wide } else rows.push({ from: i, to: i + 1, long: wide })
        })
        if (size < 14 || rows.length * size * 1.25 + size * 0.8 <= h) break
      }
      const tall = size * 1.25, spare = Math.max(0, h - rows.length * tall) / 2
      const lift = Math.min(spare, Math.max(-spare, [-0.14, 0, 0.12][Math.floor(v.start * 2) % 3] * h))
      rows.forEach((row, n) => {
        let x = w * 0.1 + Math.max(0, w * 0.8 - row.long) * (v.start % 3) / 2
        const y = h / 2 + lift + (n - (rows.length - 1) / 2) * tall
        for (let i = row.from; i < row.to; i++) {
          const p = pose(v.words[i], list[i], at), gx = x + all[i] / 2 + p.x, gy = y + p.y
          glyphs.push({ text: texts[i], kind: 'heavy', x: gx, y: gy, size, scale: p.scale, turn: p.turn, alpha: p.alpha * gone, glow: p.glow })
          sparks.push([gx, gy, all[i], tall, v.words[i].start, i + 1 === v.words.length])
          x += all[i] + list[i].margin
        }
      })
    }
  }

  /** What stands on the stage now, and for how many milliseconds of the song it stays right. */
  function scene(c, lines, style, at, w, h, scale) {
    const s = { glyphs: [], guides: [], sparks: [], dots: null, wait: 250 }
    if (!lines.length || w < 40 || h < 20) return s
    let now = -1
    while (now + 1 < lines.length && lines[now + 1].time_ms <= at) now++
    const near = [now - 1, now, now + 1].map(i => lines[i] ? verse(lines, i) : null)
    const lead = style === 'tilt' ? TILT_LEAD : LEAD
    for (const word of near.flatMap(v => v ? v.words : [])) {
      const start = word.start - lead, end = Math.max(word.end, word.start + 150)
      if (at >= start && at < Math.max(start + 700, end + 900)) s.wait = 0
      else if (at >= end && at < end + 5000) s.wait = Math.min(s.wait, 100)
      else if (at < start) s.wait = Math.min(s.wait, start - at)
    }
    const dots = (from, to) => { const part = unit((at - from) / Math.max(100, to - from)); s.dots = [0, 1, 2].map(i => 0.2 + 0.7 * unit(part * 3 - i)); s.wait = Math.min(s.wait, 50) }
    if (now < 0) { dots(0, near[2].start); return s }
    const gone = (at - near[1].start) / 400
    if (near[0] && gone < 1) { play(c, s, style, near[0], at, w, h, scale, 1 - ease(gone)); s.wait = 0 }
    if (near[2] && at > near[1].end + 1000 && near[2].start - near[1].end > 4000) dots(near[1].end, near[2].start)
    else play(c, s, style, near[1], at, w, h, scale, 1)
    return s
  }

  function draw(canvas, lines, o) {
    const zoom = devicePixelRatio || 1, w = canvas.clientWidth, h = canvas.clientHeight
    if (canvas.width !== Math.round(w * zoom) || canvas.height !== Math.round(h * zoom)) { canvas.width = Math.round(w * zoom); canvas.height = Math.round(h * zoom) }
    const c = canvas.getContext('2d')
    const face = getComputedStyle(canvas).fontFamily
    if (face !== family) { family = face; widths.clear() }
    c.setTransform(zoom, 0, 0, zoom, 0, 0)
    c.clearRect(0, 0, w, h)
    const s = scene(c, lines, o.style, o.at, w, h, o.scale)
    c.lineCap = 'round'
    for (const v of s.guides) {
      const [x, y] = v.corner
      c.globalAlpha = v.alpha; c.strokeStyle = v.lit ? o.accent : (o.ink || '#fff'); c.lineWidth = 1.3
      c.beginPath(); c.moveTo(x, y - v.reach[1]); c.lineTo(x, y); c.lineTo(x + v.reach[0] * (v.left ? 1 : -1), y); c.stroke()
    }
    c.textAlign = 'center'; c.textBaseline = 'middle'
    for (const v of s.glyphs) {
      if (v.alpha < 0.01) continue
      c.save()
      c.translate(v.x, v.y); c.rotate(v.turn * Math.PI / 180); c.scale(v.scale, v.scale)
      c.font = `${FONTS[v.kind][0]}${FONTS[v.kind][1]} ${v.size}px ${family}`
      c.globalAlpha = v.alpha; c.fillStyle = v.kind === 'lean' ? o.accent : (o.ink || '#fff')
      if (v.glow > 0.05) { c.shadowColor = o.accent; c.shadowBlur = v.size * 0.5 * v.glow * zoom }
      c.fillText(v.text, 0, 0)
      c.restore()
    }
    if (o.sparks) {
      c.strokeStyle = o.accent
      for (const [x, y, wide, tall, start, last] of s.sparks) {
        const t = (o.at - start) / 1000 / SPARK
        if (t < 0 || t >= 1) continue
        const n = last ? 16 : 9, far = Math.max(wide, tall) * 0.75 * (last ? 1.6 : 1), out = 1 - (1 - t) ** 3
        c.globalAlpha = 0.9 * (1 - t) ** 2; c.lineWidth = 0.8 + 1.6 * (1 - t)
        for (let i = 0; i < n; i++) {
          const angle = 2 * Math.PI * (i + random(start, i) * 0.7) / n, dx = Math.cos(angle), dy = Math.sin(angle)
          const edge = wide * 0.35 * Math.abs(dx) + tall * 0.35 * Math.abs(dy)
          const head = edge + far * (0.55 + 0.45 * random(start, i + 50)) * out, tail = Math.max(edge, head - far * 0.3 * (1 - t))
          c.beginPath(); c.moveTo(x + dx * tail, y + dy * tail); c.lineTo(x + dx * head, y + dy * head); c.stroke()
        }
      }
    }
    if (s.dots) {
      const u = Math.min(11, Math.max(5, w / 120)), breath = 1 + 0.12 * Math.sin(o.at / 420)
      c.fillStyle = (o.ink || '#fff')
      s.dots.forEach((alpha, i) => { c.globalAlpha = alpha; c.beginPath(); c.arc(w / 2 + (i - 1) * u * 4.2, h / 2, u * breath, 0, 7); c.fill() })
    }
    c.globalAlpha = 1
    return s
  }
  return { draw }
})()
