// The page inside the app of a phone, a tablet or a car, and the view for driving.
// The app answers with `phoneSays`, `phoneEdges` and `phoneBack`, see apps/lx-mobile.
const onPhone = () => ['android', 'ios'].includes(snap?.system)
const html0 = document.documentElement
html0.classList.toggle('light', /Android|LXMusicCar|Tesla|QtCarBrowser/.test(navigator.userAgent))

// Held sideways a phone has no room above and below the list, and in a car everything has to be big.
const byFinger = /LXMusicApp/.test(navigator.userAgent) && /Android|iPhone|iPad/.test(navigator.userAgent)
// The keyboard of an iPhone lies over the page and does not make it smaller. What is asked stays above it.
{
  const seen = window.visualViewport, above = () => {
    const keys = seen.scale > 1.01 ? 0 : Math.max(0, Math.round(innerHeight - seen.height - seen.offsetTop))
    document.documentElement.style.setProperty('--keys', (keys > 80 ? keys : 0) + 'px')
  }
  if (seen) for (const kind of ['resize', 'scroll']) seen.addEventListener(kind, above)
}
// The keyboard of Android makes the page lower, and the bars at the bottom came up with it, over what is typed into.
// They go while it is open, and what is typed into comes to the middle.
const textField = e => e?.matches?.('textarea, input:not([type=range]):not([type=checkbox]):not([type=radio]):not([type=button]):not([type=file])')
function typing(on) {
  html0.classList.toggle('typing', on)
  const field = document.activeElement
  if (on && textField(field) && field.closest('.stage')) requestAnimationFrame(() => field.scrollIntoView({ block: 'center' }))
}
{
  // The app tells of the keyboard, see `phoneEdges`. Some browsers only make the page lower. A finger on a button takes
  // the focus before it presses, and nothing may move under it: so the bars wait a little before they come back.
  const tall = {}, room = () => tall[innerWidth] = Math.max(tall[innerWidth] || 0, innerHeight), was = () => html0.classList.contains('typing')
  // A picture behind the page keeps its size while the keyboard is open, see `.typing` in the styles.
  const ground = () => html0.style.setProperty('--ground', room() + 'px')
  ground(); addEventListener('resize', ground)
  addEventListener('resize', () => typing(byFinger ? was() : room() - innerHeight > 120 && (was() || textField(document.activeElement) && matchMedia('(hover: none)').matches)))
  if (!byFinger) addEventListener('focusout', () => setTimeout(() => { if (was() && !textField(document.activeElement)) typing(false) }, 600))
}
// An iPhone or iPad makes the whole page bigger when a finger goes into a field with small letters, and leaves it so.
const apple = /iPhone|iPad|iPod/.test(navigator.userAgent) || /Macintosh/.test(navigator.userAgent) && navigator.maxTouchPoints > 1
if (apple) document.querySelector('meta[name=viewport]').content += ', maximum-scale=1'
const flat = matchMedia('(orientation: landscape) and (min-width: 560px)'), low = matchMedia('(max-height: 500px)' + (byFinger ? '' : ' and (hover: none)'))
// Boards made for cars often tell of a mouse that nobody has. In the app the styles for fingers always count.
if (byFinger && !matchMedia('(hover: none)').matches) {
  const turn = rules => {
    for (const rule of rules) {
      const text = rule.media ? rule.media.mediaText : ''
      if (text.includes('hover: hover')) rule.media.mediaText = 'not all'
      else if (text.includes('hover: none')) rule.media.mediaText = text.replace(/\(hover: none\) and /, '').replace(/ and \(hover: none\)/, '').replace('(hover: none)', 'all')
    }
  }
  for (const sheet of document.styleSheets) turn(sheet.cssRules)
}
// A browser in a car can be told with ?car, which the page keeps for as long as it is open.
if (new URLSearchParams(location.search).has('car')) sessionStorage.setItem('car', '1')
const inCar = /LXMusicCar|Tesla|QtCarBrowser/.test(navigator.userAgent) || sessionStorage.getItem('car') === '1'
const carWanted = () => pluginOn('integration.car') && (snap.options.car === 'on' || snap.options.car === 'auto' && inCar)
const carView = () => html0.classList.contains('car')
/** Little room: the sidebar comes in from the side, and the bar has the song and its buttons only. */
const compact = () => narrow.matches || carView()
const desktopLyrics = () => !compact() && !onPhone() && !apple && !inCar && !carWanted() && !/Android|Mobile/.test(navigator.userAgent)
function phoneLook() {
  const drive = carWanted(), side = flat.matches && (drive || low.matches)
  html0.classList.toggle('on-phone', onPhone())
  html0.classList.toggle('android', snap?.system === 'android')
  html0.classList.toggle('drive', drive)
  // The app is the only way in.
  if (onPhone()) document.getElementById('sideSwitch').hidden = true
  if (side === carView()) return
  html0.classList.toggle('car', side)
  openNav(false)
}
for (const m of [flat, low]) m.addEventListener('change', () => { if (snap) render() })
/** Bars and holes of the screen, as the app measured them, and on Android how high the keyboard is. */
function phoneEdges(...edges) {
  ['top', 'right', 'bottom', 'left'].forEach((side, i) => html0.style.setProperty('--safe-' + side, edges[i] + 'px'))
  if (edges.length > 4) typing(edges[4] > 0)
}

