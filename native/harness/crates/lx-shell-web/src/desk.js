// Where every part of the page stands, moving the parts with the pointer, and the list that plays.
// Places and rules are those of lx-contract/src/layout.rs; the program answers with the layout it kept.
const PART_NAMES = { controls: '播放控制', mode: '播放模式', more: '更多控制', speed: '播放速度', now: '正在播放', quality: '音质', lyrics: '桌面歌词', volume: '音量', queue: '播放列表', layout: '布局', sound: '音效', sleep: '定时停止', output: '播放位置', mcp: 'MCP', recent: '最近播放', charts: '排行榜', songs: '歌曲', lists: '我的歌单' }
const ZONE_NAMES = { left: '播放栏左侧', center: '播放栏中间', right: '播放栏右侧', 'quick-left': '快捷栏左侧', 'quick-right': '快捷栏右侧', side: '侧边栏底部', hidden: '收起来' }
const HOME_PARTS = ['recent', 'charts', 'songs', 'lists']
const arrangeCmd = (op, args = {}) => ({ cmd: 'layout', action: { op, ...args } })
const desk = { on: false, drag: null, before: [], from: 'home', more: false }
const zoneOf = name => document.querySelector(`.zone[data-zone="${name}"]`)
// Kept here because the tray is written anew while a part may still lie in it.
const pieces = Object.fromEntries([...document.querySelectorAll('.part[data-part]')].map(p => [p.dataset.part, p]))
const partOf = id => pieces[id]
// The desktop lyrics are a window of the computer that runs the program.
const partFits = id => id === 'output' ? showSoundPlace() : id !== 'lyrics' || hasOverlay()
const layoutNow = () => snap.plugins.find(p => p.manifest.group === 'layout' && p.active)

/** Puts every part where the layout wants it. Elements only move when their place changed. */
function placeParts() {
  if (desk.drag) return
  const l = snap.layout, store = document.getElementById('parts'), free = document.getElementById('freeParts')
  // A phone has room for the song and its buttons only.
  const slots = compact() ? { left: ['controls'], center: ['now'], right: carView() ? ['queue'] : [] } : l.slots, loose = compact() ? {} : l.free
  for (const name of ['left', 'center', 'right', 'quick-left', 'quick-right', 'side']) {
    const zone = zoneOf(name), want = (slots[name] || []).filter(partFits).map(partOf)
    if (want.length !== zone.children.length || want.some((p, i) => zone.children[i] !== p)) {
      for (const p of [...zone.children]) if (!want.includes(p)) store.append(p)
      want.forEach((p, i) => { if (zone.children[i] !== p) zone.insertBefore(p, zone.children[i] || null) })
    }
  }
  for (const [id, [x, y]] of Object.entries(loose)) {
    const p = partFits(id) && partOf(id)
    if (!p) continue
    if (p.parentElement !== free) free.append(p)
    floatAt(p, x, y)
  }
  for (const p of [...free.children]) if (!loose[p.dataset.part] || !partFits(p.dataset.part)) store.append(p)
  for (const p of Object.values(pieces)) if (!p.isConnected || p.parentElement.id === 'deskTray') store.append(p)
  document.querySelectorAll('.zone .part').forEach(p => p.removeAttribute('style'))
  const tray = document.getElementById('deskTray'), away = (l.slots.hidden || []).filter(partFits)
  if (desk.on && tray && tray.dataset.has !== away.join()) {
    tray.dataset.has = away.join()
    tray.innerHTML = away.map(id => `<div class="part chip" data-part="${id}">${PART_NAMES[id]}</div>`).join('') || '<span class="p-note">把用不着的部件拖到这里</span>'
  }
}
// Stays inside the window at any size: the part is moved back by the same share of its own size.
const floatAt = (p, x, y) => { p.style.cssText = `left:${x * 100}%;top:${y * 100}%;transform:translate(${-x * 100}%,${-y * 100}%)` }

