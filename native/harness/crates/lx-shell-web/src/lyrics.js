// The page of the lyrics: its light panels (time, looks), what can be done with a line, and playing from the line one
// scrolled to. And the panel of the player bar with what is not needed every day.

// A light panel at the button that opened it. Unlike a menu the page behind it stays clear and alive, so every change
// is seen at once. It is drawn again with the page, and only where something changed.
const pop = { name: '', preview: false }
const popBox = () => document.getElementById('pop')
function showPop(name, event) {
  event?.stopPropagation()
  pop.name = pop.name === name ? '' : name
  drawPop()
}
function drawPop() {
  const box = popBox()
  if (['time', 'looks'].includes(pop.name) && page !== 'lyrics' || pop.name === 'bar' && compact()) pop.name = ''
  // Preview in the space above the sheet. Leave the user's cover/lyrics choice alone.
  const preview = pop.name === 'looks' && small() && !carView()
  if (preview !== pop.preview) {
    pop.preview = preview
    box.classList.toggle('preview', preview)
    sightOff(); lyricPause = 0; lyricShown = -1
    if (page === 'lyrics') drawPage()
  }
  for (const b of document.querySelectorAll('[data-pop]')) { b.classList.toggle('open', b.dataset.pop === pop.name); const open = String(b.dataset.pop === pop.name); if (b.getAttribute('aria-expanded') !== open) b.setAttribute('aria-expanded', open) }
  if (!pop.name) { if (!box.hidden) { box.hidden = true; box.innerHTML = ''; box.body = '' } return }
  const body = POPS[pop.name](snap)
  // What is being typed or dragged stays.
  if (box.body !== body && !(box.contains(document.activeElement) && textField(document.activeElement)) && !(fingerOn && box.contains(fingerOn)) && !held(box)) {
    const at = box.scrollTop
    box.innerHTML = body; box.body = body; box.scrollTop = at
    if (typeof sayAll === 'function' && words) sayAll(box)
  }
  box.hidden = false
  box.classList.toggle('sheet', small())
  if (small()) { box.removeAttribute('style'); return }
  const from = [...document.querySelectorAll(`[data-pop="${pop.name}"]`)].find(b => b.offsetWidth)?.getBoundingClientRect()
  if (!from) return
  const gap = 10, w = box.offsetWidth, h = box.offsetHeight, [T, R, B, L] = edges(), below = innerHeight - B - from.bottom - gap, above = from.top - T - gap
  const up = below < Math.min(h, 360) && above > below
  box.style.maxHeight = Math.max(120, (up ? above : below) - gap) + 'px'
  box.style.left = Math.round(Math.max(L + gap, Math.min(from.right - w, innerWidth - R - w - gap))) + 'px'
  box.style.top = Math.round(up ? Math.max(T + gap, from.top - gap - Math.min(h, above - gap)) : from.bottom + gap) + 'px'
}
document.addEventListener('pointerdown', e => {
  if (!pop.name || e.target.closest?.('#pop, [data-pop], dialog')) return
  pop.name = ''; drawPop()
}, true)
document.addEventListener('keydown', e => {
  if (e.key !== 'Escape' || !pop.name || document.querySelector('dialog[open]')) return
  e.preventDefault(); e.stopImmediatePropagation(); pop.name = ''; drawPop()
}, true)
addEventListener('resize', () => { lyricShown = -1; if (pop.name) drawPop() })