// What the system lets an app do only after the user agreed.
const asks = {}
const phoneNeeds = what => !onPhone() || !inApp ? Promise.resolve(true) : new Promise(done => {
  (asks[what] ??= []).push(done)
  if (asks[what].length === 1) fetch('/api/window?do=need-' + what, { method: 'POST' }).catch(() => phoneSays(what, false))
})
function phoneSays(what, ok) {
  // An older system knows one question for all files.
  for (const name of what === 'files' ? ['files', 'all-files'] : [what]) for (const done of asks[name]?.splice(0) || []) done(ok)
}
const REFUSED = { save: '没有存储权限，请在系统设置里允许', package: '没有存储权限，请在系统设置里允许', microphone: '没有麦克风权限，请在系统设置里允许', overlay: '没有悬浮窗权限，请在系统设置里允许', files: '没有读取音乐的权限，请在系统设置里允许', 'all-files': '没有读取文件的权限，请在系统设置里允许' }
// Until Android 10 the folder for downloads and recordings is closed as well.
const oldFiles = /Android ([5-9]|10)\b/.test(navigator.userAgent)
/** The permissions that a command has no use without. */
const needsOf = p => [needOf(p), oldFiles && snap.system === 'android' && (p.cmd === 'record' && ['start', 'toggle'].includes(p.action.op) && !snap.record.on || p.cmd === 'download' && ['add', 'start', 'convert', 'retry-conversion'].includes(p.action.op)) && 'save'].filter(Boolean)
function needOf({ cmd, action: a }) {
  if (cmd === 'recognize' && a.op === 'start' || cmd === 'record' && (a.op === 'test' && a.on || ['start', 'toggle'].includes(a.op) && !snap.record.on && snap.record.settings.what !== 'music')) return 'microphone'
  if (snap.system === 'android' && (cmd === 'toggle-desktop-lyrics' && !snap.playback.desktop_lyrics_open || cmd === 'desktop-lyric' && a.op === 'show' && a.on)) return 'overlay'
}
async function phoneMay(what) {
  if (!what || await phoneNeeds(what === 'save' ? 'files' : what)) return true
  toast(say(REFUSED[what]))
  return false
}