/** The sidebar, or only the small button that brings it back. While parts are moved it is there, on small screens it slides in. */
function drawFold() {
  const shell = document.getElementById('shellRoot'), b = document.getElementById('sideFold'), right = snap.layout.sidebar_position === 'right'
  const off = !!snap.layout.sidebar_hidden && !desk.on && !compact(), name = off ? '展开侧边栏' : '收起侧边栏'
  shell.classList.toggle('side-off', off)
  shell.classList.toggle('side-right', off || right)
  setClass(b, [off && 'off', right && 'right', off !== right && 'back'].filter(Boolean).join(' '))
  b.hidden = desk.on || compact() || full.on
  if (b.dataset.name !== name) { b.dataset.name = name; b.title = say(name); b.setAttribute('aria-label', say(name)); b.setAttribute('aria-expanded', !off) }
}
function arrange(on) {
  if (desk.on === on) return
  if (on) { desk.from = page; desk.before = []; desk.more = false; if (page !== 'home') setPage('home') }
  desk.on = on
  document.body.classList.toggle('arranging', on)
  deskBar()
  if (!on && desk.from !== 'home' && page === 'home') setPage(desk.from)
  else render()
}
const toggleArrange = () => compact() ? toast('请在电脑或平板的大屏幕上调整布局') : arrange(!desk.on)
function deskBar() {
  const bar = document.getElementById('deskBar')
  bar.hidden = !desk.on
  if (!desk.on) { bar.innerHTML = ''; return }
  const l = snap.layout, set = (name, args, label, on = false) => `<button class="pill-btn ${on ? 'on' : ''}" onclick="deskSet(${html(JSON.stringify(args))})">${label}</button>`
  const line = (name, body) => `<div class="lp-row"><span>${name}</span><div>${body}</div></div>`
  bar.innerHTML = `<div class="desk-top"><div class="p-main"><strong>调整布局</strong><small>按住任意部件拖到想放的位置，松开就保存。点一下部件可以从菜单里选位置</small></div>
      <button class="btn" onclick="deskUndo()" ${desk.before.length ? '' : 'disabled'}>撤销</button><button class="btn" onclick="deskPresets()"><span>预设</span>：<span data-raw>${html(layoutNow()?.manifest.name || '')}</span></button>
      <button class="btn ${desk.more ? 'on' : ''}" onclick="desk.more=!desk.more;deskBar();placeParts()">更多</button><button class="btn btn-accent" onclick="arrange(false)">完成</button></div>
    ${desk.more ? `<div class="desk-more">
      ${line('播放栏', set('', { transport_position: 'top' }, '顶部', l.transport_position !== 'bottom') + set('', { transport_position: 'bottom' }, '底部', l.transport_position === 'bottom'))}
      ${line('侧边栏', set('', { sidebar_position: 'left' }, '左侧', l.sidebar_position !== 'right') + set('', { sidebar_position: 'right' }, '右侧', l.sidebar_position === 'right'))}
      ${line('侧边栏里的歌单', set('', { show_sidebar_playlists: !l.show_sidebar_playlists }, l.show_sidebar_playlists ? '已显示' : '已隐藏', l.show_sidebar_playlists))}
      ${line('快捷栏', set('', { show_audio_bar: !l.show_audio_bar }, l.show_audio_bar ? '已显示' : '已隐藏', l.show_audio_bar))}
      ${line('正文字号', [15, 16, 18].map(n => set('', { font_size: n }, n, n === l.font_size)).join(''))}
      ${line('歌曲行高', [['紧凑', 'compact', 42], ['标准', 'apple', 50], ['宽松', 'relaxed', 60]].map(([name, density, row_height]) => set('', { density, row_height }, name, l.density === density)).join(''))}</div>` : ''}
    <div class="desk-tray"><span>收起来的部件</span><div class="zone" data-zone="hidden" id="deskTray"></div></div>`
}
/** Sends a change and keeps what was before it, so that it can be taken back. */
async function deskSend(cmd) {
  const { slots, free, sidebar_items, sidebar_width, sidebar_position, transport_position, show_audio_bar, show_charts_shelf, show_sidebar_playlists, lists_shift, font_size, font_weight, row_height, density, cover_tint, icons, list_header, list_covers, row_parts, lyric_back, lyric_ink, lyric_clear, lyric_blur } = snap.layout
  const before = { slots, free, sidebar_items, sidebar_width, sidebar_position, transport_position, show_audio_bar, show_charts_shelf, show_sidebar_playlists, lists_shift, font_size, font_weight, row_height, density, cover_tint, icons, list_header, list_covers, row_parts, lyric_back, lyric_ink, lyric_clear, lyric_blur }
  const done = await sendCmd(cmd)
  if (done.ok) desk.before = [...desk.before.slice(-29), before]
  deskBar(); render()
  return done
}
const deskSet = layout => deskSend(arrangeCmd('set', { layout }))
async function deskUndo() {
  const layout = desk.before.pop()
  if (layout) await sendCmd(arrangeCmd('set', { layout }))
  deskBar(); render()
}
const deskMove = (part, zone, more = {}) => deskSend(arrangeCmd('move', { part, zone, ...more }))
function deskPresets() {
  const all = snap.plugins.filter(p => p.manifest.group === 'layout'), own = all.filter(p => !p.built_in)
  const use = async id => { await sendCmd({ cmd: 'activate-plugin', plugin_id: id }); desk.before = []; deskBar(); render() }
  menu('布局预设', [...all.map(p => [p.manifest.name, () => use(p.manifest.id), p.active]), null,
    ['保存为新预设…', async () => { const name = await ask('预设名称', '我的布局'); if (name?.trim()) sendCmd(arrangeCmd('save', { name: name.trim() })).then(deskBar) }],
    ['当前预设恢复默认', async () => { if (await sure('把当前预设恢复成最初的样子？')) deskSend(arrangeCmd('reset')) }],
    ...(own.length ? [['删除预设', own.map(p => [p.manifest.name, async () => {
      if (!await sure(`删除布局预设「${p.manifest.name}」？`)) return
      if (p.active) await sendCmd({ cmd: 'activate-plugin', plugin_id: 'layout.cover' })
      await sendCmd({ cmd: 'remove-user-plugin', plugin_id: p.manifest.id })
      deskBar(); render()
    }])]] : []), null,
    ['颜色和封面…', () => { arrange(false); settingsTab = 'look'; setPage('settings') }], ['编辑布局文件', () => { const id = layoutNow().manifest.id; arrange(false); editPluginById(id) }]])
}
/** The same without dragging. */
function partMenu(id) {
  if (HOME_PARTS.includes(id)) {
    const home = snap.layout.slots.home, at = home.indexOf(id)
    return menu(PART_NAMES[id], [...(at > 0 ? [['上移', () => deskMove(id, 'home', { place: at - 1 })]] : []), ...(at >= 0 && at + 1 < home.length ? [['下移', () => deskMove(id, 'home', { place: at + 1 })]] : []),
      at < 0 ? ['放回主页', () => deskMove(id, 'home')] : ['收起来', () => deskMove(id, 'hidden')]])
  }
  menu(PART_NAMES[id], [...Object.entries(ZONE_NAMES).map(([zone, name]) => [name, () => deskMove(id, zone)]), ['窗口中间（可以再拖）', () => deskMove(id, 'free', { x: 0.5, y: 0.5 })]])
}
function navMove(id, change) {
  const items = snap.layout.sidebar_items.map(i => ({ ...i }))
  change(items, items.findIndex(i => i.id === id))
  deskSet({ sidebar_items: items })
}
function navMenu(id) {
  const item = snap.layout.sidebar_items.find(i => i.id === id)
  menu(item.label, [[item.visible ? '隐藏' : '显示', () => navMove(id, (all, i) => { all[i].visible = !all[i].visible })],
    ['重命名…', async () => { const name = await ask('菜单名称', item.label); if (name?.trim()) navMove(id, (all, i) => { all[i].label = name.trim() }) }],
    ['打开这一页', () => { desk.from = id; arrange(false) }]])
}