const popSeg = (label, items, now, cmd) => `<div class="seg pop-seg" role="group" aria-label="${label}">${items.map(([id, name]) => `<button class="${id === now ? 'on' : ''}" aria-pressed="${id === now}" data-cmd="${html(JSON.stringify(cmd(id)))}">${html(name)}</button>`).join('')}</div>`
const popRow = (name, body, cls = '') => `<div class="pop-row ${cls}"><span>${name}</span>${body}</div>`
const INKS = [['', '自动'], ['#FFFFFF', '白'], ['#1B1B1F', '黑'], ['#FFD479', '暖黄'], ['#8EE3C8', '青绿'], ['#FF9EB5', '粉']]
const BACKS = [['', '跟随封面'], ['#15151A', '黑'], ['#26304A', '深蓝'], ['#3A2430', '酒红'], ['#20382F', '墨绿'], ['#FFF4D9', '米色'], ['#FFFFFF', '白']]
const popColors = (key, all, now, start) => `<div class="pop-colors">${all.map(([c, name]) => `<button class="pop-color ${(now || '').toUpperCase() === c ? 'on' : ''} ${c ? '' : 'auto'}" title="${name}" aria-label="${name}" aria-pressed="${(now || '').toUpperCase() === c}" ${c ? `style="background:${c}"` : ''} data-cmd="${html(JSON.stringify(arrangeCmd('set', { layout: { [key]: c } })))}">${c ? '' : 'A'}</button>`).join('')}
  <label class="pop-color own ${now && !all.some(([c]) => c === now.toUpperCase()) ? 'on' : ''}" title="其他颜色"><input type="color" aria-label="其他颜色" value="${now || start}" ${send(arrangeCmd('set', { layout: {} }), 'action.layout.' + key)}></label></div>`