// A finger on a slider. Until it lets go nothing may draw the page again or move the slider, or the browser
// thinks that nothing was changed and forgets the touch.
let fingerOn = null
document.addEventListener('pointerdown', e => { fingerOn = e.pointerType !== 'mouse' && e.target.matches?.('input[type=range]') ? e.target : null }, true)
for (const kind of ['pointerup', 'pointercancel']) document.addEventListener(kind, () => {
  const bar = fingerOn
  // The new value is told after this.
  if (bar) setTimeout(() => { if (fingerOn === bar) { fingerOn = null; render() } }, 60)
}, true)

// The cover and the words lie side by side: a finger that goes across changes from one to the other, as the button does.
{
  let from = null, down = false
  const still = 'input, select, .menu, dialog, .sing-keys, .find, .talk, .lyr-top'
  document.addEventListener('touchstart', e => {
    const t = e.touches[0]
    from = e.touches.length === 1 && page === 'lyrics' && narrow.matches && !carView() && e.target.closest?.('.lyr') && !e.target.closest(still) ? [t.clientX, t.clientY, Date.now()] : null
    down = !!from && !e.target.closest('.lyr-lines, .lyr-play, .now')
  }, { passive: true })
  document.addEventListener('touchend', e => {
    if (!from || e.touches.length) return
    const t = e.changedTouches[0], x = t.clientX - from[0], y = t.clientY - from[1], quick = Date.now() - from[2] < 800
    from = null
    // Down from the cover or the top: the page goes away, as it came.
    if (quick && down && y > 90 && y > 2 * Math.abs(x)) return toggleLyricsStage()
    if (!quick || Math.abs(x) < 50 || Math.abs(x) < 2 * Math.abs(y) || phoneWords === x < 0 || snap.comments.open || snap.lyric_finder.open || snap.song_key.open) return
    phoneWords = x < 0; lyricShown = -1; render()
  }, { passive: true })
}

/** What the playing page has no room for on a phone and in a car. */
const sleepItems = () => {
  const off = sleepOff()
  return [...(off ? [[off, () => setSleep(0), true]] : []), ...[15, 30, 60, 90].map(n => [`${n} 分钟后暂停`, () => setSleep(n)]), ['其他时间…', () => setSleep(-1)]]
}
/** What is not needed every day. Where the page has no player bar, what that has is here as well. */
function playingMenu() {
  const s = snap, t = s.playback.current_track, talk = s.comments, find = s.lyric_finder, picture = filmOn(s)
  menu('', [
    ...(compact() ? [['音质', levelItems()], ['播放速度', speedItems()], ['定时停止', sleepItems()], ['音效', () => { toggleLyricsStage(); setPage('effects') }], null] : []),
    t && ['添加到歌单…', () => collect()],
    t && find.enabled && ['换歌词…', () => openFinder()],
    s.lyrics_lines.length > 0 && ['导出歌词…', () => saveFile('what=lyrics')],
    t && talk.enabled && ['歌曲评论', () => sendCmd({ cmd: 'comments', action: { op: talk.open ? 'close' : 'open' } }), talk.open || undefined],
    s.video.enabled && s.video.available && [picture ? '只听声音' : '看视频', () => showFilm(!picture)],
    picture && s.video.qualities.length > 1 && ['画质', ['auto', ...s.video.qualities].map(q => [q === 'auto' ? '自动' : q, () => sendCmd({ cmd: 'video', action: { op: 'quality', quality: q } }), q === s.video.wanted])],
    t && s.song_key.enabled && ['歌曲调性…', () => openKey()], null,
    ['全部歌词设置…', () => { toggleLyricsStage(); settingsTab = 'lyrics'; setPage('settings') }],
    !desktopLyrics() && document.fullscreenEnabled && [full.on ? '退出全屏' : '全屏', () => fullLyrics()],
  ].filter(x => x !== false && x !== undefined), { plain: true, ...(t ? { head: { art: playingArt(t, 0), title: t.title, note: t.artist } } : {}) })
}