// Dragging. The part itself shows where it would go, a copy follows the pointer.
const within = (r, x, y, by = 0) => x >= r.left - by && x <= r.right + by && y >= r.top - by && y <= r.bottom + by
const apart = (r, x, y) => Math.hypot(Math.max(r.left - x, 0, x - r.right), Math.max(r.top - y, 0, y - r.bottom))
document.addEventListener('pointerdown', e => {
  if (!desk.on || e.button || document.querySelector('dialog[open]')) return
  const grip = e.target.closest('.side-edge, .side-grip, .bar-grip')
  const part = e.target.closest('.part'), nav = e.target.closest('.nav-item[data-nav]')
  const el = grip || part || nav
  if (!el) return
  e.preventDefault()
  const kind = grip ? grip.className : part ? HOME_PARTS.includes(part.dataset.part) ? 'home' : 'part' : 'nav'
  desk.drag = { el, kind, id: part?.dataset.part || nav?.dataset.nav, x: e.clientX, y: e.clientY, moved: false, target: null }
}, true)
addEventListener('pointermove', e => {
  const d = desk.drag
  if (!d) return
  if (!d.moved) {
    if (Math.hypot(e.clientX - d.x, e.clientY - d.y) < 5) return
    d.moved = true
    document.body.classList.add('dragging')
    if (d.kind === 'side-edge') { /* the edge itself follows */ } else {
      const r = d.el.getBoundingClientRect()
      d.ghost = d.kind.endsWith('grip') ? Object.assign(document.createElement('div'), { textContent: d.kind === 'side-grip' ? '侧边栏' : '播放栏' }) : d.el.cloneNode(true)
      d.ghost.removeAttribute('style'); d.ghost.removeAttribute('data-part')
      d.ghost.className = 'ghost ' + d.ghost.className.replace(/\bhome-part\b/, 'home-ghost')
      d.ghost.style.width = d.kind.endsWith('grip') ? '' : Math.min(r.width, 420) + 'px'
      d.dx = d.kind.endsWith('grip') ? 40 : Math.min(d.x - r.left, 420); d.dy = d.kind.endsWith('grip') ? 14 : Math.min(d.y - r.top, 60)
      document.body.append(d.ghost)
      // Put away parts are chips there, but the real thing where they go.
      d.piece = d.kind === 'part' ? partOf(d.id) : d.el
      d.home = { parent: d.piece.parentElement, next: d.piece.nextSibling, style: d.piece.style.cssText }
      if (d.piece !== d.el) d.el.classList.add('held')
      d.piece.classList.add('held')
    }
  }
  if (d.ghost) d.ghost.style.transform = `translate(${e.clientX - d.dx}px,${e.clientY - d.dy}px)`
  aim(d, e.clientX, e.clientY)
})
function aim(d, x, y) {
  const shell = document.getElementById('shellRoot'), side = document.querySelector('.sidebar').getBoundingClientRect()
  if (d.kind === 'side-edge') {
    const width = Math.round(Math.max(180, Math.min(320, snap.layout.sidebar_position === 'right' ? innerWidth - x : x)))
    themeNow = ''; document.documentElement.style.setProperty('--sidebar-w', width + 'px')
    d.target = { sidebar_width: width }
    return
  }
  if (d.kind === 'side-grip') { const right = x > innerWidth / 2; shell.classList.toggle('side-right', right); d.target = { sidebar_position: right ? 'right' : 'left' }; return }
  if (d.kind === 'bar-grip') { const low = y > innerHeight / 2; shell.classList.toggle('bar-bottom', low); d.target = { transport_position: low ? 'bottom' : 'top' }; return }
  // Before the first one whose middle the pointer has not passed.
  const into = (box, name, down, tall) => {
    const rest = [...box.children].filter(c => c !== d.piece && c !== d.el && c.matches('.part, .nav-item'))
    const order = [...box.children]
    const next = tall ? rest.findIndex(c => { const r = c.getBoundingClientRect(); return y < (order.indexOf(c) < order.indexOf(d.piece) ? r.bottom - Math.min(60, r.height / 3) : r.top + Math.min(60, r.height / 3)) }) : rest.findIndex(c => { const r = c.getBoundingClientRect(); return down ? y < (r.top + r.bottom) / 2 : r.bottom < y ? false : r.top > y || x < (r.left + r.right) / 2 })
    const at = next < 0 ? rest.length : next
    d.piece.style.cssText = ''
    if (box.children[at] !== d.piece || d.piece.parentElement !== box) box.insertBefore(d.piece, rest[at] || null)
    d.target = { zone: name, place: at }
  }
  if (d.kind === 'nav') return into(document.getElementById('customSidebarNav'), 'nav', true)
  const tray = document.getElementById('deskBar').getBoundingClientRect()
  if (within(tray, x, y)) {
    if (d.el.classList.contains('chip')) { putBack(d); d.target = null } else into(zoneOf('hidden'), 'hidden', false)
    return
  }
  if (d.kind === 'home') { const box = zoneOf('home'); if (box && within(document.getElementById('stage').getBoundingClientRect(), x, y)) into(box, 'home', true, true); return }
  if (within(side, x, y)) return into(zoneOf('side'), 'side', false)
  for (const [bar, names] of [['.topbar', ['left', 'center', 'right']], ['.audio-bar:not(.hidden)', ['quick-left', 'quick-right']]]) {
    const box = document.querySelector(bar)
    if (!box || !within(box.getBoundingClientRect(), x, y)) continue
    const name = names.map(n => [apart(zoneOf(n).getBoundingClientRect(), x, y), n]).sort((a, b) => a[0] - b[0])[0][1]
    return into(zoneOf(name), name, false)
  }
  const free = document.getElementById('freeParts')
  if (d.piece.parentElement !== free) free.append(d.piece)
  const r = d.piece.getBoundingClientRect(), share = (at, size, all) => Math.max(0, Math.min(1, all > size ? at / (all - size) : 0))
  const px = share(x - Math.min(d.dx, r.width / 2), r.width, innerWidth), py = share(y - Math.min(d.dy, r.height / 2), r.height, innerHeight)
  floatAt(d.piece, px, py)
  d.target = { zone: 'free', x: +px.toFixed(4), y: +py.toFixed(4) }
}
function putBack(d) {
  if (!d.home) return
  d.piece.style.cssText = d.home.style
  d.home.parent.insertBefore(d.piece, d.home.next?.parentElement === d.home.parent ? d.home.next : null)
}
function letGo(keep) {
  const d = desk.drag
  if (!d) return
  desk.drag = null
  document.body.classList.remove('dragging')
  d.ghost?.remove()
  d.piece?.classList.remove('held'); d.el.classList.remove('held')
  document.getElementById('deskTray')?.removeAttribute('data-has')
  if (!d.moved) {
    if (keep && d.kind === 'nav') navMenu(d.id)
    else if (keep && d.id) partMenu(d.id)
    return
  }
  const t = d.target
  if (!keep || !t) { putBack(d); themeNow = ''; applyTheme(); render() }
  else if (d.kind === 'nav') navMove(d.id, (all, i) => { const [it] = all.splice(i, 1); all.splice(t.place, 0, it) })
  else if (t.zone) deskMove(d.id, t.zone, t)
  else deskSet(t)
}
addEventListener('pointerup', () => letGo(true))
addEventListener('pointercancel', () => letGo(false))
addEventListener('keydown', e => { if (e.key === 'Escape' && split.held) { e.stopImmediatePropagation(); e.preventDefault(); splitEnd(false); return }
  if (e.key === 'Escape' && desk.on && !document.querySelector('dialog[open]')) { e.stopImmediatePropagation(); desk.drag ? letGo(false) : arrange(false) } }, true)