const noLyrics = s => s.playback.current_track ? '这首歌暂时没有歌词' : '播放歌曲后在这里显示歌词'
const POPS = {
  // Nothing to find out by double clicks or the wheel: every step has a button.
  time(s) {
    if (!s.lyrics_lines.length) return `<p class="p-note">${noLyrics(s)}</p>` + (s.playback.current_track && s.lyric_finder.enabled
      ? '<button class="link-btn pop-all" onclick="openFinder()">搜索歌词</button>' : '')
    const at = s.playback.lyric_offset_ms || 0, step = s.options.lyric_step
    const move = ms => button(secs(ms, true).replace('-', '−'), { cmd: 'adjust-lyric-offset', delta_ms: ms })
    return `<div class="pop-time">${move(-2 * step)}${move(-step)}${button('复原', { cmd: 'adjust-lyric-offset', reset: true }, { off: !at })}${move(step)}${move(2 * step)}</div>
      ${popRow('歌词提前', `<span class="pop-sec"><input class="p-input" inputmode="decimal" aria-label="歌词提前多少秒" value="${secs(at)}" onchange="popTime(this.value)"> 秒</span>`)}
      ${popRow('每次移动', choose(step, [...new Set([50, 100, 200, 500, 1000, 2000, step])].sort((a, b) => a - b).map(ms => [ms, secs(ms) + ' 秒']), options(), 'action.settings.lyric_step').replace('data-send', 'data-number data-send'))}
      <p class="p-note">歌词出现得太晚点 +，太早点 −。只改这首歌</p>`
  },
  looks(s) {
    const o = s.options, l = s.layout, p = s.playback, set = key => v => options({ [key]: v })
    const size = by => ({ off: by < 0 ? o.lyric_size <= 70 : o.lyric_size >= 200, cmd: options({ lyric_size: Math.max(70, Math.min(200, o.lyric_size + by)) }) })
    const less = size(-10), more = size(10)
    return popRow('对齐', popSeg('对齐', [['left', '靠左'], ['center', '居中'], ['right', '靠右']], o.lyric_align, set('lyric_align')))
      + popRow('字号', `<div class="pop-size">${button('A', less.cmd, { off: less.off, cls: 'less' }).replace('<button', '<button aria-label="小一点" title="小一点"')}<b>${o.lyric_size}%</b>${button('A', more.cmd, { off: more.off, cls: 'more' }).replace('<button', '<button aria-label="大一点" title="大一点"')}</div>`)
      + popRow('显示样式', popSeg('显示样式', views(), viewNow(), set('lyric_view')), 'tall')
      + popRow('译文', toggle(p.show_translation, { cmd: 'toggle-lyric-translation' }, 'shown')) + popRow('罗马音', toggle(p.show_roman, { cmd: 'toggle-lyric-roman' }, 'shown'))
      + popRow('背景', popColors('lyric_back', BACKS, l.lyric_back, '#26304A'), 'tall') + popRow('文字颜色', popColors('lyric_ink', INKS, l.lyric_ink, lyricInk(l)), 'tall')
      + popRow('逐字点亮', toggle(o.lyric_words, options(), 'action.settings.lyric_words')) + popRow('频谱', toggle(pluginOn('lyrics.visualizer'), { cmd: 'toggle-plugin', plugin_id: 'lyrics.visualizer' }, 'on'))
      + `<button class="link-btn pop-all" onclick="pop.name='';toggleLyricsStage();settingsTab='lyrics';setPage('settings')">全部歌词设置 ›</button>`
  },
  bar(s) {
    const p = s.playback, rest = p.sleep_timer_rem_sec, pill = (name, on, act) => `<button class="${on ? 'on' : ''}" aria-pressed="${on}" onclick="${act}">${name}</button>`
    return popRow('播放速度', `<div class="seg pop-seg">${[75, 100, 125, 150, 200].map(v => pill((v / 100).toFixed(2).replace(/0$/, '') + 'x', v === p.speed_percent, `setSpeedWebAware(${v})`)).join('')}${pill('其他', ![75, 100, 125, 150, 200].includes(p.speed_percent), `menu('播放速度',speedItems())`)}</div>`, 'tall')
      + popRow(rest == null ? '定时停止' : `定时停止<small>${rest ? `还有 ${Math.ceil(rest / 60)} 分钟` : '播完这首就停'}</small>`, `<div class="seg pop-seg">${[15, 30, 60, 90].map(n => pill(n + ' 分', false, `setSleep(${n})`)).join('')}${pill('其他', false, 'setSleep(-1)')}${rest == null ? '' : pill('关闭', true, 'setSleep(0)')}</div>`, 'tall')
      + (soundBar(s.sound) ? popRow('音效', `<div class="pop-sound">${soundBar(s.sound)}</div>`, 'tall') : '')
      + (p.current_track ? popRow('添加到歌单', `<button class="btn" onclick="pop.name='';drawPop();collect()">选择…</button>`) : '')
      + (hasDesk() ? popRow('桌面歌词', toggle(p.desktop_lyrics_open, { cmd: 'toggle-desktop-lyrics' }, 'on')) : '')
      + `<button class="link-btn pop-all" onclick="pop.name='';setPage('effects')">全部音效 ›</button>`
  },
}
function popTime(text) {
  const ms = typedSecs(text)
  document.activeElement?.blur()
  if (ms !== null) moveLyric({ to_ms: ms })
}
/** The next way to play on, with its name for a moment. */
function nextMode() {
  const all = snap.playback_modes, at = (snap.playback.active_mode_idx + 1) % all.length
  sendCmd({ cmd: 'set-playback-mode', index: at }).then(r => r.ok && toast(all[at]))
}

// The background of the page: the colour of the cover, from light to dark. Computed once for a song, so nothing big is
// blurred while the lyrics move.
const lyricGrounds = new Map()
function lyricBack(t) {
  if (!t) return ''
  const key = /^https?:/.test(t.cover) ? 'cover=' + encodeURIComponent(t.cover) : 'song=' + encodeURIComponent(t.id), known = lyricGrounds.get(key)
  if (known === undefined) {
    if (lyricGrounds.size > 100) lyricGrounds.clear()
    lyricGrounds.set(key, '')
    fetch('/api/tone?' + key).then(r => r.json()).then(pair => { if (pair) { lyricGrounds.set(key, pair[0]); render() } else setTimeout(() => lyricGrounds.delete(key), 15000) }).catch(() => lyricGrounds.delete(key))
  }
  if (!known) return ''
  const part = (n, black = 0) => `rgb(${[1, 3, 5].map(i => Math.round(parseInt(known.slice(i, i + 2), 16) * n + black)).join()})`
  return `radial-gradient(120% 90% at 18% 12%, ${part(.78)}, transparent 70%), linear-gradient(155deg, ${part(.56, 4)}, ${part(.26, 6)})`
}