// The key or gesture that goes back closes what is open, then goes through the pages. `false` at the beginning.
// Lists count as places of their own. A new search takes the place of the one before.
const visited = []
let leaving = 0, trip = 0
const placeHere = () => {
  if (page === 'lyrics') return null
  if (page !== 'library' && page !== 'search') return { page, list: '' }
  const list = snap.active_playlist_id || ''
  if (page === 'search') return { page, list: list.startsWith('search:') ? list : '' }
  // A list on its way has no name yet.
  return list ? { page, list, title: snap.active_playlist_title } : null
}
const samePlace = (a, b) => !!a && !!b && a.page === b.page && a.list === b.list
function phoneVisit() {
  const now = leaving ? null : placeHere(), last = visited[visited.length - 1]
  if (!now) return
  if (samePlace(last, now) || last && last.page === 'search' && now.page === 'search') visited[visited.length - 1] = now
  else {
    // There is only one box with the words of a search, so only the last one is kept.
    if (now.page === 'search') for (let i = visited.length; i--;) if (visited[i].page === 'search') visited.splice(i, 1)
    visited.push(now)
    if (visited.length > 40) visited.shift()
  }
}
/** Which of them back leads to. Lists that were deleted since are passed over. */
function cameFrom() {
  const now = placeHere()
  let at = visited.length - 1
  while (at >= 0 && (samePlace(visited[at], now) || visited[at].list.startsWith('native:') && !snap.playlists.some(l => l.id === visited[at].list))) at--
  return at
}
function goBack() {
  const at = cameFrom(), to = visited[at]
  if (!to && page === 'home') return false
  visited.length = Math.max(at, 0)
  backTo(to || { page: 'home', list: '' })
  return true
}
async function backTo(to) {
  const mine = ++trip, from = page
  if (to.list && to.list !== snap.active_playlist_id) {
    leaving++
    const r = await sendCmd({ cmd: 'open-playlist', playlist_id: to.list })
    leaving--
    // Whoever went elsewhere meanwhile stays there.
    if (trip !== mine || page !== from) return phoneVisit()
    // It cannot be shown any more: on to the one before it.
    if (!r.ok) return goBack()
  }
  setPage(to.page)
}
const BACK_NAMES = { home: '主页', shelf: '我的曲库', search: '搜索结果', accounts: '平台音乐', charts: '排行榜', songlist: '歌单广场' }
/** The way back from a list, with the name of where it leads. */
function backButton() {
  const to = visited[cameFrom()]
  if (!to) return ''
  const own = to.page === 'library' && (!to.list.startsWith('native:') || to.list.startsWith('native:user-'))
  const name = to.page === 'library' ? to.title : BACK_NAMES[to.page] || (snap.layout.sidebar_items.find(i => i.id === to.page) || {}).label || '上一页'
  return `<button class="back-btn" title="返回" onclick="goBack()">‹ <span ${own ? 'data-raw' : ''}>${html(name)}</span></button>`
}
// The button at the side of a mouse, and the keys of a browser. The page itself stays open.
for (const kind of ['mousedown', 'mouseup']) addEventListener(kind, e => { if (e.button === 3) { e.preventDefault(); if (kind === 'mouseup' && snap && !desk.on) phoneBack() } })
addEventListener('keydown', e => {
  const key = e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey && e.key === 'ArrowLeft' || e.metaKey && !e.altKey && !e.ctrlKey && !e.shiftKey && e.key === '['
  if (!key || e.defaultPrevented || !snap || desk.on || e.target.closest?.('input, textarea, select, [contenteditable]')) return
  e.preventDefault(); phoneBack()
})
function phoneBack() {
  const box = [...document.querySelectorAll('dialog[open]')].at(-1), click = el => el && (el.click(), true)
  if (box) { if (box.dispatchEvent(new Event('cancel', { cancelable: true }))) box.close(); return true }
  if (pop.name) { pop.name = ''; drawPop(); return true }
  if (document.fullscreenElement) { fullLyrics(); return true }
  if (document.getElementById('onlineSourceModal')?.classList.contains('open')) return click(document.querySelector('#onlineSourceModal')), document.getElementById('onlineSourceModal').classList.remove('open'), true
  if (queueBox.open) { showQueue(false); return true }
  if (document.getElementById('shellRoot').classList.contains('nav-open')) { openNav(false); return true }
  if (keyPop.on) { showKey(false); return true }
  if (page === 'lyrics') { toggleLyricsStage(); return true }
  if (click(document.querySelector('#stage [data-own-back], #stage [data-back]'))) return true
  return goBack()
}