// Nothing else reacts while parts are moved.
document.addEventListener('click', e => { if (desk.on && !e.target.closest('#deskBar, dialog, .side-foot')) { e.stopImmediatePropagation(); e.preventDefault() } }, true)

// The heading of the lists in the sidebar can be pulled up and down. The pages above it get less room, and scroll by
// themselves then, or there is more space in between. The same as `split.rs` in the window.
const split = { from: 0, base: 0, now: null, held: false }
function splitSide() {
  const nav = document.getElementById('customSidebarNav'), shift = split.now ?? snap.layout.lists_shift ?? 0, on = !!shift && snap.layout.show_sidebar_playlists
  nav.parentElement.classList.toggle('split', on)
  const height = on ? Math.max(34, splitPages(nav) + shift) + 'px' : ''
  if (nav.style.height !== height) nav.style.height = height
}
const splitPages = nav => { const last = [...nav.children].reverse().find(c => c.offsetHeight); return last ? last.offsetTop + last.offsetHeight - nav.firstElementChild.offsetTop : 0 }
const splitAway = () => { const nav = document.getElementById('customSidebarNav'); return nav.parentElement.classList.contains('split') ? nav.offsetHeight - splitPages(nav) : 0 }
const splitKeep = shift => { const cmd = arrangeCmd('set', { layout: { lists_shift: Math.round(shift) } }); return desk.on ? deskSend(cmd) : sendCmd(cmd) }
document.addEventListener('pointerdown', e => {
  const head = e.button || document.querySelector('dialog[open]') ? null : e.target.closest('.split-grip')
  if (!head || e.target.closest('button')) return
  e.preventDefault()
  Object.assign(split, { from: e.clientY, base: splitAway(), held: head })
  head.classList.add('held')
})
addEventListener('pointermove', e => {
  if (!split.held || split.now === null && Math.abs(e.clientY - split.from) < 4) return
  const to = split.base + e.clientY - split.from
  split.now = Math.abs(to) < 6 ? 0 : to
  splitSide()
})
async function splitEnd(keep) {
  if (!split.held) return
  split.held.classList.remove('held'); split.held = false
  // What there was no room for is not kept.
  if (keep && split.now !== null) {
    const mine = split.now = splitAway()
    await splitKeep(mine)
    // Pulled again meanwhile.
    if (split.held || split.now !== mine) return
  }
  split.now = null
  splitSide()
}
addEventListener('pointerup', () => splitEnd(true))
addEventListener('pointercancel', () => splitEnd(false))
document.addEventListener('dblclick', e => { if (e.target.closest('.split-grip') && !e.target.closest('button')) splitKeep(0) })

/** The parts whose look depends on the state. */
const partHtml = (id, body) => { const p = partOf(id); if (p.shown !== body) { p.shown = body; p.innerHTML = body } }
/** What turns the sleep timer off. Nothing when it is off already, 0 seconds when only this song is left. */
const sleepOff = () => {
  const rest = snap.playback.sleep_timer_rem_sec
  return rest == null ? '' : rest ? `剩余 ${Math.ceil(rest / 60)} 分，选此关闭` : '播完这首就停止，选此关闭'
}
function drawParts() {
  const s = snap, pb = s.playback, off = sleepOff(), rest = pb.sleep_timer_rem_sec
  partHtml('sound', soundBar(s.sound) || '<span class="p-note">音效已停用</span>')
  // Choosing what is chosen already tells nothing, so the chosen one is always one that is not in the list.
  partHtml('sleep', iconSelect(line('<circle cx="12" cy="13" r="7.500"/><path d="M12 9v4l2.500 2M9.500 2.500h5"/>'), `<select class="tb-select" title="定时停止播放" onchange="setSleep(+this.value);this.value=''"><option value="" selected hidden>定时停止</option>${off ? `<option value="0">${off}</option>` : ''}
    ${[15, 30, 60, 90].map(n => `<option value="${n}">${n} 分钟后暂停</option>`).join('')}<option value="-1">其他时间…</option></select>`, !!off, rest ? `${Math.ceil(rest / 60)} 分` : ''))
  partHtml('output', soundPlace())
  const extra = pb.speed_percent !== 100 || rest != null
  partHtml('more', `<button class="btn icon-btn ${extra ? 'on' : ''}" data-pop="bar" title="播放速度、定时停止、音效" aria-label="更多控制" onclick="showPop('bar',event)">${line('<path d="M5 7.500h8M17 7.500h2M5 16.500h2M11 16.500h8"/><circle cx="15" cy="7.500" r="2"/><circle cx="9" cy="16.500" r="2"/>')}</button>`)
  partHtml('mode', `<button class="btn icon-btn ${[2, 3].includes(pb.active_mode_idx) ? 'on' : ''}" ${modeKey()}</button>`)
  partHtml('mcp', `<button class="pill-btn ${s.mcp_enabled ? 'pill-mcp' : ''}" onclick="settingsTab='link';setPage('settings')">${s.mcp_enabled ? '● MCP 就绪' : 'MCP 停用'}</button>`)
  partHtml('lyrics', `<button class="btn ${pb.desktop_lyrics_open ? 'on' : ''}" title="在电脑桌面上显示歌词" onclick="sendCmd({cmd:'toggle-desktop-lyrics'})">${LYRICS_ICON}<span>桌面词</span></button>`)
  partHtml('queue', `<button class="btn list-btn ${queueBox.open ? 'on' : ''}" title="正在播放的列表" aria-expanded="${queueBox.open}" onclick="showQueue(!queueBox.open)">${LIST_ICON}<span>播放列表</span>${pb.queue_count ? `<b>${pb.queue_count}</b>` : ''}</button>`)
}
const LYRICS_ICON = '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3.500" y="5" width="17" height="12" rx="3"/><path d="M7 9.500h6M7 13h10M9 20.500h6"/></svg>'
const LIST_ICON = '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h11M4 12h7M4 18h7M18.500 17.500V7l3 1.500"/><circle cx="16.500" cy="17.500" r="2"/></svg>'