// Lines under the pointer, and what can be done with one.
const lineAt = at => { const el = at?.closest?.('.lyr-line'); return el ? [...el.parentElement.children].indexOf(el) : -1 }
const nowLine = () => { const now = lyricTime(); let i = -1; for (const l of snap.lyrics_lines) { if (l.time_ms > now) break; i++ } return i }
async function copyText(text, done) {
  let ok = false
  try { await navigator.clipboard.writeText(text); ok = true } catch {
    // Pages without https have no clipboard of their own.
    const box = document.createElement('textarea')
    box.value = text; box.style.cssText = 'position:fixed;opacity:0'; document.body.append(box); box.select()
    try { ok = document.execCommand('copy') } catch { /* not allowed */ }
    box.remove()
  }
  toast(ok ? done : '浏览器不允许复制')
}
const playLine = async i => {
  const l = snap.lyrics_lines[i], p = snap.playback
  if (!l) return
  sightOff(); lyricPause = 0
  const r = await sendCmd({ cmd: 'seek-ms', position_ms: Math.max(0, l.time_ms - (p.lyric_offset_ms || 0)) })
  if (r.ok && !p.playing && !snap.playback.playing && p.current_track?.id === snap.playback.current_track?.id) return togglePlayWebAware()
}
function lyricMenu(i) {
  const s = snap, p = s.playback, l = s.lyrics_lines[i], t = p.current_track
  if (!t) return
  const align = [['left', '靠左'], ['center', '居中'], ['right', '靠右']].map(([id, name]) => [name, () => sendCmd(options({ lyric_align: id })), s.options.lyric_align === id])
  menu('', [
    ...(l ? [['从这句播放', () => playLine(i)], ['复制这句', () => copyText([l.text, p.show_translation && l.translation].filter(Boolean).join('\n'), '已复制这句歌词')]] : []),
    ...(s.lyrics_lines.length ? [['复制全部歌词', () => copyText(s.lyrics_lines.map(x => x.text).join('\n'), '已复制歌词')], null, ['调整时间…', () => showPop('time')]] : []),
    ...(s.lyric_finder.enabled ? [['换歌词…', () => openFinder()]] : []), null,
    ['对齐', align], ['译文', () => sendCmd({ cmd: 'toggle-lyric-translation' }), p.show_translation], ['罗马音', () => sendCmd({ cmd: 'toggle-lyric-roman' }), p.show_roman],
  ], { plain: true, head: l ? { art: playingArt(t, 0), title: l.text || '♪', note: fmtSec(Math.floor(l.time_ms / 1000)).replace('--:--', '00:00') } : undefined })
}
const openFinder = () => {
  if (pop.name) { pop.name = ''; drawPop() }
  phoneWords = true
  return sendCmd(finderAct('open'))
}
const WORDS = '.lyr-lines, .lyr-play:not(.lyr-sing), .lyr-none'
document.addEventListener('contextmenu', e => {
  const on = e.target.closest?.(WORDS)
  if (!on) return
  e.preventDefault()
  // A finger that stays has its own way, which iPhones know as well.
  if (e.pointerType !== 'touch' && !pressed.touch) lyricMenu(on.matches('.lyr-lines') ? lineAt(e.target) : on.matches('.lyr-play') ? nowLine() : -1)
})
{
  let timer = 0, from = null
  const end = () => { clearTimeout(timer); from = null }
  document.addEventListener('touchstart', e => {
    const on = e.touches.length === 1 && e.target.closest?.(WORDS), t = e.touches[0]
    end()
    if (!on || carWanted()) return
    from = [t.clientX, t.clientY]
    timer = setTimeout(() => { from = null; lineHeld = Date.now(); navigator.vibrate?.(12); lyricMenu(on.matches('.lyr-lines') ? lineAt(e.target) : on.matches('.lyr-play') ? nowLine() : -1) }, 480)
  }, { passive: true })
  document.addEventListener('touchmove', e => { const t = e.touches[0]; if (from && Math.hypot(t.clientX - from[0], t.clientY - from[1]) > 9) end() }, { passive: true })
  for (const kind of ['touchend', 'touchcancel']) document.addEventListener(kind, end, { passive: true })
}
let lineHeld = 0