/** Lyrics above other apps. What only a computer has is left out. */
function floatSettings(s) {
  const id = 'lyrics.desktop-overlay', d = s.desktop_lyric
  if (!pluginOn(id)) return disabled('桌面歌词插件', id)
  const act = (op, args = {}) => ({ cmd: 'desktop-lyric', action: { op, ...args } }), set = key => [act('set'), 'action.settings.' + key]
  const flag = (name, key, note) => row(name, toggle(d[key], ...set(key)), note)
  const color = (name, key) => row(name, `<input type="color" value="${d[key] || s.theme.accent}" ${send(...set(key))}>` + (key === 'played' && d.played ? button('跟随主题', act('set', { settings: { played: '' } })) : ''))
  return group('桌面歌词', [
    row('显示桌面歌词', toggle(s.playback.desktop_lyrics_open, act('show'), 'action.on'), '显示在其他应用上方，可以拖动。第一次打开时系统会询问悬浮窗权限'),
    row('显示方式', choose(d.mode === 'single' ? 'single' : 'double', [['single', '单行'], ['double', '双行']], ...set('mode'))),
    row('对齐', choose(d.align, [['left', '靠左'], ['center', '居中'], ['right', '靠右']], ...set('align'))),
    flag('逐字点亮', 'words', '关闭后整行一起点亮'), flag('锁定歌词', 'locked', '锁定后点按会穿过歌词，在通知栏或这里解锁'), flag('暂停时变淡', 'pause_fade'), flag('暂停时隐藏', 'pause_hide', '继续播放时再出现'),
  ]) + group('样式', [
    row('字号', range(d.size, 12, 96, '', ...set('size'))), row('不透明度', range(d.opacity, 10, 100, '%', ...set('opacity'))),
    color('已唱颜色', 'played'), color('未唱颜色', 'color'), color('阴影颜色', 'shadow'),
    row('恢复默认', button('窗口位置', act('reset-window')) + button('全部设置', act('reset'), { ask: '恢复桌面歌词的全部默认设置？' })),
  ])
}
/** Shown on a phone, and wherever the view for driving is in use, or nobody could leave it. */
function phoneSettings(s) {
  if (!onPhone() && !carWanted() && !inCar) return ''
  const flag = optionFlag(s), android = s.system === 'android', app = onPhone() && inApp
  return group(onPhone() ? '手机与车机' : '车机', [
    pluginOn('integration.car') && row('车机模式', choose(s.options.car, [['auto', '自动'], ['on', '总是'], ['off', '关闭']], options(), 'action.settings.car'), '横屏时用大字和大按钮，适合开车。自动时由系统判断是不是车机'),
    app && android && flag('开机后自动启动', 'boot', '适合车机。有的系统还要在它自己的设置里允许自启动'),
    app && android && row('读取全部文件', '<button class="btn" onclick="phoneMay(\'all-files\').then(ok=>ok&&toast(\'已允许\'))">允许…</button>', '用来播放 U 盘里的歌曲、把歌曲下载到任意文件夹。只听手机里的歌曲时不用打开'),
    app && android && row('退出', '<button class="btn" onclick="fetch(\'/api/window?do=quit\',{method:\'POST\'})">退出 LX Music</button>', '停止播放并关闭后台服务'),
  ])
}