// What plays and what follows, in a panel beside the page.
const queueBox = { open: false, key: '', first: null, count: 100, data: null, seen: '', find: '' }
const queueCmd = (op, args = {}) => ({ cmd: 'queue', action: { op, ...args } })
function showQueue(on) {
  Object.assign(queueBox, { open: on, key: '', first: null, count: 100, seen: '', find: '' })
  const box = document.getElementById('queuePanel')
  box.hidden = !on
  if (on) { box.innerHTML = '<p class="p-note" style="padding:16px">正在加载…</p>'; drawQueue() } else render()
}
function findQueued(words) {
  Object.assign(queueBox, { find: words.trim(), key: '', first: null, count: 100, seen: '' })
  drawQueue()
}
async function drawQueue() {
  if (!queueBox.open || queueBox.drag) return
  const p = snap.playback, key = JSON.stringify([p.list, p.queue_count, p.current_track?.id, p.playing, queueBox.first, queueBox.count, queueBox.find])
  if (key === queueBox.key) return
  queueBox.key = key
  // Moves on with the music until somebody looks further.
  const q = queueBox.data = await (await fetch(`/api/queue?count=${queueBox.find ? 500 : queueBox.count}${queueBox.find ? '&find=' + encodeURIComponent(queueBox.find) : ''}${queueBox.first === null ? '' : '&first=' + queueBox.first}`)).json()
  if (!queueBox.open || queueBox.drag || key !== queueBox.key) return
  const box = document.getElementById('queuePanel'), list = box.querySelector('.q-list'), top = list?.scrollTop || 0
  const playing = p.current_track?.id
  const line = (t, i, cmd, away, now) => `<div class="q-row ${now ? 'cur' : ''}" data-id="${html(t.id)}" data-place="${cmd.action.place ?? i - 1}" ${cmd.action.op === 'play' ? '' : 'data-later'} data-cmd="${html(JSON.stringify(cmd))}"><span class="q-no">${GRIP_ICON}<b>${now ? (p.playing ? '▶' : '❚❚') : i}</b></span><div class="p-main"><strong data-raw>${html(t.title)}</strong><small data-raw>${html(t.artist)}</small></div>
    <span class="t-time">${t.duration_sec ? fmtSec(t.duration_sec) : ''}</span><button class="icon-mini" title="从播放列表移除" aria-label="从播放列表移除" data-cmd="${html(JSON.stringify(away))}">${ICONS.remove}</button></div>`
  const end = q.first + q.songs.length, finds = queueBox.find, placeOf = i => q.places ? q.places[i] : q.first + i
  const head = `<div class="q-head"><div class="p-main"><strong>播放列表</strong><small>${q.total} 首 · ${html(snap.playback_modes[p.active_mode_idx] || '')}</small></div><button class="icon-mini" title="关闭" aria-label="关闭" onclick="showQueue(false)">${ICONS.remove}</button></div>${finds || q.total + q.later.length > 1 ? `<div class="q-find">${findBox('queue', finds, '搜索播放列表')}</div>` : ''}`
  const body = `<div class="q-list ${finds ? 'finds' : ''}">
    ${!finds && q.now === null && p.current_track ? `<div class="q-sec">正在播放</div><div class="q-row cur"><span class="q-no">${p.playing ? '▶' : '❚❚'}</span><div class="p-main"><strong data-raw>${html(p.current_track.title)}</strong><small data-raw>${html(p.current_track.artist)}</small></div></div>` : ''}
    ${q.later.length ? `<div class="q-sec"><span>下一首播放</span><button class="link-btn" onclick="clearList('native:queue',${q.later.length})">清空</button></div>${q.later.map((t, i) => line(t, i + 1, queueCmd('play-later', { track_id: t.id }), queueCmd('remove-later', { track_id: t.id }), false)).join('')}` : ''}
    ${q.title && q.total && (!finds || q.songs.length) ? `<div class="q-sec"><span data-raw>${html(q.title)}</span></div>` : ''}
    ${q.first && !finds ? `<button class="q-more" onclick="moreQueue(-100)">前面还有 ${q.first} 首</button>` : ''}
    ${q.songs.map((t, i) => [t, placeOf(i)]).map(([t, at]) => line(t, at + 1, queueCmd('play', { place: at, track_id: t.id }), queueCmd('remove', { place: at, track_id: t.id }), at === q.now)).join('') || (q.later.length ? '' : finds ? '<p class="p-note" style="padding:12px 16px">播放列表里没有找到</p>' : '<p class="p-note" style="padding:12px 16px">播放一首歌或一个歌单后，这里显示接下来的歌曲</p>')}
    ${finds ? q.found > q.songs.length ? `<p class="p-note" style="padding:12px 16px">只显示前 ${q.songs.length} 首，多写几个字可以找得更准</p>` : '' : end < q.total ? `<button class="q-more" onclick="moreQueue(100)">后面还有 ${q.total - end} 首</button>` : ''}</div>`
  // The field stays while somebody types there.
  if (box.contains(document.activeElement) && document.activeElement.matches('.find-box input')) box.querySelector('.q-list').outerHTML = body
  else box.innerHTML = head + body
  const now = box.querySelector('.q-row.cur'), fresh = box.querySelector('.q-list')
  // Another song comes into view, otherwise the list stays where it was.
  if (finds) fresh.scrollTop = queueBox.seen === playing ? top : 0
  else if (now && queueBox.seen !== playing && queueBox.first === null) fresh.scrollTop = Math.max(0, now.offsetTop - fresh.clientHeight / 3)
  else fresh.scrollTop = queueBox.lift ? top + (fresh.scrollHeight - queueBox.lift) : top
  queueBox.seen = playing; queueBox.lift = 0
}
const GRIP_ICON = '<svg class="q-grip" width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><path d="M4 7h16v2H4zM4 11h16v2H4zM4 15h16v2H4z"/></svg>'