// While somebody looks through the lyrics a thin line in the middle tells the time of the line there, with a button to
// play from it. After four seconds without a move the lyrics go back to the playing line.
const sight = { till: 0, line: -1 }
const sightBox = () => document.getElementById('aim')
const lineCenter = (box, line) => line.offsetTop - box.offsetTop + line.offsetHeight / 2 - box.clientHeight / 2
function sightOn() {
  sight.till = lyricPause = Date.now() + 4000
  lyricShown = -1
  sightFrame()
}
function sightOff() { sight.till = 0; sightBox().classList.remove('on') }
function sightFrame() {
  const box = document.querySelector('.lyr-lines'), at = sightBox()
  if (!sight.till) return
  if (!box?.clientHeight || Date.now() > sight.till || page !== 'lyrics') return sightOff()
  const middle = (sight.top = box.scrollTop) + box.clientHeight / 2
  let best = -1, far = Infinity
  for (let i = 0; i < box.children.length; i++) {
    const el = box.children[i], off = Math.abs(el.offsetTop - box.offsetTop + el.offsetHeight / 2 - middle)
    if (off < far) { far = off; best = i } else if (best >= 0) break
  }
  const l = snap.lyrics_lines[best], r = box.getBoundingClientRect()
  if (!l) return sightOff()
  const fresh = sight.line !== best || !at.classList.contains('on')
  if (fresh) { sight.line = best; at.querySelector('span').textContent = fmtSec(Math.floor(l.time_ms / 1000)).replace('--:--', '00:00') }
  // The time stands beside the words. Where there is no room for it, it goes where they end.
  const room = compact() ? 0 : 54
  const late = !room && box.classList.contains('left')
  if (late !== at.classList.contains('late')) at.classList.toggle('late', late)
  const style = `left:${Math.round(r.left - room)}px;top:${Math.round(r.top + r.height / 2)}px;width:${Math.round(r.width + room)}px`
  if (at.dataset.at !== style) { at.dataset.at = style; at.style.cssText = style }
  if (fresh) {
    // The line leaves the words free.
    const words = document.createRange(), i = at.querySelector('i'), from = i.getBoundingClientRect().left
    words.selectNodeContents(box.children[best])
    const w = words.getBoundingClientRect(), a = Math.max(0, w.left - from - 12), b = Math.max(a, w.right - from + 12)
    i.style.background = `linear-gradient(90deg, currentColor ${a}px, transparent ${a}px, transparent ${b}px, currentColor ${b}px)`
  }
  if (!at.classList.contains('on')) at.classList.add('on')
}
document.addEventListener('wheel', e => { if (e.target.closest?.('.lyr-lines')) sightOn() }, { passive: true })
document.addEventListener('touchmove', e => { if (e.target.closest?.('.lyr-lines')) sightOn() }, { passive: true })
// A page thrown by a finger goes on by itself for a while. The way back to the line that plays is no such thing, nor is a
// page drawn again where it was.
document.addEventListener('scroll', e => { if (sight.till > Date.now() && e.target.matches?.('.lyr-lines') && e.target.scrollTop !== sight.top) sightOn() }, { capture: true, passive: true })
// While playing, a finger can position the line first without interrupting the song.
document.addEventListener('click', e => {
  const el = e.target.closest?.('.lyr-lines .lyr-line')
  if (!el) return
  e.preventDefault(); e.stopPropagation()
  if (Date.now() - lineHeld < 800) return
  if (!pressed.touch || !snap.playback.playing) return playLine(lineAt(el))
  const box = el.parentElement
  sightOn()
  box.scrollTo({ top: lineCenter(box, el), behavior: snap.options.animations ? 'smooth' : 'instant' })
}, true)