// The order is changed by dragging: with the mouse anywhere on a song, with a finger at its grip.
const queuePanel = document.getElementById('queuePanel')
queuePanel.addEventListener('pointerdown', e => {
  const row = e.target.closest('.q-row[data-place]')
  // What was found is not all there is, so it has no order to change.
  if (!row || e.button || queueBox.drag || queueBox.find || e.target.closest('button') || e.pointerType !== 'mouse' && !e.target.closest('.q-no')) return
  const list = row.parentElement, rows = [...list.querySelectorAll('.q-row[data-place]')].filter(r => ('later' in r.dataset) === ('later' in row.dataset))
  queueBox.drag = { row, list, rows, at: rows.indexOf(row), to: rows.indexOf(row), pointer: e.pointerId, from: e.clientY + list.scrollTop, y: e.clientY, start: e.clientY, tops: rows.map(r => r.offsetTop) }
})
function dragRow() {
  const d = queueBox.drag, by = d.y + d.list.scrollTop - d.from, step = d.tops.length > 1 ? d.tops[1] - d.tops[0] : 1
  d.to = Math.max(0, Math.min(d.rows.length - 1, Math.round((d.tops[d.at] + by - d.tops[0]) / step)))
  d.row.style.transform = `translateY(${Math.max(d.tops[0] - d.tops[d.at] - 12, Math.min(d.tops.at(-1) - d.tops[d.at] + 12, by))}px)`
  d.rows.forEach((r, i) => { if (i !== d.at) r.style.transform = i > d.at && i <= d.to ? `translateY(${-step}px)` : i < d.at && i >= d.to ? `translateY(${step}px)` : '' })
}
// Near an edge the list goes on by itself, faster the nearer.
function dragOn() {
  const d = queueBox.drag
  if (!d?.on) return
  const r = d.list.getBoundingClientRect(), near = 44, up = r.top + near - d.y, down = d.y - (r.bottom - near), was = d.list.scrollTop
  if (up > 0 || down > 0) { d.list.scrollTop += up > 0 ? -Math.min(up, near) / 4 : Math.min(down, near) / 4; if (d.list.scrollTop !== was) dragRow() }
  requestAnimationFrame(dragOn)
}
addEventListener('pointermove', e => {
  const d = queueBox.drag
  if (!d || e.pointerId !== d.pointer || d.done) return
  d.y = e.clientY
  if (!d.on) {
    if (Math.abs(d.y - d.start) < 5) return
    d.on = true
    d.row.setPointerCapture(d.pointer)
    d.list.classList.add('moving'); d.row.classList.add('held')
    dragOn()
  }
  dragRow()
})
async function dropRow(keep) {
  const d = queueBox.drag
  if (!d || d.done) return
  if (!d.on) { queueBox.drag = null; return }
  d.on = false; d.done = true
  // Letting go is no click on the song.
  const still = e => { e.stopPropagation(); e.preventDefault() }
  addEventListener('click', still, true); setTimeout(() => removeEventListener('click', still, true))
  if (!keep) d.to = d.at
  d.rows.forEach((r, i) => { if (!keep && i !== d.at) r.style.transform = '' })
  d.row.classList.add('down'); d.row.style.transform = d.to === d.at ? '' : `translateY(${d.tops[d.to] - d.tops[d.at]}px)`
  const wait = new Promise(r => setTimeout(r, 170)), { id } = d.row.dataset, place = +d.row.dataset.place, to = +d.rows[d.to].dataset.place
  if (to !== place) await sendCmd('later' in d.row.dataset ? queueCmd('move-later', { track_id: id, to }) : queueCmd('move', { place, track_id: id, to })).catch(() => {})
  await wait
  queueBox.drag = null; queueBox.key = ''
  d.list.classList.remove('moving'); d.row.classList.remove('held', 'down'); d.rows.forEach(r => { r.style.transform = '' })
  drawQueue()
}
addEventListener('pointerup', e => { if (e.pointerId === queueBox.drag?.pointer) dropRow(true) })
addEventListener('pointercancel', e => { if (e.pointerId === queueBox.drag?.pointer) dropRow(false) })
addEventListener('keydown', e => { if (e.key === 'Escape' && queueBox.drag?.on) { e.stopImmediatePropagation(); e.preventDefault(); dropRow(false) } }, true)
queuePanel.addEventListener('contextmenu', e => {
  const row = e.target.closest('.q-row[data-place]')
  if (!row) return
  e.preventDefault()
  const { id } = row.dataset, place = +row.dataset.place, q = queueBox.data, later = 'later' in row.dataset
  const to = n => () => sendCmd(later ? queueCmd('move-later', { track_id: id, to: n }) : queueCmd('move', { place, track_id: id, to: n }))
  const last = (later ? q.later.length : q.total) - 1, now = q.now, song = later ? q.later[place] : q.songs[q.places ? q.places.indexOf(place) : place - q.first], fixed = later && queueBox.find
  menu('', [['播放', () => sendCmd(later ? queueCmd('play-later', { track_id: id }) : queueCmd('play', { place, track_id: id }))],
    ...(!later && now !== null && place !== now && place !== now + 1 ? [['移到下一首', to(place < now ? now : now + 1)]] : []),
    ...(place > 0 && !fixed ? [['移到最前', to(0)]] : []), ...(place < last && !fixed ? [['移到最后', to(last)]] : []), ...(pluginOn('library.native-sqlite') ? [['添加到歌单', targets([id], false, '')]] : []), null,
    ['从播放列表移除', () => sendCmd(later ? queueCmd('remove-later', { track_id: id }) : queueCmd('remove', { place, track_id: id }))]],
  { head: song && { cover: song.cover, i: place, title: song.title, note: song.artist } })
})
function moreQueue(by) {
  const q = queueBox.data, list = document.querySelector('.q-list'), first = by < 0 ? Math.max(0, q.first + by) : q.first
  queueBox.lift = by < 0 ? list.scrollHeight : 0
  Object.assign(queueBox, { first, count: Math.min(500, by < 0 ? q.songs.length + q.first - first : q.songs.length + by) })
  // Only so much at a time: the far end goes when the window is full.
  if (q.songs.length === 500 && by > 0) queueBox.first = Math.min(q.total - 500, q.first + 100)
  drawQueue()
}

// Songs of a list of the user in another order: with the mouse anywhere on a row, with a finger at its grip.
// Rows come and go while a long list slides, so songs are known by their names here, and never by their rows.
let sorting = null
const sortable = () => page === 'library' && snap.tracks.length > 1 && /^native:(?!history$)/.test(snap.active_playlist_id)
/** One grip for all rows, where fingers move them. */
const stripped = () => sortable() && (narrow.matches || carView() && document.documentElement.classList.contains('drive') || matchMedia('(hover: none)').matches)
const rowAt = y => [...sortStage.querySelectorAll('.track-row[data-id]')].find(r => { const q = r.getBoundingClientRect(); return y >= q.top && y < q.bottom })
/** The songs go to the place `at` among the others that are seen. Those a filter hides stay behind the one before them. */
function sendSorted(ids, at) {
  const all = snap.tracks.map(t => t.id), moving = new Set(ids), rest = all.filter(id => !moving.has(id))
  at = Math.min(at, rest.length)
  const then = rest.slice(0, at).concat(ids, rest.slice(at))
  if (!rest.length || then.every((id, i) => id === all[i])) return
  return sendCmd(listsCmd('place', { track_ids: ids, ...(at ? { after: rest[at - 1] } : { before: rest[0] }) }))
}
const sortStage = document.getElementById('stage')
sortStage.addEventListener('pointerdown', e => {
  const grip = e.target.closest('.t-grips'), row = grip ? rowAt(e.clientY) : e.target.closest('.sortable .track-row[data-id]')
  if (!row || e.button || sorting || e.ctrlKey || e.metaKey || e.shiftKey || e.target.closest('.t-tools')) return
  if (e.pointerType !== 'mouse' && !grip && !e.target.closest('.t-grip')) return
  const { id } = row.dataset
  sorting = { id, list: snap.active_playlist_id, ids: picked.ids.has(id) ? chosen() : [id], pointer: e.pointerId, y: e.clientY, start: e.clientY, x: row.getBoundingClientRect(), grip: e.clientY - row.getBoundingClientRect().top, row, mouse: e.pointerType === 'mouse' }
})
// The grip lies over the rows. What is no dragging is for the one below.
for (const type of ['click', 'contextmenu']) sortStage.addEventListener(type, e => {
  if (!e.target.closest('.t-grips')) return
  e.preventDefault(); rowAt(e.clientY)?.dispatchEvent(new MouseEvent(type, e))
})
// How much of the page can be seen: bars lie over its lower end.
function sortRoom() {
  const r = sortStage.getBoundingClientRect(), x = (r.left + r.right) / 2
  const low = Math.min(r.bottom, innerHeight)
  // Between two bars a strip of the page can be seen, which is no room.
  let end = low
  for (let y = low - 2; y > r.top + 120 && end - y < 50; y -= 6) {
    const on = document.elementFromPoint(x, y)
    if (!on || !sortStage.contains(on) || on.closest('.pick-bar')) end = y - 6
  }
  return { top: Math.max(0, r.top), bottom: end }
}
function beginSort() {
  const d = sorting, held = d.held = document.createElement('div'), t = snap.tracks.find(t => t.id === d.id)
  d.on = true
  // The page itself holds the pointer: the row may be gone by the time the list has moved on.
  try { sortStage.setPointerCapture(d.pointer) } catch {}
  d.room = sortRoom()
  held.className = 'sort-held'; held.style.width = Math.min(420, d.x.width - 12) + 'px'
  held.innerHTML = `${d.row.firstElementChild.outerHTML}<div><div class="t-name"><span data-raw>${html(t.title)}</span></div><div class="t-sub" data-raw>${html(t.artist)}</div></div>${d.ids.length > 1 ? `<b>${d.ids.length} 首</b>` : ''}`
  d.line = document.createElement('div'); d.line.className = 'sort-line'; d.line.style.width = d.x.width - 8 + 'px'
  document.body.append(d.line, held)
  document.documentElement.classList.add('sorting')
  sortOn()
}
function drawSort() {
  const d = sorting, rows = [...sortStage.querySelectorAll('.track-row[data-id]')]
  if (!rows.length) return
  const top = rows[0].getBoundingClientRect().top, high = (rows[rows.length - 1].getBoundingClientRect().bottom - top) / rows.length
  const y = Math.max(d.room.top, Math.min(d.room.bottom, d.y)), gap = Math.max(0, Math.min(rows.length, Math.round((y - top) / high)))
  d.next = rows.slice(gap).map(r => r.dataset.id); d.before = rows.slice(0, gap).map(r => r.dataset.id)
  d.line.style.transform = `translate(${d.x.left + 4}px, ${Math.max(d.room.top, Math.min(d.room.bottom - 3, top + gap * high - 1))}px)`
  d.held.style.transform = `translate(${d.x.left + 6}px, ${Math.max(d.room.top - 8, Math.min(d.room.bottom - high + 8, d.y - d.grip))}px)`
}
// Near an edge the page goes on by itself, faster the nearer.
function sortOn() {
  const d = sorting
  if (!d?.on || d.done) return
  const near = 56, up = d.room.top + near - d.y, down = d.y - (d.room.bottom - near)
  if (up > 0 || down > 0) sortStage.scrollTop += up > 0 ? -Math.min(up, near) / 4 : Math.min(down, near) / 4
  drawSort()
  requestAnimationFrame(sortOn)
}
addEventListener('pointermove', e => {
  const d = sorting
  if (!d || e.pointerId !== d.pointer || d.done) return
  d.y = e.clientY
  if (!d.on && Math.abs(d.y - d.start) >= 5) beginSort()
})
async function dropSort(keep) {
  const d = sorting
  if (!d || d.done) return
  if (!d.on) { sorting = null; return }
  d.done = true
  // Letting go is no click on the song.
  const still = e => { e.stopPropagation(); e.preventDefault() }
  addEventListener('click', still, true); setTimeout(() => removeEventListener('click', still, true))
  // The place is known by the songs around it. What lies beyond those that are drawn did not move.
  let at = -1
  if (keep && d.next && d.list === snap.active_playlist_id) {
    drawSort()
    const moving = new Set(d.ids), rest = snap.tracks.map(t => t.id).filter(id => !moving.has(id)), here = ids => ids.find(id => !moving.has(id) && rest.includes(id))
    const last = here(d.before.reverse()), next = here(d.next)
    at = last !== undefined ? rest.indexOf(last) + 1 : next !== undefined ? rest.indexOf(next) : -1
  }
  sorting = { done: true }
  d.held.remove(); d.line.remove(); document.documentElement.classList.remove('sorting')
  try { if (at >= 0) await sendSorted(d.ids, at) } finally { sorting = null; render() }
}
addEventListener('pointerup', e => { if (e.pointerId === sorting?.pointer) dropSort(true) })
addEventListener('pointercancel', e => { if (e.pointerId === sorting?.pointer) dropSort(false) })
addEventListener('blur', () => dropSort(false))
addEventListener('keydown', e => { if (e.key === 'Escape' && sorting?.on) { e.stopImmediatePropagation(); e.preventDefault(); dropSort(false) } }, true)
// Holding the grip for long is no wish for the menu.
document.addEventListener('contextmenu', e => { if (sorting && (sorting.on || !sorting.mouse)) { e.stopPropagation(); e.preventDefault() } }, true)

// How the list goes on, in the order of the player.
const modeIcon = body => (size = 20) => `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`
const LOOP = '<path d="M4.500 11V9.500A3.500 3.500 0 0 1 8 6h11M16.500 3 19.500 6l-3 3M19.500 13v1.500A3.500 3.500 0 0 1 16 18H5M7.500 21l-3-3 3-3"/>'
const MODE_ICONS = [modeIcon('<path d="M4 7h16M4 12h16M4 17h10M17 14.500l3 2.500-3 2.500"/>'), modeIcon(LOOP), modeIcon('<path d="M3.500 7H6c5.500 0 6.500 10 12 10h2M3.500 17H6c1.900 0 3.200-1.200 4.200-2.700M13.800 9.700C14.800 8.200 16.100 7 18 7h2M17.500 4 20.500 7l-3 3M17.500 14l3 3-3 3"/>'),
  modeIcon(LOOP + '<path d="M11 10.500l1.500-1v5"/>'), modeIcon('<path d="M4 7h16M4 12h9M4 17h9"/><rect x="16" y="13" width="5" height="5" rx="1.200"/>')]
/** A list to choose from that shows as one picture. */
const iconSelect = (icon, select, on = false, words = '') => `<span class="tb-icon ${on ? 'on' : ''}">${icon}${words ? `<b>${html(words)}</b>` : ''}${select}</span>`
/** Sliders show how far they are. */
const paintRange = r => {
  const at = (r.value - r.min) / ((r.max || 100) - r.min || 1) * 100 + '%'
  if (r.classList.contains('drawn') && r.style.getPropertyValue('--at') === at) return
  r.classList.add('drawn'); r.style.setProperty('--at', at)
}
const paintRanges = () => document.querySelectorAll('.vol-range, .s-row input[type=range], .fx-row input[type=range], .key-pop input[type=range]').forEach(paintRange)
document.addEventListener('input', e => { if (e.target.classList?.contains('drawn')) paintRange(e.target) })
// The whole list at once.
const playAll = (n = 1, list_id = '') => n ? `<button class="btn btn-accent play-all" title="播放全部" data-cmd="${html(JSON.stringify({ cmd: 'play-all', shuffle: false, list_id }))}">${PLAY_ICON}播放全部</button><button class="btn play-all shuffle-all" title="随机播放" data-cmd="${html(JSON.stringify({ cmd: 'play-all', shuffle: true, list_id }))}">${MODE_ICONS[2]('15')}随机播放</button>` : ''
const PLAY_ICON = '<svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor"><path d="M7 4.500v15L20 12z"/></svg>'
const playOver = cmd => `<button class="play-over" title="播放全部" aria-label="播放全部" data-cmd="${html(JSON.stringify({ ...cmd, play: true }))}">${PLAY_ICON.replace('width="12" height="12"', 'width="18" height="18"')}</button>`

// Browsers that make a list as wide as its longest entry leave a hole behind the short ones.
const inkOf = (el, pen = inkOf.pen ||= document.createElement('canvas').getContext('2d')) => { const c = getComputedStyle(el); pen.font = `${c.fontWeight} ${c.fontSize} ${c.fontFamily}`; return pen.measureText(el.options[el.selectedIndex]?.text || '').width }
const trimSelects = () => { if (!CSS.supports('field-sizing', 'content')) for (const el of document.querySelectorAll('.topbar .tb-select, .audio-bar .tb-select')) if (!el.closest('.tb-icon')) { const wide = Math.ceil(inkOf(el)) + 43 + 'px'; if (el.style.width !== wide) el.style.width = wide } }
/** Leaves out what does not fit beside the song, so that the bar stays one line. While parts are moved all of them are there. */
let barFits = ''
function fitBar() {
  const bar = document.querySelector('.topbar'), cut = n => { bar.classList.toggle('snug', n >= 0); for (let i = 1; i <= 6; i++) bar.classList.toggle('cut' + i, i <= n) }
  if (matchMedia('(max-width: 760px)').matches || document.documentElement.classList.contains('car') || desk.on) { cut(-1); barFits = ''; return }
  trimSelects()
  const now = [bar.clientWidth, document.querySelector('.shell').className, ...[...bar.querySelectorAll('.part, .own-in')].map(p => `${p.dataset.part}${p.dataset.part === 'now' ? '' : p.querySelector('select') ? p.querySelector('select').value : p.textContent}`)].join()
  if (now === barFits) return
  barFits = now
  // WebKit before 16 keeps the width a part had while its slider floated. Another kind of box makes it measure anew.
  cut(0); const inner = [bar, ...bar.querySelectorAll('.zone, .part')].map(el => [el, el.style.display]).filter(([, was]) => was !== 'none')
  for (const anew of [true, false]) { for (const [el, was] of inner) el.style.display = anew ? 'block' : was; bar.offsetWidth }
  for (let n = 0; n <= 6; n++) { cut(n); if (bar.scrollWidth <= bar.clientWidth) return }
  // More parts than any width has room for: two lines after all.
  cut(-1)
}
// With the next picture: a new size from within would make the observer complain that it never ends.
let fitDue = 0
new ResizeObserver(([e]) => { fitDue = fitDue || requestAnimationFrame(() => { fitDue = 0; fitBar(); document.documentElement.style.setProperty('--bar-h', Math.ceil(e.target.getBoundingClientRect().height) + 'px') }) }).observe(document.querySelector('.topbar'))
