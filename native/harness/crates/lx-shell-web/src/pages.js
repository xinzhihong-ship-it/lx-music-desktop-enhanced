// Newer pages of the web shell. Every value from the snapshot goes through `html`.
// Buttons carry their command in `data-cmd`; one listener sends it.
const svg = body => `<svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="var(--accent)" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`
const NAV_ICONS = {
  home: svg('<path d="M3 11.5 12 4l9 7.5M5.5 10v9.5h13V10"/>'),
  songlist: svg('<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.5"/>'),
  charts: svg('<path d="M5 20v-7M12 20V4M19 20v-11"/>'),
  discover: svg('<circle cx="12" cy="12" r="8.500"/><path d="m15.500 8.500-2 5-5 2 2-5z"/>'),
  library: svg('<path d="M9 18V6l11-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/>'),
  local: svg('<path d="M3.500 18V7a1.500 1.500 0 0 1 1.500-1.500h4l2 2.500h8A1.500 1.500 0 0 1 20.500 9.500V18a1.500 1.500 0 0 1-1.500 1.500H5A1.500 1.500 0 0 1 3.500 18Z"/><path d="M10.700 16v-4.200l3.800-.8v4"/><circle cx="9.700" cy="16" r="1"/><circle cx="13.500" cy="15" r="1"/>'),
  downloads: svg('<path d="M12 4v11M7.5 11l4.5 4.5 4.5-4.5M5 20h14"/>'),
  effects: svg('<path d="M4 8h16M4 16h16"/><circle cx="9" cy="8" r="2.2" fill="var(--bg-sidebar)"/><circle cx="15" cy="16" r="2.2" fill="var(--bg-sidebar)"/>'),
  recognize: svg('<path d="M4 10v4M8 6v12M12 9v6M16 4v16M20 10v4"/>'),
  accounts: svg('<circle cx="12" cy="8" r="4"/><path d="M4 20.5c1-4.2 4-6 8-6s7 1.8 8 6"/>'),
  sync: svg('<path d="M4.5 10a8 8 0 0 1 14.5-2.5M19.5 14A8 8 0 0 1 5 16.500M19 3.500v4h-4M5 20.500v-4h4"/>'),
  lyrics: svg('<rect x="3" y="5" width="18" height="14" rx="3"/><path d="M7 10h10M7 14h6"/>'),
}
const line = body => `<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`
const HEART = '<path d="M12 20S4 14.700 4 9.200A4.200 4.200 0 0 1 12 7.300a4.200 4.200 0 0 1 8 1.900C20 14.700 12 20 12 20Z"/>'
const ICONS = {
  queue: line('<path d="M4 6.500h16M4 12h9M4 17.500h9M18 12v8M14 16h8"/>'),
  like: line(HEART),
  liked: line(HEART).replace('fill="none"', 'fill="currentColor"'),
  download: line('<path d="M12 4v11M7.500 11l4.500 4.500 4.500-4.500M5 20h14"/>'),
  convert: line('<path d="M5 9h13l-4-4M19 15H6l4 4"/>'),
  add: line('<path d="M4 6.500h16M4 12h16M4 17.500h7M17.500 14.500v6M14.500 17.500h6"/>'),
  hide: line('<circle cx="12" cy="12" r="8"/><path d="M6.500 17.500l11-11"/>'),
  more: line('<circle cx="5" cy="12" r="1.200" fill="currentColor"/><circle cx="12" cy="12" r="1.200" fill="currentColor"/><circle cx="19" cy="12" r="1.200" fill="currentColor"/>'),
  remove: line('<path d="M6.500 6.500l11 11M17.500 6.500l-11 11"/>'),
}
/** The speaker beside the volume, which turns the sound off and on. */
const drawMute = p => {
  const at = document.getElementById('muteBtn'), off = p.muted || !p.volume, name = p.muted ? '取消静音' : '静音'
  if (at.dataset.now === name + off) return
  at.dataset.now = name + off; at.title = name; at.setAttribute('aria-label', name); at.setAttribute('aria-pressed', p.muted)
  at.innerHTML = line('<path d="M4 9.500v5h3.500L12 18.500v-13L7.500 9.500z"/>' + (off ? '<path d="M16 9.500l5 5M21 9.500l-5 5"/>' : '<path d="M15.500 9a4.200 4.200 0 0 1 0 6M18 6.500a7.800 7.800 0 0 1 0 11"/>'))
}
const button = (label, cmd, { cls = '', off = false, page = '', ask = '' } = {}) =>
  `<button class="btn ${cls}" ${off ? 'disabled' : ''} data-cmd="${html(JSON.stringify(cmd))}" data-page-after="${page}" data-ask="${html(ask)}">${html(label)}</button>`
/** The day a playlist was changed, or else made. */
const listDay = l => { const t = Math.max(l.updated || 0, l.created || 0); return t ? `${new Date(t * 1000).toLocaleDateString('sv')} ${l.updated >= l.created ? '更新' : '创建'}` : '' }
/** `song` is the id when a click plays one song, see `onlyAimed`. */
const tile = (cover, i, name, note, cmd, after = 'library', third = '', song = '') => `<div class="p-tile"${song && ` data-id="${html(song)}"`} data-cmd="${html(JSON.stringify(cmd))}" data-page-after="${after}">
  <div class="p-cover" style="${coverStyle(cover, i)}">${cmd.cmd === 'open-songlist' ? playOver(cmd) : ''}</div><strong>${html(name)}</strong><small>${html(note)}</small>${third ? `<small>${html(third)}</small>` : ''}</div>`
const heading = (title, note, right = '') =>
  `<div class="page-h1"><span>${html(title)} <span class="p-note">${html(note)}</span></span><span class="p-actions">${right}</span></div>`
const disabled = (name, id) =>
  `<div class="set-card"><div class="set-row"><span>${html(name)}已停用</span>${button('启用插件', { cmd: 'toggle-plugin', plugin_id: id }, { cls: 'btn-accent' })}</div></div>`

// Covers of songs and playlists; `i` picks the colours shown without one.
// Songs saved without one say what to ask for. All that a page shows are asked for together, and only once.
const found = new Map()
let asked = []
const coverOf = url => {
  if (!/^find:/.test(url || '')) return url || ''
  if (found.has(url)) return found.get(url)
  found.set(url, '')
  if (asked.push(url) === 1) setTimeout(findCovers, 30)
  return ''
}
const findCovers = () => {
  const by = {}
  for (const url of asked) (by[url.split(':')[1]] ||= []).push(url)
  asked = []
  // Every platform on its own: none waits for a slower one. Kuwo is asked song by song.
  for (const [platform, all] of Object.entries(by)) findSome(all, platform === 'kw' ? 8 : 50)
}
const findSome = async (all, size) => {
  for (let at = 0; at < all.length; at += size) {
    const part = all.slice(at, at + size)
    let some = []
    try { some = await (await fetch('/api/covers', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(part) })).json() } catch { /* asked again below */ }
    part.forEach((url, i) => some[i] ? found.set(url, some[i]) : setTimeout(() => found.delete(url), 120000))
    for (const el of document.querySelectorAll('[style*="find:"]')) {
      const url = el.style.getPropertyValue('--of').trim().replace(/^"|"$/g, ''), seed = el.style.getPropertyValue('--seed')
      if (found.get(url)) el.style.cssText = coverStyle(url, +seed, el.classList.contains('t-thumb')).replaceAll('&quot;', '"')
    }
  }
}
// The picture of a row is as big as a thumb: a big one takes a phone longer to read than all the rest of the row.
const sized = (url, small) => {
  if (/\.music\.126\.net\//.test(url)) return url.includes('?') ? url : `${url}?param=${small ? '240y240' : '500y500'}`
  if (!small) return url
  if (/\.hdslb\.com\//.test(url) && !url.includes('@')) return url + '@240w_240h_1c.jpg'
  return url.replace('R500x500M000', 'R150x150M000').replace('~c5_500x500', '~c5_240x240').replace(/kuwo\.cn\/.*\/albumcover\/500\//, s => s.replace(/500\/$/, '150/')).replace(/kugou\.com\/.*\/480\//, s => s.replace(/480\/$/, '240/'))
}
/** `small` is true for rows of songs: those of this computer get no picture there, as each would be read from its file. */
const coverStyle = (from, i, small) => {
  const url = sized(coverOf(from), small)
  if (!url && /^find:/.test(from || '')) return `--of:&quot;${html(from)}&quot;;--seed:${i};background:${GRADS[i % GRADS.length]}`
  const picture = /^file:/.test(url) && small !== true ? `center/cover url("/api/cover?of=${encodeURIComponent(url)}${whose()}"), ` : /^https?:\/\//.test(url || '') ? `center/cover url("${html(encodeURI(url.replace(/^http:/, 'https:')).replace(/%25([0-9A-Fa-f]{2})/g, '%$1'))}"), ` : ''
  return `background:${picture}${GRADS[i % GRADS.length]}`.replaceAll('"', '&quot;')
}

// The first page: what was played last, one chart of every platform, and the list on screen.
const DISCS = ['#ef6578', '#6cbcff', '#ffa955', '#b599ff']
/** The look with covers has darker cards. Mixed into the colours, as one more layer on each card would slow down sliding. */
const quieter = g => !snap.layout.cover_tint ? g : g.replace(/#[0-9a-f]{6}\b/gi, c => '#' + [28, 28, 30].map((to, i) => { const v = parseInt(c.slice(i * 2 + 1, i * 2 + 3), 16); return Math.round(v + (to - v) * 0.34).toString(16).padStart(2, '0') }).join(''))
const chartCard = (c, i) => {
  const cmd = { cmd: 'open-chart', source: c.source, name: c.name, chart_id: c.id }
  return `<div class="chart-card" style="background:${quieter(GRADS[i % GRADS.length])};--disc:${DISCS[i % 4]}" data-cmd="${html(JSON.stringify(cmd))}" data-page-after="library"><small>${html(PLATFORM_NAMES[c.source] || '')}</small><strong>${html(c.name)}</strong>${playOver(cmd)}</div>`
}
const section = (name, more = '') => `<div class="sec-row"><div class="sec-h2">${html(name)}</div>${more}</div>`
// The library: the lists every player has, then kept ones and own ones.
const LIST_ICONS = {
  'native:favorites': `<path fill="currentColor" stroke="none" d="${HEART.match(/d="([^"]+)/)[1]}"/>`,
  'native:history': '<circle cx="12" cy="12" r="8.500"/><path d="M12 7v5.200l3.400 2"/>',
  'native:default': '<path d="M4.500 14v-2a7.500 7.500 0 0 1 15 0v2"/><rect x="3.500" y="13.500" width="4" height="6" rx="1.500"/><rect x="16.500" y="13.500" width="4" height="6" rx="1.500"/>',
  'native:queue': '<path d="M4 6.500h16M4 12h9M4 17.500h9M18 12v8M14 16h8"/>',
  'local:all': NAV_ICONS.local.replace(/^<svg[^>]*>|<\/svg>$/g, ''),
}
const LIST_COLORS = { 'native:favorites': 'linear-gradient(135deg,#ff5f7a,#f0325a)', 'native:history': 'linear-gradient(135deg,#4a8bff,#2a5fe0)', 'native:default': 'linear-gradient(135deg,#9a6bff,#6a3fe0)', 'native:queue': 'linear-gradient(135deg,#ffab4a,#f0762a)', 'local:all': 'linear-gradient(135deg,#3cc9a0,#1b9a86)' }
const listIcon = (l, size) => LIST_ICONS[l.id] && `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${LIST_ICONS[l.id]}</svg>`
const NOTE = '<svg class="blank" width="40" height="40" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 17.500V6l10-2v11.500"/><circle cx="6.500" cy="17.500" r="2.500"/><circle cx="16.500" cy="15.500" r="2.500"/></svg>'
const openList = l => ({ cmd: 'open-playlist', playlist_id: l.id })
const playList = l => l.count ? `<button class="play-over" title="播放全部" aria-label="播放全部" data-cmd="${html(JSON.stringify(listsCmd('play', { list_id: l.id })))}"><svg width="17" height="17" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg></button>` : ''
/** The face of a list: its cover, or its sign and its own colours. */
const listFace = (l, i, cls, size) => l.cover && !LIST_ICONS[l.id] ? `<span class="${cls}" style="${coverStyle(l.cover, i, 'list')}"></span>` : `<span class="${cls} face" style="background:${LIST_COLORS[l.id] || GRADS[i % GRADS.length]}">${listIcon(l, size) || (LIST_ICONS[l.id] ? '' : NOTE.replace(/"40"/g, `"${size}"`).replace(' class="blank"', ''))}</span>`
/** The sidebar leaves out these two while nothing is in them. The library shows them all the same. */
const sideLists = () => snap.playlists.filter(l => l.count || !['native:queue', 'native:default'].includes(l.id))
const listMenuAt = l => l.id.startsWith('native:') ? ` oncontextmenu="event.preventDefault();listMenu(${html(JSON.stringify(l.id))})"` : ''
const shelfHtml = s => {
  const base = s.playlists.filter(l => !l.removable)
  // The songs of this device are no list, and are looked for right here.
  if (pluginOn('library.local-folder')) base.splice(1, 0, { id: 'local:all', name: '本地音乐', count: s.local_songs })
  const kept = s.playlists.filter(l => l.removable && l.platform), own = s.playlists.filter(l => l.removable && !l.platform)
  const card = (l, i) => `<div class="shelf-card" data-cmd="${html(JSON.stringify(openList(l)))}" data-page-after="library"${listMenuAt(l)}>
    <span class="shelf-face" style="background:${LIST_COLORS[l.id] || GRADS[i % GRADS.length]}">${listIcon(l, 24) || listIcon({ id: 'native:default' }, 24)}</span>
    <span class="shelf-text"><strong>${l.id === 'native:favorites' ? '我喜欢的歌曲' : html(l.name)}</strong><small>${l.count} 首</small></span>${playList(l)}</div>`
  const wall = list => `<div class="p-tiles">${list.map((l, i) => `<div class="p-tile" data-cmd="${html(JSON.stringify(openList(l)))}" data-page-after="library"${listMenuAt(l)}>
    <div class="p-cover" style="${coverStyle(l.cover, i + 1)}">${l.cover ? '' : NOTE}${playList(l)}</div><strong data-raw>${html(l.name)}</strong><small>${[`${l.count} 首`, l.platform && html(PLATFORM_NAMES[l.platform] || '')].filter(Boolean).join(' · ')}</small></div>`).join('')}</div>`
  const none = text => `<p class="p-note" style="margin:2px 0 22px">${text}</p>`
  return heading('我的曲库', '', `<button class="btn" onclick="quickCreatePlaylist()">新建歌单</button><button class="btn" onclick="loadList()">导入歌单文件…</button>`)
    + `<div class="shelf">${base.map(card).join('')}</div>`
    + section('收藏的歌单') + (kept.length ? wall(kept) : none('打开歌单广场或搜索里的歌单，点「收藏为歌单」，就会出现在这里'))
    + section('自建歌单') + (own.length ? wall(own) : none('还没有自己建的歌单'))
}
/** Entries of the sidebar and the bar of phones. The library starts with all of its lists. */
// The charts and the playlists of the platforms are two sides of one page, 「发现」. It opens on the one seen last.
let lastFound = 'charts'
const atDiscover = () => ['charts', 'songlist'].includes(page)
const goTo = id => id === 'local' ? openPlaylist('local:all') : setPage(id === 'library' ? 'shelf' : id === 'discover' ? lastFound : id)
const grouped = () => snap.layout.nav_groups && !desk.on
const navGroup = id => ['home', 'discover', 'songlist', 'charts'].includes(id) ? 'find' : ['effects', 'recognize', 'sync', 'lyrics'].includes(id) ? 'tools' : 'mine'
const navItems = () => snap.layout.sidebar_items.filter(i => (i.visible || desk.on) && (i.id !== 'local' || pluginOn('library.local-folder')))
const toolsMenu = () => menu('', [...navItems().filter(i => navGroup(i.id) === 'tools').map(i => [i.label, () => goTo(i.id), undefined, NAV_ICONS[i.id].replace(/^<svg[^>]*>|<\/svg>$/g, '')]), ['音源', () => setPage('sources')]])
async function openListLink() {
  const input = (await ask('粘贴歌单链接', '', 'placeholder="https://…"'))?.trim()
  if (input) sendCmd({ cmd: 'import-online-playlist', input }).then(r => r.ok && setPage('library'))
}
/** The top of both sides of 「发现」, or the name of the one page where both have an entry of their own. */
const findHead = (at, right = '') => compact() || snap.layout.sidebar_items.some(i => i.id === 'discover' && i.visible)
  ? `<div class="page-h1"><div class="seg page-seg" role="tablist" aria-label="发现">${[['charts', '排行榜'], ['songlist', '歌单广场']].map(([id, name]) => `<button role="tab" aria-selected="${id === at}" class="${id === at ? 'on' : ''}" onclick="setPage('${id}')">${name}</button>`).join('')}</div><span class="p-actions">${right}</span></div>`
  : heading(at === 'charts' ? '排行榜' : '歌单广场', '', right)
const atLocal = () => page === 'library' && /^local:/.test(snap.active_playlist_id)
const homeHtml = s => {
  const bare = !s.sources.scripts.length && s.charts.length
  return `<div class="page-h1 home-h"><span>主页</span><button class="btn" style="font-weight:400" onclick="addMusic()">添加音乐</button></div>`
    + (bare ? `<div class="set-card" style="margin-bottom:20px"><div class="set-row"><span>还没有音源<small class="p-note" style="display:block">导入自定义音源（.js）后，就能播放各平台的歌曲</small></span><button class="btn btn-accent" onclick="openOnlineModal()">导入音源</button></div></div>` : '')
    + `<div class="zone home-zone" data-zone="home">${s.layout.slots.home.map(id => [id, HOME[id](s) || (desk.on ? section(PART_NAMES[id]) + '<p class="p-note">有内容时显示在这里</p>' : '')])
      .filter(x => x[1]).map(([id, body]) => `<section class="part home-part" data-part="${id}">${body}</section>`).join('')}</div>`
}
const HOME = {
  // The songs to play next and those played last are at hand elsewhere.
  lists: s => {
    const all = s.playlists.filter(l => l.count && !['native:queue', 'native:history'].includes(l.id))
    return all.length ? section('我的歌单', `<button class="link-btn" onclick="setPage('shelf')">全部 ${s.playlists.length} 个 ›</button>`) + `<div class="list-tiles">${all.slice(0, 8).map((l, i) => `<div class="list-tile" data-cmd="${html(JSON.stringify(openList(l)))}" data-page-after="library"${listMenuAt(l)}>${listFace(l, i + 1, 'pic', 24)}<span class="shelf-text">${l.id === 'native:favorites' ? '<strong>我喜欢的歌曲</strong>' : `<strong data-raw>${html(l.name)}</strong>`}<small>${l.count} 首</small></span>${playList(l)}</div>`).join('')}</div>` : ''
  },
  recent: s => s.recent.length ? section('最近播放', `<button class="link-btn" data-cmd="${html(JSON.stringify({ cmd: 'open-playlist', playlist_id: 'native:history' }))}" data-page-after="library">查看全部 ›</button>`)
    + `<div class="p-tiles one-row">${s.recent.map((t, i) => tile(t.cover, i + 1, t.title, t.artist, listsCmd('play', { list_id: 'native:history', track_id: t.id }), '', '', t.id)).join('')}</div>` : '',
  charts: s => {
    const first = s.charts.filter((c, i) => s.charts.findIndex(o => o.source === c.source) === i)
    return first.length ? section('排行榜', `<button class="link-btn" onclick="setPage('charts')">全部 ${s.charts.length} 个 ›</button>`) + `<div class="chart-grid one-row">${first.map(chartCard).join('')}</div>` : ''
  },
  songs: s => s.home.list_id ? section(s.home.title, s.home.count ? `<span class="p-actions">${playAll(s.home.count, s.home.list_id)}<button class="link-btn" data-cmd="${html(JSON.stringify({ cmd: 'open-playlist', playlist_id: s.home.list_id }))}" data-page-after="library">全部 ${s.home.count} 首 ›</button></span>` : '')
    + trackRowsHtml(desk.on ? s.home.tracks.slice(0, 5) : s.home.tracks) : '',
}
const addMusic = () => menu('添加音乐', [
  ['导入歌单文件…', loadList], ['导入本地音乐…', () => addLocal()], ...(pluginOn('library.webdav-remote') ? [['打开 WebDAV 音乐文件夹', openDav]] : []), null, ['从网址导入音源…', openOnlineModal], ['导入音源文件…', triggerPickLxJs], ['管理音源', () => setPage('sources')],
])

async function openDav() {
  const v = await askAll('打开 WebDAV 音乐文件夹', '只读取当前目录中的音乐文件，切换目录后需重新连接。凭据仅在内存中保留，关闭曲库插件即断开。', [['HTTPS 文件夹地址', '', 'text', 'https://…'], ['用户名', ''], ['应用密码', '', 'password']], '打开')
  if (!v) return
  if (!v[0].startsWith('https://') || v[0].includes('#')) return toast('请输入完整的 HTTPS 文件夹地址')
  if ((await sendCmd({ cmd: 'browse-web-dav', url: v[0], user: v[1], pass: v[2] })).ok) setPage('library')
}

// The plugin centre.
const pluginState = (rec, script) => {
  const m = rec.manifest, own = m.runtime === 'sandboxed-script' && m.group !== 'source'
  if (rec.problem) return ['文件有错：' + rec.problem, true]
  if (m.id === MPV && snap.mpv.note) return [snap.mpv.note, snap.mpv.failed]
  if (rec.active && m.group === 'audio-engine' && snap.playback.engine_note) return [snap.playback.engine_note, true]
  if (m.id === MPV_VIDEO && !snap.mpv.found) return [snap.mpv.note || (snap.mpv.megabytes ? '还没有安装 MPV，先用系统解码' : '没有找到 MPV，先用系统解码'), snap.mpv.failed]
  if (rec.asks.length) return [`要运行 ${rec.asks.join('、')}，还没有允许`, rec.active || rec.enabled]
  if (own && !m.config?.script_file) return ['没有脚本，启用后不起作用', true]
  if (own && !script) return ['脚本插件 · 未启用', false]
  if (own) return script.state === 'failed' ? ['已停止：' + script.error, true] : [script.does || script.log.at(-1) || '正在运行', false]
  return [`${{ 'native-builtin': '内置原生', 'declarative-file': '配置文件', 'sandboxed-script': '沙箱脚本' }[m.runtime] || '独立进程'} · v${m.version}`, false]
}
const MPV = 'audio.mpv-adapter', MPV_VIDEO = 'video.mpv'
const mpvCmd = (op, more = {}) => sendCmd({ cmd: 'mpv', action: { op, ...more } })
const askMpv = () => question(`<strong>没有找到 MPV，要现在安装吗？</strong><p class="p-note">${html(snap.mpv.offer)}</p>${ends('下载安装')}`, () => true)
// New versions: the user has them or not. An answer counts for the versions that are new now.
const offerEnds = id => id.startsWith('trouble') ? troubleEnds(id) : id === 'plugins' ? `<button class="btn" onclick="marketCmd('later')">这次不更新</button><button class="btn" onclick="marketShow='new';openMarket()">查看</button><button class="btn btn-accent" onclick="marketUpdate()">更新</button>`
  : id === 'player' ? `<button class="btn" onclick="sendCmd(updateCmd('later'))">这次不更新</button>${snap.update.kind ? `<button class="btn btn-accent" onclick="sendCmd(updateCmd('download'))">更新</button>` : `<a class="btn btn-accent" href="${html(/^https:\/\//.test(snap.update.page) ? snap.update.page : SITE + '/releases')}" target="_blank" rel="noopener">打开发布页</a>`}`
  : `<button class="btn" onclick="sendCmd(updateCmd('later'))">以后再说</button>${snap.update.kind !== 'android' ? '<button class="btn btn-accent" onclick="updateNow()">重启并更新</button>' : onPhone() && inApp ? installButtons() : ''}`
// Why the chosen song does not play, with what helps.
const troubleEnds = id => { const t = snap.playback.current_track, song = t && html(JSON.stringify(t.id)); return `<button class="btn" onclick="sendCmd(listsCmd('dismiss'))">关闭</button>` + (id === 'trouble-source' ? `<button class="btn btn-accent" onclick="openOnlineModal()">导入音源</button>`
  : id === 'trouble-file' && t ? `<button class="btn" onclick="sendCmd({cmd:'next-track'})">下一首</button><button class="btn btn-accent" onclick="relocate(${song})">重新定位…</button>` : `<button class="btn" onclick="sendCmd({cmd:'next-track'})">下一首</button><button class="btn btn-accent" onclick="togglePlayWebAware()">重试</button>`) }
/** What a card in the corner says is not said once more. */
const cardSays = text => (snap?.jobs || []).some(j => text === j.title || text === `${j.title}：${j.detail}`)
// What the system did not install can be handed to it in another way.
const phoneDoes = what => fetch('/api/window?do=' + what, { method: 'POST' })
const installButtons = () => (snap.update.note ? `<button class="btn" onclick="phoneMay('package').then(ok=>ok&&phoneDoes('save-update'))">保存安装包</button><button class="btn" onclick="phoneDoes('open-update')">用系统安装器打开</button>` : '') + `<button class="btn btn-accent" onclick="phoneDoes('install-update')">${snap.update.note ? '重试' : '安装'}</button>`
// The card with what is being downloaded and what is new, on every page.
let jobsSmall = false, jobsRun = false
function drawJobs(jobs = []) {
  const box = document.getElementById('jobs'), all = jobs.filter(j => (j.id !== 'songs' || page !== 'downloads') && (j.id !== 'plugins' || page !== 'plugins' || pluginGroup !== 'market')), small = jobsSmall && all[0]?.state === 'running'
  jobsRun = jobs.some(j => j.state !== 'failed' && j.state !== 'ask')
  const shape = JSON.stringify([small, !!snap?.update?.note, snap?.playback.current_track?.id, ...all.map(j => [j.id, j.state])])
  if (box.dataset.shape !== shape) {
    box.dataset.shape = shape
    const fold = title => `<button class="icon-mini" title="${title}" onclick="jobsSmall=!jobsSmall;drawJobs(snap.jobs)">▾</button>`
    const ends = j => j.state === 'undo' ? button('撤销', listsCmd('undo', { operation_id: j.id }), { cls: 'btn-accent' }) : j.state === 'ask' ? offerEnds(j.id) : j.id === 'player' ? `<button class="btn" onclick="sendCmd(updateCmd('cancel'))">取消</button>` : j.state === 'failed' ? `<button class="btn" onclick="mpvCmd('stop')">关闭</button><button class="btn btn-accent" onclick="mpvCmd('again')">重试</button>`
      : j.id === 'mpv' ? `<button class="btn" onclick="mpvCmd('stop')">取消</button>` : `<button class="btn" onclick="setPage('downloads')">查看</button>`
    box.innerHTML = small ? '<button class="job-small" title="显示下载进度" onclick="jobsSmall=false;drawJobs(snap.jobs)"></button>' : all.map((j, i) => `<div class="job ${j.state}${j.id.startsWith('trouble') ? ' stuck' : ''}${j.id === 'player' && snap.update.how ? ' by-hand' : ''}" role="status">
      <div class="job-head"><strong></strong>${j.state === 'undo' ? '<span></span>' : ''}${j.state === 'running' ? '<b></b>' + (i ? '' : fold('收起')) : ''}</div>
      ${j.state === 'running' ? '<div class="job-bar"><i></i></div>' : ''}${j.state === 'done' ? '' : `<div class="job-foot">${j.state === 'undo' ? '' : '<span></span>'}${ends(j)}</div>`}</div>`).join('')
  }
  const put = (e, text) => { if (e && e.dataset.now !== text) { e.dataset.now = text; e.innerHTML = html(text).replace(/\n/g, '<br>') } }
  if (small) put(box.firstElementChild, `↓ ${all[0].percent}%`)
  else all.forEach((j, i) => {
    const card = box.children[i], bar = card.querySelector('i')
    put(card.querySelector('strong'), j.title); put(card.querySelector('b'), j.percent + '%'); put(card.querySelector('span'), j.detail)
    if (bar) bar.style.width = j.percent + '%'
  })
  if (all.length) document.body.style.setProperty('--jobs-high', box.offsetHeight + 'px')
}
// Goes on while a field or a menu keeps the page itself from being drawn again.
setInterval(async () => {
  if (jobsRun && document.visibilityState === 'visible') drawJobs((await (await fetch('/api/snapshot?have=' + have())).json()).jobs)
}, 500)
// A list that was chosen from keeps the focus, and the page would wait for it.
document.addEventListener('change', e => { if (e.target.matches?.('select')) e.target.blur() })
/** The user decides whether a plugin runs programs of this computer. */
async function allowPrograms(id) {
  const { asks, manifest } = snap.plugins.find(p => p.manifest.id === id)
  if (!await question(`<strong>允许「${html(manifest.name)}」运行这台电脑上的程序？</strong><pre class="ask-text" data-raw>${html(asks.join('\n'))}</pre><p class="p-note">程序能读写你的文件，也能上网。只允许你信任的插件。脚本改过以后要重新允许。</p>${ends('允许')}`, () => true)) return false
  return (await sendCmd({ cmd: 'allow-program', plugin_id: id, allow: true })).ok
}
async function usePlugin(id) {
  const rec = snap.plugins.find(p => p.manifest.id === id), one = snap.sidebar_groups.find(g => g.id === rec.manifest.group)?.exclusive, on = rec.active || rec.enabled
  if (rec.asks.length && (!await allowPrograms(id) || on)) return
  if (rec.manifest.group === 'audio-engine') return useEngine(id)
  if (rec.manifest.group === 'video-engine') return useVideo(id)
  await sendCmd({ cmd: one ? 'activate-plugin' : 'toggle-plugin', plugin_id: id })
}
/** Changes the engine. Without an MPV it is offered first, and the engine changes when it is there. */
async function useEngine(id, box) {
  const old = snap.plugins.find(p => p.manifest.group === 'audio-engine' && p.active)?.manifest.id
  if (snap.plugins.find(p => p.manifest.id === id)?.asks.length) {
    if (box) { box.value = old; box.blur() }
    if (!await allowPrograms(id)) return
  }
  if (id !== MPV || snap.mpv.found) return sendCmd({ cmd: 'activate-plugin', plugin_id: id })
  if (box) { box.value = old; box.blur() }
  if (snap.mpv.installing) return toast(snap.mpv.note)
  // It may be there by now.
  await load()
  if (snap.mpv.found) return sendCmd({ cmd: 'activate-plugin', plugin_id: id })
  if (!snap.mpv.megabytes) return showText('没有找到 MPV', snap.mpv.offer)
  if (await askMpv()) await mpvCmd('install', { then_use: true })
}
/** Changes what decodes videos. The engine of the music stays, also when an MPV is fetched for it. */
async function useVideo(id, box) {
  if (box) box.blur()
  if (snap.plugins.find(p => p.manifest.id === id)?.asks.length && !await allowPrograms(id)) return load()
  await sendCmd({ cmd: 'activate-plugin', plugin_id: id })
  if (id !== MPV_VIDEO || snap.mpv.found || snap.mpv.installing) return
  if (!snap.mpv.megabytes) return showText('没有找到 MPV', snap.mpv.offer)
  if (await askMpv()) await mpvCmd('install', { then_use: false })
}
const mpvRow = m => m.found ? '' : m.installing ? row('MPV', `<progress max="100" value="${m.percent}"></progress><button class="btn" onclick="mpvCmd('stop')">取消</button>`, m.note)
  : row('MPV', m.megabytes ? `<button class="btn" onclick="useEngine(MPV)">${m.failed ? '重试' : '下载安装…'}</button>` : '', m.note || (m.megabytes ? '另一个播放引擎，能独占输出设备和指定采样率。这台电脑还没有安装' : m.offer))
const pluginAct = (id, name) => sendCmd({ cmd: 'script', action: { op: 'act', id, name } }).then(() => setTimeout(load, 300))
// The group a plugin belongs to, as the list of groups names it.
const groupOf = m => typeof m.group === 'string' ? m.group : 'custom:' + m.group.custom
const INSTALLED = '<span class="p-badge here">已安装</span>'
// In the market with `tag`, who made it stands on the card too.
const pluginCard = (s, rec, exclusive, tag = '') => {
  const m = rec.manifest, id = html(JSON.stringify(m.id)), script = s.scripts.find(x => x.id === m.id)
  const fits = !m.platforms?.length || m.platforms.includes(s.system) || m.platforms.includes('web'), on = fits && (rec.active || rec.enabled)
  const label = !fits ? '仅 ' + m.platforms.map(x => ({ windows: 'Windows', macos: 'macOS', linux: 'Linux', android: 'Android', ios: 'iOS' })[x]).filter(Boolean).join('、') : on && rec.asks.length ? '允许…' : exclusive ? (rec.active ? '使用中' : '使用') : on ? '已启用' : '启用'
  const official = rec.built_in, badge = rec.is_overridden ? '已修改' : official ? '' : '自定义', [note, bad] = pluginState(rec, script), fresh = !official && snap.market.items.find(p => p.id === m.id && p.update && !p.too_old)
  return `<div class="p-card ${exclusive && on ? 'on' : ''}" oncontextmenu="event.preventDefault();pluginMenu(${id})"><div class="p-head"><strong>${html(m.name)}</strong>${badge ? `<span class="p-badge">${badge}</span>` : ''}${tag}</div>
    <p>${html(m.description)}</p>${tag && m.author ? `<small>作者：<span data-raw>${html(m.author)}</span></small>` : ''}<small${bad ? ' class="bad"' : ''}>${html(note)}</small>${fresh ? `<small data-raw>${html(fresh.installed)} → ${html(fresh.version)}</small>` : ''}
    <div class="p-do">${fresh ? snap.market.busy === m.id ? `<button class="btn" onclick="marketCmd('cancel')">取消</button>` : `<button class="btn btn-accent" onclick="marketInstall(${id})">更新</button>` : ''}<button class="btn ${on ? 'btn-accent' : ''}" ${fits ? '' : 'disabled'} onclick="usePlugin(${id})">${label}</button><button class="btn" onclick="editPluginById(${id})">${m.config?.script_file ? '编辑脚本' : '编辑'}</button>${script?.actions.length ? `<button class="btn" onclick="pluginAct(${id},${html(JSON.stringify(script.actions[0]))})">${html(script.actions[0])}</button>` : ''}<button class="icon-mini" title="更多" aria-label="更多" onclick="pluginMenu(${id})">${ICONS.more}</button></div></div>`
}
function pluginMenu(id) {
  const rec = snap.plugins.find(p => p.manifest.id === id), script = snap.scripts.find(x => x.id === id), items = []
  if (!rec) return
  if (script) items.push(...script.actions.map(name => [name, () => pluginAct(id, name)]), null, ['查看日志', () => showText('最近的输出', script.log.slice(-20).join('\n') || '还没有输出。脚本里用 console.log 输出内容。')])
  if (!onPhone()) items.push(null, ['打开所在位置', () => revealPlugin(id)])
  if (!rec.asks.length && rec.manifest.permissions.some(p => p.kind === 'programs')) items.push(['不再允许运行程序', () => sendCmd({ cmd: 'allow-program', plugin_id: id, allow: false })])
  items.push(placeItem(id), null)
  if (canPack(rec)) items.push(['检查插件…', () => checkPlugin(id)], ...(groupOf(rec.manifest) === 'source' ? [] : [['插件资料…', () => pluginInfo(id)]]), ['打包成文件', () => savePlugin(id)], ['提交到插件市场…', () => marketSubmit(id)])
  if (rec.manifest.config?.script_file) items.push(['编辑清单', () => editPluginById(id, true)])
  if (rec.is_overridden || rec.built_in && rec.problem) items.push(['恢复默认', async () => { if (await sure(`把「${rec.manifest.name}」恢复成默认？名称、说明和它的设置都会还原。`)) sendCmd({ cmd: 'reset-plugin-override', plugin_id: id }) }])
  else if (!rec.built_in) items.push(['删除插件', async () => { if (await sure(`删除「${rec.manifest.name}」？文件会移到插件目录的 .removed 文件夹。`)) sendCmd({ cmd: 'remove-user-plugin', plugin_id: id }) }])
  if (rec.built_in) items.push(['卸载插件…', async () => { if (await sure(`卸载「${rec.manifest.name}」？它的功能会停用，设置会保留，在插件市场里可以随时装回来。`)) { const r = await sendCmd({ cmd: 'remove-user-plugin', plugin_id: id }); if (r.ok) toast(r.message) } }])
  menu(rec.manifest.name, items)
}
const FOLDER = '<path d="M3.500 7A2 2 0 0 1 5.500 5h4l2 2.500h7a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>'
/** The groups a plugin is shown in: one of the player, then those of the user. */
const placesOf = id => snap.sidebar_groups.filter(g => g.plugins.includes(id))
const movable = rec => !rec.built_in && groupOf(rec.manifest) !== 'source'
/** Where it can go. In one group of the player at a time, and in any number of those of the user. */
function placeItems(id) {
  const rec = snap.plugins.find(p => p.manifest.id === id)
  const auto = movable(rec) ? snap.sidebar_groups.filter(g => !g.own && g.id !== 'source').map(g => [g.label, () => categoryCmd('move', { plugin_id: id, to: g.id }).then(r => r.ok && toast(r.message)), g.plugins.includes(id)]) : []
  return [...auto, null, ...snap.sidebar_groups.filter(g => g.own).map(g => { const on = g.plugins.includes(id); return [g.label, () => categoryCmd('put', { id: g.id, plugin_id: id, on: !on }), on, FOLDER] }), null, ['新建分类…', () => newCategory(id)]]
}
const placeItem = id => [movable(snap.plugins.find(p => p.manifest.id === id)) ? '移动到分类' : '放进分类', placeItems(id), undefined, FOLDER]
const moveMenu = id => menu('移动到分类', placeItems(id))
const revealPlugin = id => sendCmd({ cmd: 'reveal-plugin', plugin_id: id })
// Groups the user makes. While `hubPick` all plugins are shown, to be put into the one on the page.
let hubPick = false
const categoryCmd = (op, args) => sendCmd({ cmd: 'category', action: { op, ...args } })
async function newCategory(plugin) {
  const name = (await ask('分类名称'))?.trim()
  if (!name) return
  const r = await categoryCmd('new', { name, plugins: plugin ? [plugin] : [] })
  if (!r.ok || plugin) return
  setGroup(snap.sidebar_groups.filter(g => g.own).at(-1).id)
  hubPick = true; render()
}
function categoryMenu(id) {
  const g = snap.sidebar_groups.find(g => g.id === id)
  menu(g.label, [
    ['添加插件…', () => { setGroup(id); hubPick = true; render() }],
    ['重命名…', async () => { const name = (await ask('分类名称', g.label))?.trim(); if (name && name !== g.label) categoryCmd('rename', { id, name }) }],
    null,
    ['删除分类…', async () => { if (await sure(`删除分类「${g.label}」？里面的插件不会删除，仍在原来的分组。`)) { if (pluginGroup === id) setGroup('theme'); categoryCmd('remove', { id }) } }],
  ])
}
// What is looked for among all plugins, and the guide for people who write some.
let hubText = '', hubGuide = ''
const findPlugin = text => {
  keepInner(false)
  hubText = text; hubGuide = ''
  document.querySelector('.hub-main').innerHTML = pluginGroup === 'market' ? marketPage(snap) : hubHtml(snap, snap.sidebar_groups.find(g => g.id === pluginGroup) || snap.sidebar_groups[0])
  document.querySelectorAll('.hub-nav .nav-item').forEach(n => n.classList.toggle('active', (!text || hubPick || pluginGroup === 'market') && n.dataset.group === pluginGroup))
  document.getElementById('stage').lastPage = null
  keepInner(true)
}
async function openGuide() {
  hubGuide = await (await fetch('/api/plugin-guide')).text()
  page = 'plugins'; hubText = ''; render()
  document.querySelector('.hub-main').scrollTop = 0
}
// All of it at once, for an AI that is to write a plugin.
const copyGuide = async () => { try { await navigator.clipboard.writeText(hubGuide); toast('已复制全文，可以直接交给 AI') } catch { showText('插件开发说明', hubGuide) } }
// Whoever has only the player finds everything for making a plugin here.
const mcpAddress = () => location.origin + '/mcp'
/** What to say to an AI: it stands in the guide, with the address of this player. */
const aiRequest = () => (hubGuide.split('### 让 AI 来写')[1]?.match(/```text\n([^]*?)```/)?.[1] || '').replace(onPhone() ? /先连上播放器的 MCP[^]*?连不上的话先告诉我，并/ : /$^/, '播放器在手机上，不能直接连。先').replaceAll('http://127.0.0.1:19520/mcp', mcpAddress())
const copyRequest = async () => { try { await navigator.clipboard.writeText(aiRequest()); toast('已复制，粘贴给 AI，在最后写上你要的功能') } catch { showText('粘贴给 AI，在最后写上你要的功能', aiRequest()) } }
const ownPlugins = () => snap.plugins.filter(canPack)
function pickOwn(title, then) {
  const own = ownPlugins()
  own.length ? menu(title, own.map(p => [p.manifest.name, () => then(p.manifest.id)])) : showText('还没有自己的插件', '先新建一个插件，或者导入一个插件、音源。')
}
const sourceFrom = x => `<button class="btn" onclick="sourceAddress(${html(JSON.stringify(x.id))})">更新网址…</button>`
async function sourceAddress(id) {
  const x = snap.sources.scripts.find(x => x.id === id)
  const url = await ask('从哪个网址更新这个音源', x.url)
  if (url != null && url.trim() !== x.url) sendCmd({ cmd: 'sources', action: { op: 'address', id, url } })
}
const guideTools = () => `<div class="s-card dev-tools">${row('自己写', '<button class="btn btn-accent" onclick="openCreate()">新建插件</button>', '从模板开始，马上能运行，在播放器里改完就生效')}${
  row('让 AI 来写', '<button class="btn" onclick="copyRequest()">复制给 AI 的话</button>', '粘贴给 AI，在最后写上你要的功能')}${
  onPhone() ? '' : snap.mcp_enabled ? row('AI 连接地址（MCP）', `<code data-raw>${html(mcpAddress())}</code>`, '填进 AI 工具的 MCP 设置，它就能自己新建、修改、检查和打包') : row('AI 连接地址（MCP）', button('开启', { cmd: 'toggle-plugin', plugin_id: 'integration.mcp-server' }), 'MCP 已停用，开启后 AI 才能直接在播放器里做插件')}${
  row('检查', `<button class="btn" onclick="pickOwn('检查哪个插件',checkPlugin)">检查插件…</button>`, '看看能不能正常运行，适不适合发给别人')}${
  row('发给别人', `<button class="btn" onclick="pickOwn('打包哪个插件',savePlugin)">打包…</button> <button class="btn" onclick="marketSubmit()">提交到插件市场…</button>`, '打包成一个文件，或者提交到插件市场')}</div>`
const guidePage = () => `<div class="page-h1"><span>开发插件</span></div><p class="p-note" style="margin:-4px 0 16px">只要有播放器就能做，不需要源码，也不用装开发工具</p>${guideTools()}<div class="guide"><button class="btn guide-all" onclick="copyGuide()">复制全文</button><div data-raw>${guideHtml(hubGuide)}</div></div>`
// Headings, lists, tables, code and emphasis are all this guide uses.
const guideHtml = text => {
  const inline = t => html(t).replace(/`([^`]+)`/g, '<code>$1</code>').replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
  const out = [], lines = text.split(/\r?\n/)
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i], head = l.match(/^(#{1,3}) (.*)/)
    const block = test => { const all = []; while (i < lines.length && test(lines[i])) all.push(lines[i++]); i--; return all }
    if (l.startsWith('```')) { i++; const code = block(x => !x.startsWith('```')); i++; out.push(`<pre><button class="btn" onclick="copyText(this.nextElementSibling.textContent,'已复制')">复制</button><code>${html(code.join('\n'))}</code></pre>`) }
    else if (head) out.push(`<h${head[1].length}>${inline(head[2])}</h${head[1].length}>`)
    else if (l.startsWith('|')) { const rows = block(x => x.startsWith('|')).filter(r => !/^\|[-| :]+\|$/.test(r)).map(r => r.slice(1, -1).split('|').map(c => inline(c.trim()))); out.push(`<table>${rows.map((r, n) => `<tr>${r.map(c => n ? `<td>${c}</td>` : `<th>${c}</th>`).join('')}</tr>`).join('')}</table>`) }
    else if (/^(- |\d+\. )/.test(l)) { const kind = l.startsWith('-') ? 'ul' : 'ol'; out.push(`<${kind}>${block(x => /^(- |\d+\. )/.test(x)).map(x => `<li>${inline(x.replace(/^(- |\d+\. )/, ''))}</li>`).join('')}</${kind}>`) }
    else if (l.trim()) out.push(`<p>${inline(l)}</p>`)
  }
  return out.join('')
}
const hubHtml = (s, group) => {
  const words = hubText.trim().toLowerCase(), kinds = Object.fromEntries(s.sidebar_groups.map(g => [g.id, g])), kind = p => kinds[groupOf(p.manifest)]
  const found = s.plugins.filter(p => [p.manifest.name, p.manifest.description, p.manifest.id, kind(p)?.label].join(' ').toLowerCase().includes(words))
  if (group.own && hubPick) {
    const order = Object.keys(kinds), at = p => order.indexOf(groupOf(p.manifest))
    return `<div class="page-h1"><span data-raw>${html(group.label)}</span><span class="p-actions"><button class="btn" title="插件包、插件文件或音源脚本" onclick="pluginFile(${html(JSON.stringify(group.id))})">本地导入</button><button class="btn btn-accent" onclick="hubPick=false;hubText='';render()">完成</button></span></div>
      <p class="p-note" style="margin:-4px 0 16px">选择要放进这个分类的插件，可以在左边查找。插件仍在原来的分组，用法不变</p>
      <div class="p-pick">${found.sort((a, b) => at(a) - at(b)).map(p => { const on = group.plugins.includes(p.manifest.id)
        return `<button class="p-row ${on ? 'on' : ''}" aria-pressed="${on}" onclick="categoryCmd('put',${html(JSON.stringify({ id: group.id, plugin_id: p.manifest.id, on: !on }))})"><i>${on ? line('<path d="m5 12.500 4.500 4.500L19 7.500"/>') : ''}</i><span class="p-main"><strong>${html(p.manifest.name)}</strong><small>${html(placesOf(p.manifest.id)[0]?.label || '')}</small></span></button>` }).join('') || '<p class="p-note">没有找到这样的插件</p>'}</div>`
  }
  if (words) {
    return `<div class="page-h1"><span>查找插件</span></div><p class="p-note" style="margin:-4px 0 16px">${found.length ? `找到 ${found.length} 个插件` : '没有找到这样的插件'}</p><div class="p-grid">${found.map(rec => pluginCard(s, rec, kind(rec)?.exclusive)).join('')}</div>`
  }
  const note = group.own ? '自己建的分类。插件同时也在原来的分组里，用法不变' : { source: '各平台可以逐个开关，音源脚本在「管理音源」里排序和测试', theme: '同一时间使用其中一个。编辑后保存，立即生效', font: '整个界面的字体，同一时间使用其中一个。导入的字体文件会成为这里的插件，也能用在桌面歌词上', language: '同一时间使用其中一个。编辑后保存，立即生效；没有译文的内容保持原样', layout: '同一时间使用其中一个。编辑后保存，立即生效', 'audio-engine': '同一时间使用其中一个', 'video-engine': '由谁解码插件里的视频，同一时间使用其中一个。浏览器里打开的网页始终由浏览器自己解码', 'video-player': '视频下方的控制条，同一时间使用其中一个。编辑后保存，正在放的视频立即换上' }[group.id] || '可以用 JavaScript 开发自己的插件。编辑后保存，立即生效'
  const members = s.plugins.filter(p => group.plugins.includes(p.manifest.id)).sort((a, b) => a.built_in - b.built_in)
  const local = `<button class="btn" title="插件包、插件文件或音源脚本" onclick="pluginFile(${html(JSON.stringify(group.id))})">本地导入</button>`
  const make = group.id === 'source' ? `<button class="btn btn-accent" onclick="setPage('sources')">管理音源</button>${local}` : group.own ? `<button class="btn btn-accent" onclick="hubPick=true;render()">添加插件…</button><button class="btn" onclick="openCreate()">新建插件</button>${local}<button class="btn" title="更多" onclick="categoryMenu('${group.id}')">更多</button>` : group.id === 'font' ? `<button class="btn btn-accent" onclick="pickFont()">选择字体…</button>${local}<button class="btn" onclick="openGuide()">开发文档</button>` : `<button class="btn btn-accent" onclick="openCreate()">新建插件</button>${local}<button class="btn" onclick="openGuide()">开发文档</button>`
  return `<div class="page-h1"><span ${group.own ? 'data-raw' : ''}>${html(group.label)}</span><span class="p-actions">${make}${button('刷新', { cmd: 'reload-user-plugins' })}</span></div><p class="p-note" style="margin:-4px 0 16px">${note}</p>
    <div class="p-grid">${members.map(rec => pluginCard(s, rec, kind(rec)?.exclusive)).join('') || '<p class="p-note">这个分类里还没有插件</p>'}</div>`
}

// Sound effects. A slider shows its value at once and sends it while it moves; the page is only
// drawn again when it is let go.
let effectsVst = false, vstText = ''
/** The usable plugins that fit what is looked for, the best first. */
const vstFound = all => all.filter(x => !x.error).map(x => [vstText.trim() ? fuzzy(vstText, x.name, x.vendor, x.category) : 0, x]).filter(([n]) => n < Infinity).sort((a, b) => a[0] - b[0]).map(([, x]) => x)
const vstList = fx => {
  const all = fx.plugins.filter(x => !x.error).length, found = vstFound(fx.plugins)
  return `<div class="set-top"><strong>${vstText.trim() ? `可用插件 ${found.length} / ${all}` : `可用插件 ${all}`}</strong></div>` + (found.map(x => `<div class="p-row">
    <div class="p-main"><strong>${html(x.name)}</strong><small>${html(x.vendor)}</small></div>${button('添加', { cmd: 'vst3', action: { op: 'add', path: x.path } })}</div>`).join('')
    || `<span class="p-note">${all ? '没有找到这样的插件' : fx.plugins.length ? '没有可用的插件' : '尚未扫描'}</span>`)
}
const findVst = text => { vstText = text; document.getElementById('vstList').innerHTML = vstList(snap.effects) }
const sound = (op, args = {}) => ({ cmd: 'sound', action: { op, ...args } })
const SLIDERS = {
  gain: v => (v > 0 ? '+' : '') + v,
  dry: v => v + '%', wet: v => v + '%',
  turn: v => v + ' 秒', distance: v => (v / 10).toFixed(1) + ' 米',
  percent: v => +v === 100 ? '原调' : `${v > 100 ? '+' : '−'}${Math.abs(12 * Math.log2(v / 100)).toFixed(1)} 半音`,
}
const slider = (key, value, min, max, action, name, step = 1) =>
  `<input type="range" min="${min}" max="${max}" step="${step}" value="${value}" aria-label="${html(name)}" data-key="${key}" data-slide="${html(JSON.stringify(action))}">`
const slideRow = (name, key, ...rest) => `<label class="fx-row">${name}${slider(key, ...rest, name, key === 'dry' || key === 'wet' ? 10 : 1)}<output>${SLIDERS[key](rest[0])}</output></label>`
let sliding = null
async function slide(input, last) {
  const cmd = JSON.parse(input.dataset.slide)
  cmd.action[input.dataset.key] = +input.value
  if (last) {
    sliding = null
    input.blur()
    return sendCmd(cmd)
  }
  // One request at a time, always with the newest value.
  const busy = sliding
  sliding = cmd
  if (busy) return
  while (sliding) {
    const now = sliding
    await fetch('/api/command?have=' + have(), { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(now) }).catch(() => {})
    if (sliding === now) sliding = null
  }
}
document.addEventListener('input', event => {
  const input = event.target
  if (!input.dataset?.slide) return
  const output = input.parentElement.querySelector('output')
  output.textContent = SLIDERS[input.dataset.key](input.value)
  if (input.dataset.key === 'gain') input.parentElement.className = +input.value ? 'on' : ''
  slide(input, false)
})
document.addEventListener('change', event => { if (event.target.dataset?.slide) slide(event.target, true) })
const saveSound = async op => {
  const name = await ask('新预设的名称')
  if (name?.trim()) sendCmd(sound(op, { name }))
}
function soundCards(x) {
  const { equalizer: eq, rooms, surround, pitch } = x
  const chip = (item, active, op) => `<button class="pill-btn ${item.id === active ? 'on' : ''}" data-cmd="${html(JSON.stringify(sound(op, { id: item.id })))}">${html(item.name)}</button>`
  const card = (title, tools, body) => `<div class="set-card"><div class="set-row"><strong>${title}</strong><span class="p-actions">${tools}</span></div>${body}</div>`
  const note = x.engine === 'all' ? '' : `<p class="p-note">${x.engine === 'equalizer' ? '当前是 MPV 引擎，只有均衡器和保持原调生效。其余音效需要 Rust 原生引擎。' : '当前引擎不经过这些音效，请切换到 Rust 原生引擎。'}</p>`
  const drop = (id, op) => button('删除预设', sound(op, { id }), { ask: `删除预设「${id.slice(4)}」？` })
  const hz = v => v < 1000 ? v : v / 1000 + 'k'
  return note + (!eq.enabled ? disabled('均衡器', 'dsp.equalizer') : card('均衡器',
    (eq.curve ? '' : '<button class="btn" onclick="saveSound(\'save-curve\')">存为预设</button>') + (eq.curve.startsWith('own:') ? drop(eq.curve, 'remove-curve') : '') +
    (eq.curve === 'flat' ? '' : button('重置', sound('curve', { id: 'flat' }))),
    `<div class="plaza-tags">${eq.curves.map(c => chip(c, eq.curve, 'curve')).join('')}</div>
    <div class="fx-eq">${eq.bands.map((v, i) => `<div class="${v ? 'on' : ''}"><output>${SLIDERS.gain(v)}</output>${slider('gain', v, -15, 15, sound('band', { index: i }), hz(eq.hz[i]) + ' Hz')}${hz(eq.hz[i])}</div>`).join('')}</div>`)) +
  (!rooms.enabled ? disabled('环境混响', 'dsp.rooms') : card('环境混响',
    rooms.active && rooms.changed ? '<button class="btn" onclick="saveSound(\'save-room\')">存为预设</button>' + button('还原', sound('room', { id: rooms.active }))
      : rooms.active.startsWith('own:') ? drop(rooms.active, 'remove-room') : '',
    `<div class="plaza-tags">${[{ id: '', name: '关闭' }, ...rooms.list].map(r => chip(r, rooms.active, 'room')).join('')}</div>` +
    (rooms.active ? slideRow('原声音量', 'dry', rooms.dry, 0, 500, sound('levels')) + slideRow('环境音量', 'wet', rooms.wet, 0, 500, sound('levels')) : ''))) +
  `<div class="fx-pair">${!surround.enabled ? disabled('3D 环绕', 'dsp.surround') : card('3D 环绕 <span class="p-note">建议佩戴耳机</span>',
    toggle(surround.on, sound('surround'), 'action.on').replace('<input', '<input aria-label="3D 环绕"'),
    slideRow('环绕一圈', 'turn', surround.turn, 1, 36, sound('surround')) + slideRow('声音距离', 'distance', surround.distance, 1, 30, sound('surround')))}
  ${!pitch.enabled ? disabled('升降调', 'dsp.pitch') : card('升降调', pitch.percent === 100 ? '' : button('重置', sound('pitch', { percent: 100 })),
    slideRow('音调', 'percent', pitch.percent, 50, 150, sound('pitch')) +
    `<div class="set-row"><span class="p-note">倍速播放时保持原调</span>${toggle(pitch.keep, sound('pitch'), 'action.keep').replace('<input', '<input aria-label="倍速播放时保持原调"')}</div>`)}</div>` + (snap.song_key.enabled ? card('歌曲调性', snap.playback.current_track ? `<button class="btn" onclick="openKey()">手动设置…</button>` : '',
    `<p class="p-note" style="margin:0">${snap.playback.current_track ? `<b>${html(keyText(snap.song_key))}</b>　${snap.song_key.own && !snap.song_key.auto ? '手动设置' : '自动识别。不准的话可以手动改，改过的会记住'}` : '播放歌曲后自动识别，也可以手动设置'}</p>`) : '')
}
const soundBar = x => {
  const pick = (items, active, op, label) => `<label class="p-note">${label} <select class="tb-select" onchange="sendCmd(sound('${op}',{id:this.value}))">${items.map(i => `<option value="${html(i.id)}" ${i.id === active ? 'selected' : ''}>${html(i.name)}</option>`).join('')}</select></label>`
  const eq = x.equalizer, own = eq.curve ? [] : [{ id: '', name: '自定义' }]
  return (eq.enabled ? pick([...own, ...eq.curves], eq.curve, 'curve', '均衡器') : '') +
    (x.rooms.enabled ? pick([{ id: '', name: '关闭' }, ...x.rooms.list], x.rooms.active, 'room', '混响') : '')
}

const ACCOUNT_PLATFORMS = [['wy', '网易云音乐'], ['tx', 'QQ 音乐'], ['kg', '酷狗音乐'], ['bili', '哔哩哔哩'], ['qs', '汽水音乐']]
async function pasteCookie() {
  const source = document.getElementById('cookie-source').value
  const cookie = document.getElementById('cookie-text').value.trim()
  if (cookie) await sendCmd({ cmd: 'account', action: { op: 'cookie', source, cookie } })
}

const SYNC_MODES = [
  ['merge_local_remote', '合并，本机优先'], ['merge_remote_local', '合并，对方优先'],
  ['overwrite_local_remote', '本机覆盖对方'], ['overwrite_remote_local', '对方覆盖本机'],
  ['overwrite_local_remote_full', '对方完全改成和本机一样'], ['overwrite_remote_local_full', '本机完全改成和对方一样'],
]
const ago = time => {
  const m = Math.floor((Date.now() - time) / 60000)
  return m < 1 ? '刚刚' : m < 60 ? `${m} 分钟前` : m < 1440 ? `${Math.floor(m / 60)} 小时前` : `${Math.floor(m / 1440)} 天前`
}
const syncServe = () => sendCmd({ cmd: 'sync', action: { op: 'serve', enabled: true, port: Number(document.getElementById('sync-port').value) } })
const cloudSave = () => {
  const value = id => document.getElementById('cloud-' + id).value
  const pass = value('pass')
  return sendCmd({ cmd: 'cloud', action: { op: 'configure', url: value('url').trim(), user: value('user'), path: value('path'), auto: document.getElementById('cloud-auto').checked, ...(pass ? { pass } : {}) } })
}
function editDislikes() {
  const box = document.createElement('dialog')
  box.className = 'pick'; box.style.width = 'min(460px, 92vw)'
  box.innerHTML = `<form method="dialog"><strong>不喜欢的歌曲</strong><p class="p-note">每行一条：歌名@歌手、歌名 或 @歌手</p><textarea class="p-input" name="rules" rows="12" style="width:100%">${html(snap.dislike_rules)}</textarea>
    <div class="pick-end"><button class="btn" value="">取消</button><button class="btn btn-accent" value="go">保存</button></div></form>`
  box.onclose = () => {
    const rules = box.querySelector('textarea').value
    box.remove()
    if (box.returnValue === 'go') sendCmd(rules.trim() ? { cmd: 'set-dislike-rules', rules } : { cmd: 'clear-dislikes' })
  }
  document.body.append(box)
  box.showModal()
}

const PLATFORM_NAMES = { wy: '网易云音乐', tx: 'QQ 音乐', kg: '酷狗音乐', kw: '酷我音乐', mg: '咪咕音乐', qs: '汽水音乐', bili: '哔哩哔哩', git: '歌曲索引' }
const foliaSettings = s => {
  const { link, stage } = s.folia
  const states = {
    link: { waiting: '等待 Folia 连接。请使用 Folia 落雪对接版，在 Folia 里选择「落雪」平台', connected: '已连接 Folia', blocked: 'Folia 正由另一个 LX Music 接管，退出它后会自动切换到这里' },
    stage: {
      waiting: '未检测到 Folia。请打开 Folia，在「设置 → 连接与集成」里开启「舞台模式」，「舞台数据来源」选 Stage API',
      connected: stage.detached ? '已连接 Folia，舞台正被其他来源使用，下一首歌开始时再推送' : `已连接 Folia（端口 ${stage.port}）`,
      paused: 'Folia 已经通过「Folia 对接」连着，舞台推送暂停',
    },
  }
  const card = (op, part, title) => part.enabled ? `<div class="set-card"><div class="set-row"><div class="p-main"><strong>${title}</strong>
    <span class="p-note">${html(part.error || states[op][part.state] || '未开启')}</span></div>${button(part.on ? '关闭' : '开启', { cmd: 'folia', action: { op, enabled: !part.on } }, { cls: part.on ? '' : 'btn-accent' })}</div></div>` : ''
  const cards = card('link', link, '允许 Folia 搜歌、读取我的列表并控制播放') + card('stage', stage, '把正在播放的歌曲推送到 Folia 的歌词舞台')
  return cards && `<div class="s-head">Folia</div>${cards}`
}

// Kept here because the page is drawn anew every second.
let sourceWords = null
const testSources = scripts => sendCmd({ cmd: 'sources', action: { op: 'test', scripts, words: sourceWords || {} } })
const copySourceTest = () => {
  const text = snap.sources.test.blocks.flatMap(b => b.rows.map(r => [b.script, b.label, `${r.level} -> ${r.got || r.kind}`, r.detail, b.song].join(' | '))).join('\n')
  navigator.clipboard?.writeText(text).then(() => toast('已复制测试结果'), () => toast('浏览器不允许复制'))
}

// Lyrics. The page holds every line; a timer marks and centres the playing one.
let snapAt = 0
const playingArt = (track, i) => {
  if (!track) return GRADS[i % GRADS.length]
  // Local covers come from this server, the address only tells songs apart.
  const known = coverOf(track.cover)
  const url = /^https?:/.test(known) ? known.replace(/^http:/, 'https:') : '/api/cover?song=' + encodeURIComponent(track.id)
  return `center/cover url("${new URL(url, location.href).href.replaceAll('"', '%22')}"), ${GRADS[i % GRADS.length]}`
}
let lyricPause = 0
let lyricShown = -1
const lyricTime = () => Math.max(0, songTime() + (snap.playback.lyric_offset_ms || 0))
const songTime = () => {
  const p = snap.playback
  const since = p.playing && !p.loading ? Math.min(3000, performance.now() - snapAt) * p.speed_percent / 100 : 0
  return p.position_ms + since
}
// The picture of a song that has one. It has no sound of its own and goes along with the player's, so
// it can come and go while the song plays. The element lies above its place on the page, which is made
// anew more often than a film should start again.
const film = { v: null, url: '', bad: '', wide: false, jumped: 0 }
const filmHas = s => s.video.enabled && s.video.available && film.bad !== s.playback.current_track?.id
const filmOn = s => s.video.on && filmHas(s)
const showFilm = on => { film.bad = ''; if (on && page !== 'lyrics') toggleLyricsStage(); sendCmd({ cmd: 'video', action: { op: 'show', on } }) }
function filmEnd() {
  if (!film.v) return
  film.v.remove(); film.v.removeAttribute('src'); film.v.load(); film.v = null; film.url = ''
}
async function filmFails(url, id) {
  if (film.url !== url) return
  film.bad = id; filmEnd()
  let why = '浏览器放不了这种格式的视频，继续只放声音'
  try { const r = await fetch(url, { headers: { Range: 'bytes=0-1' } }); if (!r.ok) why = (await r.text()) || why } catch {}
  toast(why); render()
}
function filmFrame() {
  const place = document.querySelector('.lyr-film'), p = snap.playback, id = p.current_track?.id
  if (!place || !id) return filmEnd()
  const url = `/api/film?song=${encodeURIComponent(id)}&quality=${encodeURIComponent(snap.video.wanted)}`
  if (film.url !== url) {
    filmEnd()
    const v = film.v = document.createElement('video')
    v.className = 'film'; v.muted = true; v.playsInline = true; v.disableRemotePlayback = true; v.preload = 'auto'; v.src = film.url = url
    v.onerror = () => filmFails(url, id)
    film.at = ''
  }
  const v = film.v
  if (!v.isConnected) document.getElementById('stage').append(v)
  const box = place.getBoundingClientRect(), base = v.parentNode.getBoundingClientRect()
  const at = [box.left - base.left, box.top - base.top, box.width, box.height].map(n => Math.round(n)).join()
  if (film.at !== at) { film.at = at; const [x, y, w, h] = at.split(','); v.style.cssText = `left:${x}px;top:${y}px;width:${w}px;height:${h}px` }
  v.style.visibility = v.readyState > 1 ? '' : 'hidden'
  if (v.videoWidth && place.dataset.ratio !== String(v.videoWidth / v.videoHeight)) { place.dataset.ratio = v.videoWidth / v.videoHeight; place.style.aspectRatio = place.dataset.ratio; film.ratio = place.dataset.ratio }
  if (!v.readyState) return
  const runs = p.playing && !p.loading, speed = p.speed_percent / 100
  if (runs === v.paused) runs ? v.play().catch(() => {}) : v.pause()
  // While it still loads it is not hurried, that would only start the loading again.
  const now = performance.now(), want = Math.min(songTime() / 1000, v.duration || Infinity), off = v.currentTime - want
  if (v.seeking || runs && v.readyState < 3 && Math.abs(off) < 5) return
  if (Math.abs(off) > (runs ? 1.5 : .06)) {
    if (now - film.jumped > 900) { film.jumped = now; v.currentTime = want + (runs ? .15 : 0) }
  } else if (runs) {
    const rate = speed * (Math.abs(off) < .05 ? 1 : Math.min(1.5, Math.max(.6, 1 - off)))
    if (Math.abs(v.playbackRate - rate) > .02) v.playbackRate = rate
  }
}
document.addEventListener('visibilitychange', () => { if (document.hidden) film.v?.pause() })
const filmQuality = e => menu('画质', ['auto', ...snap.video.qualities].map(q => [q === 'auto' ? '自动' : q, () => sendCmd({ cmd: 'video', action: { op: 'quality', quality: q } }), q === snap.video.wanted]))
function lyricFrame() {
  if (snap) { filmFrame(); sightFrame() }
  const box = document.querySelector('.lyr-lines')
  if (!box || !snap) { lyricShown = -1; if (snap) nowFrame(); return }
  const now = lyricTime()
  nowFrame()
  let i = -1
  for (const l of snap.lyrics_lines) { if (l.time_ms > now) break; i++ }
  const line = box.children[i]
  if (box.dataset.line !== String(i)) {
    box.querySelector('.act')?.classList.remove('act')
    line?.classList.add('act')
    box.dataset.line = i
    lyricShown = -1
  }
  if (lyricShown !== i && Date.now() > lyricPause) {
    const top = line ? lineCenter(box, line) : 0
    box.scrollTo({ top, behavior: box.dataset.ready && snap.options.animations ? 'smooth' : 'instant' })
    box.dataset.ready = '1'
    lyricShown = i
  }
  if (line && snap.playback.playing) {
    const words = snap.options.lyric_words && snap.lyrics_lines[i].words || []
    line.querySelectorAll('b').forEach((b, n) => {
      const part = Math.max(0, Math.min(1, (now - snap.lyrics_lines[i].time_ms - words[n].start) / Math.max(1, words[n].duration)))
      b.style.backgroundPositionX = `${100 - part * 100}%`
    })
  }
}
setInterval(() => { if (page !== 'lyrics') { if (sight.till) sightOff() } else if (document.visibilityState === 'visible') lyricFrame() }, 60)
const VIEWS = [['scroll', '滚动'], ['flow', '流动'], ['steps', '阶梯'], ['tilt', '倾诉']]
const views = () => snap.sing.enabled ? [...VIEWS, ['sing', 'K 歌']] : VIEWS
const viewNow = () => snap.options.lyric_view === 'sing' && !snap.sing.enabled ? 'scroll' : snap.options.lyric_view
const semitones = () => Math.round(12 * Math.log2(snap.sound.pitch.percent / 100))
// Recording the voice and what the computer plays.
const recordAct = (op, args = {}) => ({ cmd: 'record', action: { op, ...args } })
const RECORDS = [['both', '两者都录'], ['voice', '只录麦克风'], ['music', '只录播放器'], ['split', '分成两个文件']]
const RECORD_SOURCES = [['player', '只有播放器'], ['computer', '电脑的全部声音']]
const recordFormats = s => s.transfers.formats.filter(f => f.usable || f.id === s.record.settings.format).map(f => [f.id, f.name])
// What to record, right beside the button that does it.
function recordMenu() {
  const d = snap.record.settings, set = key => ([id, name]) => [name, () => sendCmd(recordAct('set', { settings: { [key]: id } })), d[key] === id]
  Mic.look()
  menu('录什么', [...RECORDS.map(set('what')), null, d.what !== 'music' && ['麦克风', micItems()], ['格式', recordFormats(snap).map(set('format'))], d.what !== 'voice' && !onPhone() && ['音乐来自', RECORD_SOURCES.map(set('source'))], !onPhone() && ['打开录音所在位置', () => sendCmd(recordAct('reveal'))]].filter(it => it !== false), { plain: true })
}
// How far the lyrics of this song are moved, and by how much one press moves them.
const secs = (ms, sign) => (sign && ms > 0 ? '+' : '') + ms / 1000
const typedSecs = text => { const v = parseFloat(String(text ?? '').replace(/[，,]/, '.').replace('－', '-')); return Number.isFinite(v) ? Math.round(v * 1000) : null }
const lyricStep = ms => sendCmd({ ...options(), action: { op: 'set', settings: { lyric_step: ms } } })
const moveLyric = args => sendCmd({ cmd: 'adjust-lyric-offset', ...args })
function lyricSteps() {
  const now = snap.options.lyric_step, usual = [50, 100, 200, 500, 1000, 2000, 5000]
  return [...[...new Set([...usual, now])].sort((a, b) => a - b).map(ms => [secs(ms) + ' 秒', () => lyricStep(ms), ms === now]), null,
    ['自定义…', async () => { const ms = typedSecs(await ask('每按一次移动多少秒', secs(now), 'inputmode="decimal"')); if (ms > 0) lyricStep(ms) }]]
}
// The sizes of what runs by while singing along.
function singSizeItems() {
  const o = snap.options, sizes = (key, all) => [...new Set([...all, o[key]])].sort((a, b) => a - b).map(n => [n + '%', () => sendCmd(options({ [key]: n })), n === o[key]])
  return [['下方的字', sizes('sing_words', [60, 80, 100, 125, 150, 200, 250])], ['音高区高度', sizes('sing_band', [40, 60, 80, 100, 125, 150, 200])], ['上方的歌词', sizes('lyric_size', [70, 85, 100, 120, 140])]]
}
const singSizes = () => menu('大小', singSizeItems(), { plain: true })
// Taking the voice out with a plugin of the user.
const voiceAct = (op, args = {}) => ({ cmd: 'sing', action: { op, ...args } })
const voicePlugin = path => sendCmd(voiceAct('plugin', { path }))
const voiceScan = ['扫描电脑上的插件', () => sendCmd({ cmd: 'vst3', action: { op: 'scan' } })]
function voiceMenu() {
  const v = snap.sing.voice, any = snap.effects.plugins.some(p => !p.error)
  if (!any && !v.path) return menu(snap.effects.scanning ? '正在扫描插件…' : '还没有扫描过插件', snap.effects.scanning ? [] : [voiceScan], { plain: true })
  if (!v.path) return pickVoice()
  menu(v.on && v.trouble ? `${v.name}：${v.state}` : v.name, [micHere() && ['打开插件界面', () => sendCmd(voiceAct('editor'))], ['换一个插件…', pickVoice], ['不用插件', () => voicePlugin('')], null, voiceScan].filter(it => it !== false), { plain: true, whole: v.on && v.trouble })
}
/** All plugins, with a field to find one. */
function pickVoice() {
  const box = document.createElement('dialog')
  box.className = 'pick ask'
  box.innerHTML = `<form method="dialog"><strong>选一个能去掉人声的插件</strong><input class="p-input" autocomplete="off" placeholder="搜索名称、缩写、厂商或类型"><div class="pick-list"></div><div class="pick-end"><button class="btn" value="scan">重新扫描</button><button class="btn" value="">取消</button></div></form>`
  const input = box.querySelector('input'), list = box.querySelector('.pick-list')
  const show = () => {
    const text = input.value.trim()
    const found = snap.effects.plugins.filter(p => !p.error).map(p => [text ? fuzzy(text, p.name, p.vendor, p.category) : 0, p]).filter(([n]) => n < Infinity).sort((a, b) => a[0] - b[0])
    list.innerHTML = found.map(([, p]) => `<button type="button" class="${p.path === snap.sing.voice.path ? 'on' : ''}" data-path="${html(p.path)}" data-raw><span>${html(p.name)}</span><small>${html(p.vendor)}</small></button>`).join('') || `<p class="p-note">${html(say('没有找到这样的插件'))}</p>`
  }
  input.oninput = show
  input.onkeydown = e => { if (e.key === 'Enter') { e.preventDefault(); list.querySelector('button')?.click() } }
  list.onclick = e => { const one = e.target.closest('button'); if (one) { box.close(); voicePlugin(one.dataset.path) } }
  box.onclick = e => { if (e.target === box) box.close() }
  box.onclose = () => { box.remove(); if (box.returnValue === 'scan') voiceScan[1]() }
  document.body.append(box); show(); box.showModal(); if (!small()) input.focus()
}
const voiceKeys = (v, short) => !v.enabled ? '' : !v.path ? '<button class="btn" title="用 VST3 插件去掉原唱，音高也听得更准" onclick="voiceMenu()">消音 ▾</button>'
  : `<button class="btn ${v.on ? 'on' : ''}" title="去掉原唱，只留伴奏" data-cmd="${html(JSON.stringify(voiceAct('voice', { on: !v.on })))}">消音</button>${short ? '' : `<button class="btn voice-pick" title="插件界面、换插件" onclick="voiceMenu()"><span data-raw>${html(v.name)}</span> ▾</button>`}`
const recordTime = r => {
  const t = r.started ? Math.max(0, Math.floor((Date.now() - r.started) / 1000)) : 0, two = n => String(n).padStart(2, '0')
  return t < 3600 ? `${Math.floor(t / 60)}:${two(t % 60)}` : `${Math.floor(t / 3600)}:${two(Math.floor(t / 60) % 60)}:${two(t % 60)}`
}
// The clock runs without a new state of the player.
function tapeTick() {
  if (snap?.record?.on) for (const e of document.querySelectorAll('[data-recording]')) e.textContent = recordTime(snap.record)
}
setInterval(() => { if (!document.hidden) tapeTick() }, 500)
function recordGroup(s) {
  const r = s.record
  if (!r.enabled) return disabled('录音插件', 'lyrics.recorder')
  const d = r.settings, set = key => [recordAct('set'), 'action.settings.' + key]
  return group('录音', [
    row('录音', button(r.on ? '停止录音' : '开始录音', recordAct('toggle'), { cls: r.on ? 'btn-accent' : '' }) + (r.on ? `<output data-recording data-raw></output>` : ''), r.on ? '正在录音' : r.error || '录下麦克风的人声、播放器的声音，或者两者都录。直播歌词和 K 歌里也有录音按钮'),
    row('录什么', choose(d.what, RECORDS, ...set('what')), '录的是原始声音，不降噪，也不加效果。外放时麦克风会把歌再录一遍，戴耳机唱最清楚'),
    row('麦克风', `${r.on || r.testing ? micMeter : ''}<span data-mics data-raw>${choose(d.mic, micList(r), ...set('mic'))}</span>` + button(r.testing ? '停止' : '试音', recordAct('test', { on: !r.testing }), { off: r.on }), r.testing ? '对着麦克风说话，绿条会跟着动' : '录音、K 歌的音高和听歌识曲都用这一个'),
    d.what !== 'voice' && !onPhone() && row('音乐来自', choose(d.source, RECORD_SOURCES, ...set('source')), '只有播放器时，其他程序的声音不会录进去。在浏览器网页里发声时要选电脑的全部声音'),
    row('格式', choose(d.format, recordFormats(s), ...set('format')), 'FLAC、ALAC 和 WAV 是无损的，MP3 和 AAC 文件更小'),
    row('保存位置', pathField(entry(d.folder, '默认位置', ...set('folder')), '选择录音的保存位置', '', r.folder) + (d.folder ? button('恢复默认', recordAct('set', { settings: { folder: '' } })) : '') + (onPhone() ? '' : button('打开', recordAct('reveal'))), r.folder),
    d.what !== 'music' && row('人声音量', range(d.voice, 0, 300, '%', ...set('voice'))),
    d.what !== 'voice' && row('音乐音量', range(d.music, 0, 300, '%', ...set('music'))),
    !['music', 'voice'].includes(d.what) && row('人声提前', range(d.ahead, 0, 500, ' 毫秒', ...set('ahead')), '录出来人声比伴奏慢时调大，用蓝牙耳机时常常需要'),
  ])
}
// What devices share. Of sources and plugins single ones can be left out.
const SYNC_KINDS = [['list', '歌单', ''], ['dislike', '不喜欢的歌曲', ''], ['settings', '设置', '选方向同步时才复制，之后两台各用各的'], ['source', '自定义音源', '互相补上缺少的音源和新版本'], ['plugin', '自己安装的插件', '主题、布局、字体和脚本插件']]
const syncThings = kind => snap.plugins.filter(p => !p.built_in && (groupOf(p.manifest) === 'source') === (kind === 'source') && ['source', 'plugin'].includes(kind)).map(p => [`${kind}:${kind === 'source' ? p.manifest.name : p.manifest.id}`, p.manifest.name])
function syncPick(kind) {
  const out = snap.sync.left_out
  menu(kind === 'source' ? '同步哪些音源' : '同步哪些插件', syncThings(kind).map(([one, name]) => { const on = !out.includes(one); return [name, () => sendCmd({ cmd: 'sync', action: { op: 'pick', one, enabled: !on } }).then(() => syncPick(kind)), on] }), { plain: true })
}
const tapeKey = s => !s.record.enabled ? '' : `<button class="btn ${s.record.on ? 'on' : ''}" title="在运行播放器的设备上录音，保存位置在「设置」里" data-cmd="${html(JSON.stringify(recordAct('toggle')))}">${s.record.on ? `<span>停止</span> <span data-recording data-raw></span>` : '录音'}</button>`
/** What the one row of a phone leaves out. */
function singMore() {
  const s = snap, n = semitones(), v = s.sing.voice, tune = by => () => sendCmd(sound('pitch', { percent: Math.round(100 * 2 ** (by / 12)) }))
  if (s.record.enabled && micHere()) Mic.look()
  menu('', [
    s.sound.pitch.enabled && [`变调 ${n > 0 ? '+' : ''}${n}`, Array.from({ length: 20 }, (_, i) => 7 - i).map(by => [by ? (by > 0 ? '+' : '') + by : '原调', tune(by), by === n])],
    v.enabled && v.path && ['消音插件…', voiceMenu],
    s.record.enabled && micHere() ? ['麦克风', [...micItems(), ...micTry()]] : Voice.on() && ['选择麦克风', () => Voice.pick()],
    s.record.enabled && !s.record.on && ['录什么…', recordMenu],
    s.playback.current_track && ['找伴奏', findBacking],
    ['大小', singSizeItems()],
  ].filter(Boolean), { plain: true })
}
const singKeys = s => {
  const n = semitones(), turn = v => sound('pitch', { percent: Math.round(100 * 2 ** (v / 12)) })
  const tune = !s.sound.pitch.enabled ? '' : `<span class="sing-tune"><em>变调</em>${button('−', turn(n - 1), { off: n <= -12 })}<button class="btn" title="恢复原调" data-cmd="${html(JSON.stringify(sound('pitch', { percent: 100 })))}">${n > 0 ? '+' : ''}${n}</button>${button('+', turn(n + 1), { off: n >= 7 })}</span>`
  const mic = `<button class="btn ${Voice.on() ? 'on' : ''}" title="把你唱的音高画在下方，不会录音" onclick="${Voice.on() ? 'Voice.stop();render()' : 'Voice.start().then(render)'}">麦克风音高</button>${s.record.enabled && micHere() ? '' : Voice.on() ? `<button class="btn mic-pick" title="选择麦克风" aria-label="选择麦克风" onclick="Voice.pick()">${micMeter}<span>▾</span></button>` : ''}`
  // One microphone for both, so its name is always there.
  const which = !s.record.enabled || !micHere() ? '' : `<button class="btn mic-pick" title="麦克风：录音和音高都用这一个" onclick="micMenu()">${micMeter}<span data-raw>${html(micName(s.record))}</span> ▾</button>`
  const v = s.sing.voice, state = s.effects.scanning && !v.path ? `正在扫描插件 ${s.effects.scanning}` : v.on && v.state ? v.state : s.sing.busy ? '正在听音高…' : s.sing.error || (s.sing.heard ? '音高由程序听出，仅供参考' : s.sing.lines.length ? '歌曲缓冲完后显示音高' : '')
  const tape = !s.record.enabled ? '' : `${tapeKey(s)}${s.record.on ? '' : `<button class="btn" title="选择录什么" onclick="recordMenu()">${RECORDS.find(r => r[0] === s.record.settings.what)?.[1] || ''} ▾</button>`}`
  // On a phone one row is all there is room for: what is pressed while singing, and the rest behind the last button.
  if (compact()) return `<div class="sing-keys">${carView() ? tune : ''}${voiceKeys(v, true)}${v.on && v.trouble ? `<button class="btn sing-trouble" title="${html(state)}" onclick="voiceMenu()">消音出错</button>` : ''}<button class="btn ${Voice.on() ? 'on' : ''}" title="把你唱的音高画在下方，不会录音" onclick="${Voice.on() ? 'Voice.stop();render()' : 'Voice.start().then(render)'}">麦克风音高</button>${tapeKey(s)}<button class="btn" title="更多" onclick="singMore()">${Voice.on() || micHere() && (s.record.on && s.record.settings.what !== 'music' || s.record.testing) ? micMeter : ''}更多 ▾</button></div>`
  return `<div class="sing-keys">${tune}${voiceKeys(v)}${which}${mic}${tape}${s.playback.current_track ? '<button class="btn" onclick="findBacking()">找伴奏</button>' : ''}<button class="btn" title="字和音高区的大小" onclick="singSizes()">大小 ▾</button><small class="${v.on && v.trouble ? 'trouble' : state && state === s.sing.error ? 'long' : ''}" title="${html(state)}">${html(state)}</small></div>`
}
// The lyrics page on the whole screen. All of the page goes there, so that messages, the list and the
// menus are seen as well, with a bar of its own for the player: the user may have taken parts out of the other.
const full = { on: false, wide: false, moved: 0, left: 0, held: null, sought: 0, tap: 0 }
const fullBar = () => document.getElementById('fullBar')
const fullLyrics = () => (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen()).catch(() => toast('无法全屏'))
document.addEventListener('fullscreenchange', () => {
  const on = document.fullscreenElement === document.documentElement && page === 'lyrics'
  if (on === full.on || !snap) return
  // A picture fills the screen at first, the lyrics can be put beside it.
  if (on) { full.wide = film.wide; film.wide = true } else { film.wide = full.wide; full.left = performance.now() }
  full.on = on
  document.documentElement.classList.toggle('full', on)
  clearInterval(full.timer)
  if (on) { full.timer = setInterval(fullFrame, 200); fullWake() }
  render()
})
function fullWake() { full.moved = performance.now(); if (full.on) document.documentElement.classList.remove('rest') }
const fullEnd = () => snap.playback.duration_sec || (film.v && isFinite(film.v.duration) ? film.v.duration : 0)
const fullSeek = ms => { ms = Math.round(Math.max(0, Math.min(ms, fullEnd() * 1000 || ms))); full.held = ms; full.sought = performance.now(); fullWake(); fullFrame(); sendCmd({ cmd: 'seek-ms', position_ms: ms }) }
const fullStep = by => fullSeek((full.held ?? songTime()) + by)
/** Follows the song, and leaves the picture alone after a while without the mouse. */
function fullFrame() {
  if (!full.on || !snap) return
  const bar = fullBar(), seek = bar.querySelector('.full-seek'), end = fullEnd() * 1000, now = performance.now()
  if (full.sought && now - full.sought > 900) { full.held = null; full.sought = 0 }
  const at = Math.min(end || Infinity, Math.max(0, full.held ?? songTime()))
  const time = ms => fmtSec(Math.floor(ms / 1000) || 0).replace('--:--', '00:00'), [from, to] = bar.querySelectorAll('.full-time span')
  if (from.textContent !== time(at)) from.textContent = time(at)
  const all = end ? time(end) : '--:--'
  if (to.textContent !== all) to.textContent = all
  seek.disabled = !end; seek.max = end || 1; seek.value = at
  seek.style.setProperty('--at', (end ? at / end * 100 : 0) + '%'); seek.setAttribute('aria-valuetext', `${time(at)} / ${all}`)
  const busy = full.held !== null || bar.matches(':hover, :has(:focus-visible)') || document.querySelector('dialog[open]') || queueBox.open || !snap.playback.playing
  if (busy) full.moved = Math.max(full.moved, now - 1500)
  document.documentElement.classList.toggle('rest', now - full.moved > 2800)
}
const speedItems = () => [...new Set([50, 75, 100, 110, 125, 150, 175, 200, snap.playback.speed_percent])].sort((a, b) => b - a).map(v => [(v / 100).toFixed(2) + 'x', () => setSpeedWebAware(v), v === snap.playback.speed_percent])
const fullSpeeds = () => menu('播放速度', speedItems())
const fullModes = () => menu('播放模式', snap.playback_modes.map((m, i) => [m, () => sendCmd({ cmd: 'set-playback-mode', index: i }), i === snap.playback.active_mode_idx]))
function fullDraw() {
  // Lyrics own the document element. A plugin iframe controls its own fullscreen session.
  if (document.fullscreenElement === document.documentElement && page !== 'lyrics') return void document.exitFullscreen().catch(() => {})
  const bar = fullBar()
  if (bar.hidden === full.on) bar.hidden = !full.on
  if (!full.on) return
  const p = snap.playback, t = p.current_track, s = snap, off = p.muted || !p.volume
  const key = (name, icon, act, cls = '') => `<button class="full-key ${cls}" title="${name}" aria-label="${name}" onclick="${act}">${icon}</button>`
  const text = (name, title, act, cls = '') => `<button class="btn ${cls}" title="${title}" onclick="${act}">${name}</button>`
  const jump = (n, d) => `<svg width="30" height="30" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.700" stroke-linecap="round" stroke-linejoin="round"><path d="${d}"/><text x="12" y="15.300" font-size="7.500" font-weight="700" text-anchor="middle" fill="currentColor" stroke="none">${n}</text></svg>`
  const picture = filmOn(s), film2 = picture && !document.querySelector('.lyr.sing')
  const keys = `<div class="full-song"><strong data-raw>${html(t ? t.title : 'LX Music')}</strong><small data-raw>${html(t?.artist || '')}</small></div>
    <div class="full-play">${key('上一首', NOW_ICONS.prev, "sendCmd({cmd:'prev-track'})")}${key('后退 10 秒', jump(10, 'M8.500 3.200 5.500 5.700l3 2.500M5.800 5.700H12a7.600 7.600 0 1 1-7.600 7.600'), 'fullStep(-10000)')}${key(p.playing ? '暂停' : '播放', p.playing ? NOW_ICONS.pause : NOW_ICONS.play, 'togglePlayWebAware()', 'main')}${key('前进 10 秒', jump(10, 'M15.500 3.200l3 2.500-3 2.500M18.200 5.700H12a7.600 7.600 0 1 0 7.600 7.600'), 'fullStep(10000)')}${key('下一首', NOW_ICONS.next, "sendCmd({cmd:'next-track'})")}</div>
    <div class="full-more">${text(html(s.playback_modes[p.active_mode_idx] || '播放模式'), '播放模式', 'fullModes()')}${text((p.speed_percent / 100).toFixed(2).replace(/0$/, '') + 'x', '播放速度', 'fullSpeeds()', p.speed_percent === 100 ? '' : 'on')}${film2 ? text('歌词', film.wide ? '显示歌词' : '放大画面', 'film.wide=!film.wide;render()', film.wide ? '' : 'on') : ''}
      ${key(p.muted ? '取消静音' : '静音', line('<path d="M4 9.500v5h3.500L12 18.500v-13L7.500 9.500z"/>' + (off ? '<path d="M16 9.500l5 5M21 9.500l-5 5"/>' : '<path d="M15.500 9a4.200 4.200 0 0 1 0 6M18 6.500a7.800 7.800 0 0 1 0 11"/>')), "sendCmd({cmd:'set-muted',muted:!snap.playback.muted})")}<input type="range" class="full-volume" min="0" max="100" aria-label="音量" oninput="this.style.setProperty('--at',this.value+'%')" onchange="setVolWebAware(+this.value);this.blur()">
      ${key('播放列表', ICONS.queue, 'showQueue(!queueBox.open)')}${key('退出全屏', line('<path d="M9.500 4.500v5h-5M14.500 4.500v5h5M9.500 19.500v-5h-5M14.500 19.500v-5h5"/>'), 'fullLyrics()')}</div>`
  // The mouse leaves no button marked behind, or the bar would stay for it.
  bar.onclick ||= e => { if (e.detail) document.activeElement?.closest('#fullBar button')?.blur() }
  if (!bar.firstElementChild) bar.innerHTML = `<div class="full-time"><span>00:00</span><input type="range" class="full-seek" min="0" step="100" aria-label="播放进度" oninput="full.held=+this.value;full.sought=0;fullFrame()" onchange="fullSeek(+this.value);this.blur()"><span></span></div><div class="full-keys"></div>`
  const box = bar.querySelector('.full-keys')
  if (box.last !== keys) { box.last = keys; box.innerHTML = keys }
  const volume = box.querySelector('.full-volume')
  if (!volume.matches(':active')) { volume.value = p.muted ? 0 : p.volume; volume.style.setProperty('--at', volume.value + '%') }
  fullFrame()
}
/** One click on the picture stops or goes on, two leave the full screen; in the page it changes its size. */
function filmClick(e) {
  if (!full.on) { film.wide = !film.wide; return render() }
  if (full.woke) return void (full.woke = false)
  clearTimeout(full.tap)
  if (e.detail > 1) return fullLyrics()
  full.tap = setTimeout(togglePlayWebAware, 240)
}
for (const kind of ['pointermove', 'pointerdown', 'wheel']) document.addEventListener(kind, e => {
  if (!full.on) return
  // A finger brings the bar first, only the next one does something.
  if (kind === 'pointerdown') full.woke = e.pointerType === 'touch' && document.documentElement.classList.contains('rest')
  fullWake()
}, { capture: true, passive: true })
// The keys a video has everywhere, unless the user gave them another meaning.
document.addEventListener('keydown', e => {
  if (!full.on || e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || document.querySelector('dialog[open]') || e.target.closest?.('input:not([type=range]), textarea, select')) return
  const p = snap.playback, louder = by => setVolWebAware(Math.max(0, Math.min(100, p.volume + by)))
  const act = { ' ': () => e.target.closest?.('button, [role=button]') || togglePlayWebAware(), ArrowLeft: () => fullStep(-5000), ArrowRight: () => fullStep(5000), ArrowUp: () => louder(5), ArrowDown: () => louder(-5), f: fullLyrics, F: fullLyrics }[e.key]
  if (!act || e.repeat && [' ', 'f', 'F'].includes(e.key)) return
  if (e.key !== ' ' || !e.target.closest?.('button')) e.preventDefault()
  fullWake(); act()
})
function findBacking() {
  const name = snap.playback.current_track.title.replace(/[（(【\[].*$/, '').trim() + ' 伴奏'
  document.getElementById('globalSearch').value = name
  searchLists = false
  submitSearch(name)
}
const rgbOf = c => c.match(/[0-9a-f]{2}/gi).map(v => parseInt(v, 16)), brightness = ([r, g, b]) => r * 0.3 + g * 0.59 + b * 0.11
/** How much light a colour gives, 0 to 1, as the eye sees it (WCAG). */
const glow = c => rgbOf(c).reduce((n, v, i) => n + [0.2126, 0.7152, 0.0722][i] * (v < 11 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4), 0)
/** Whether nearly black stands out more on this colour than white. */
const isLight = c => (glow(c) + 0.05) ** 2 > 1.05 * (glow('#1B1B1F') + 0.05)
/** The colour of the words on the lyrics page: the chosen one, or the one that can be read there, as `ink_on` does it. */
const lyricInk = l => l.lyric_ink || (l.lyric_back && isLight(lyricSeen(l)) ? '#1B1B1F' : '#FFFFFF')
const mixed = (a, b, part) => { const to = rgbOf(b); return '#' + rgbOf(a).map((v, i) => Math.round(v + (to[i] - v) * part).toString(16).padStart(2, '0')).join('') }
/** Whether the picture behind the window shows through the colour of the lyrics page, and the colour seen there on the whole, as `lyric_seen` does it. */
const lyricThrough = l => !!(l.lyric_back && l.lyric_clear && snap.theme.picture)
const lyricSeen = l => { const t = snap.theme; return lyricThrough(l) ? mixed(l.lyric_back, mixed(middles[t.picture] || t.bg_canvas, t.bg_canvas, t.dim / 100), l.lyric_clear / 100) : l.lyric_back }
/** The middle colours of the pictures seen so far. */
const middles = {}
function findMiddle(picture, url) {
  if (picture in middles) return
  middles[picture] = ''
  const img = new Image()
  img.onload = () => {
    const c = Object.assign(document.createElement('canvas'), { width: 16, height: 16 }), pen = c.getContext('2d'), sum = [0, 0, 0]
    pen.drawImage(img, 0, 0, 16, 16)
    const d = pen.getImageData(0, 0, 16, 16).data
    for (let i = 0; i < d.length; i++) if (i % 4 < 3) sum[i % 4] += d[i] / 256
    middles[picture] = mixed('#000000', '#' + sum.map(v => Math.round(v).toString(16).padStart(2, '0')).join(''), 1)
    wearAgain()
  }
  img.src = url
}
/** Shows a picture once it is there, and the one before it until then: no flash while a slider moves. */
let softNow = '', softWant = ''
function softened(url) {
  if (url === softWant) return softNow
  softWant = url
  const img = new Image()
  img.onload = () => { if (softWant === url) { softNow = url; wearAgain() } }
  img.src = url
  return softNow
}
/** What lies behind the words: on the page itself, and in the example in the settings, which has a card behind it. */
function lyricGround(l, t, id) {
  const plain = l.lyric_back || '#2a1a20'
  if (!lyricThrough(l)) return [plain, plain]
  const rgba = (c, a) => `rgba(${rgbOf(c).join()},${a})`, sheet = c => `linear-gradient(${c},${c})`
  const moves = MOVES.test(t.picture), url = `/api/theme-picture?id=${encodeURIComponent(id)}&v=${encodeURIComponent(t.picture)}${moves ? '&still=1' : ''}`
  findMiddle(t.picture, url + '&blur=100')
  const veil = rgba(l.lyric_back, 1 - l.lyric_clear / 100), shown = softened(moves || !l.lyric_blur ? url : `${url}&blur=${l.lyric_blur}`)
  const whole = `${sheet(veil)}, ${sheet(rgba(t.bg_canvas, t.dim / 100))}, ${shown ? `url("${shown}") center/cover no-repeat fixed, ` : ''}${t.bg_canvas}`
  return [moves ? veil : whole, whole]
}
const lightAccent = () => {
  const [r, g, b] = rgbOf(snap.theme.accent), own = lyricSeen(snap.layout), level = 170 / Math.max(12, brightness([r, g, b]))
  if (own && isLight(own)) return `rgb(${[r, g, b].map(v => Math.round(v * 90 / Math.max(90, brightness([r, g, b]))))})`
  return `rgb(${[r, g, b].map(v => Math.round(Math.min(255, v * level) * 0.75 + 64))})`
}
// The stage draws as often as something on it moves.
let playTimer = 0
function playFrame() {
  playTimer = 0
  const canvas = page === 'lyrics' && document.visibilityState === 'visible' && document.querySelector('.lyr-play canvas')
  if (!canvas || !snap) return
  const o = snap.options, at = lyricTime(), lines = snap.lyrics_lines, p = snap.playback
  if (viewNow() === 'sing') {
    const score = Voice.score()
    const { wait } = Sing.draw(canvas, snap.sing.lines, lines, { at, scale: Math.min(1.4, o.lyric_size / 100), accent: lightAccent(), ink: lyricInk(snap.layout), mark: lyricInk(snap.layout), shade: snap.layout.lyric_back && 'transparent', still: !o.animations, words: o.sing_words / 100, tall: o.sing_band / 100, voice: Voice.on() ? Voice.trace : null, note: score === null ? '' : say(`音准 ${score}%`) })
    if (p.playing) playTimer = wait ? setTimeout(playFrame, wait) : requestAnimationFrame(playFrame)
    return
  }
  const s = Stage.draw(canvas, lines, { style: o.lyric_view, at, scale: o.lyric_size / 100, accent: lightAccent(), ink: lyricInk(snap.layout), sparks: o.lyric_sparks })
  const next = lines.findIndex(l => l.time_ms > at), now = lines[(next < 0 ? lines.length : next) - 1]
  const notes = (o.swap_lyrics ? ['roman', 'translation'] : ['translation', 'roman']).map(k => p['show_' + k] && now?.[k]).filter(Boolean)
  const foot = [...notes, lines[next]?.text ?? ''].map(t => `<p>${html(t)}</p>`).join('')
  if (canvas.nextElementSibling.dataset.text !== foot) { canvas.nextElementSibling.innerHTML = foot; canvas.nextElementSibling.dataset.text = foot }
  if (!p.playing) return
  playTimer = s.wait > 20 ? setTimeout(playFrame, s.wait) : requestAnimationFrame(playFrame)
}
// A new page, a new state, or another position while nothing plays.
function playNow() {
  if (!playTimer) playFrame()
}
setInterval(playNow, 250)
// The bars under the cover. The connection only stays open while they are seen and move.
const spectrum = { goal: [], now: [], source: null, analyser: null, frame: 0 }
function spectrumFrame() {
  spectrum.frame = 0
  const el = document.querySelector('.lyr-bars')
  const seen = el && page === 'lyrics' && document.visibilityState === 'visible'
  const playing = seen && snap?.playback.playing
  if (playing && !webOut && !spectrum.source) {
    spectrum.source = new EventSource('/api/spectrum')
    spectrum.source.onmessage = e => { spectrum.goal = JSON.parse(e.data) }
  } else if ((!playing || webOut) && spectrum.source) {
    spectrum.source.close()
    spectrum.source = null
    spectrum.goal = []
  }
  if (playing && webOut) spectrum.goal = heardHere()
  if (!seen) return
  const count = 48
  let moving = false
  spectrum.now = Array.from({ length: count }, (_, i) => {
    const goal = (spectrum.goal[i] || 0) / 100, now = spectrum.now[i] || 0
    const next = now + (goal - now) * (goal > now ? 0.5 : 0.22)
    if (next > 0.004) moving = true
    return next > 0.004 ? next : 0
  })
  const scale = devicePixelRatio || 1, w = Math.round(el.clientWidth * scale), h = Math.round(el.clientHeight * scale)
  if (el.width !== w || el.height !== h) { el.width = w; el.height = h }
  const c = el.getContext('2d')
  c.clearRect(0, 0, w, h)
  const wide = Math.max(2, Math.min(4 * scale, w / count * 0.62))
  const ink = rgbOf(lyricInk(snap.layout)).join()
  spectrum.now.forEach((v, i) => {
    const tall = Math.max(wide, v * h)
    c.fillStyle = `rgba(${ink},${0.22 + v * 0.55})`
    c.beginPath()
    c.roundRect(i * (w - wide) / (count - 1), h - tall, wide, tall, wide / 2)
    c.fill()
  })
  if (moving || playing) spectrum.frame = requestAnimationFrame(spectrumFrame)
}
// Sound that this browser plays itself never passes through the program.
function heardHere() {
  const el = document.getElementById('webAudio')
  if (!el.captureStream || !el.src) return []
  try {
    if (spectrum.of !== el.src) {
      const stream = el.captureStream()
      if (!stream.getAudioTracks().length) return []
      spectrum.context ||= new AudioContext()
      spectrum.analyser = new AnalyserNode(spectrum.context, { fftSize: 2048, smoothingTimeConstant: 0.6 })
      spectrum.context.createMediaStreamSource(stream).connect(spectrum.analyser)
      spectrum.of = el.src
    }
    const data = new Uint8Array(1024)
    spectrum.analyser.getByteFrequencyData(data)
    const edge = i => 45 * (15000 / 45) ** (i / 48) / spectrum.context.sampleRate * 2048
    return Array.from({ length: 48 }, (_, i) => {
      const from = Math.max(1, Math.round(edge(i)))
      return Math.max(...data.subarray(from, Math.max(from + 1, Math.round(edge(i + 1))))) / 2.55
    })
  } catch { return [] }
}
setInterval(() => { if (!spectrum.frame && (page === 'lyrics' || spectrum.source)) spectrumFrame() }, 250)
document.addEventListener('visibilitychange', () => { if (spectrum.source) spectrumFrame() })

// Word positions are bytes of the UTF-8 text.
const lyricWords = l => {
  if (!l.words?.length || !snap.options.lyric_words) return html(l.text)
  const bytes = new TextEncoder().encode(l.text)
  const cut = (a, b) => html(new TextDecoder().decode(bytes.slice(a, b)))
  return l.words.map(w => `<b>${cut(w.from, w.to)}</b>`).join('')
}
const finderAct = (op, args = {}) => ({ cmd: 'lyric-finder', action: { op, ...args } })
const finderGap = s => !s ? '' : Math.abs(s) < 60 ? `${s > 0 ? '+' : ''}${s} 秒` : `${s > 0 ? '+' : '-'}${Math.floor(Math.abs(s) / 60)}:${String(Math.abs(s) % 60).padStart(2, '0')}`
async function lyricsFrom(file) {
  const raw = await file.arrayBuffer()
  let text
  try { text = new TextDecoder(new Uint8Array(raw)[0] === 0xff ? 'utf-16le' : 'utf-8', { fatal: true }).decode(raw) } catch { text = new TextDecoder('gb18030').decode(raw) }
  sendCmd(finderAct('write', { text, file: file.name }))
}
function finderFile() {
  chooseFile('.lrc,.txt', lyricsFrom)
}
// A lyric file dropped on the lyrics belongs to the playing song.
document.addEventListener('dragover', e => { if (page === 'lyrics' && [...e.dataTransfer.items].some(i => i.kind === 'file')) e.preventDefault() })
document.addEventListener('drop', e => {
  if (page !== 'lyrics' || !e.dataTransfer.files.length) return
  e.preventDefault()
  const file = [...e.dataTransfer.files].find(f => /\.(lrc|txt)$/i.test(f.name))
  file && snap.playback.current_track ? lyricsFrom(file) : toast(file ? '还没有播放歌曲' : '请拖入 .lrc 或 .txt 歌词文件')
})
const finderPanel = d => {
  const row = f => {
    const on = d.preview.id === f.id, v = d.preview
    let open = ''
    if (on) {
      const now = v.lines.filter(l => l.time_ms <= snap.playback.position_ms).length - 1, from = Math.max(0, Math.min(now - 1, v.lines.length - 6))
      const kinds = [v.words && '逐字', v.translation && '翻译', v.roman && '罗马音'].filter(Boolean).join(' · ')
      open = v.loading ? '<p>正在读取歌词…</p>' : v.error ? `<p>${html(v.error)}</p>`
        : v.lines.slice(from, from + 6).map((l, i) => `<p class="${from + i === now ? 'now' : ''}">${html(l.text)}</p>`).join('') + `<div class="find-use">${button('使用这份歌词', finderAct('use', { id: f.id }), { cls: 'on' })}<span>${kinds}</span></div>`
    }
    return `<div class="find-row ${on ? 'on' : ''} ${f.doubtful ? 'weak' : ''}"><div class="find-head" role="button" tabindex="0" data-cmd="${html(JSON.stringify(finderAct('preview', { id: f.id })))}"><div><b>${html(f.title)}</b><small>${html(f.artist)}</small></div>
      <small>${html([f.platform, f.length, finderGap(f.gap)].filter(Boolean).join(' · '))}</small></div>${open}</div>`
  }
  const tab = (id, name) => button(name, finderAct('search', { source: id }), { cls: d.source === id ? 'on' : '' })
  const none = d.loading ? '正在搜索…' : d.failed.length ? '没有连上平台，请重试' : '没有找到歌词，换个关键词试试'
  return `<div class="talk find"><div class="find-top"><strong>选择歌词</strong>${button('完成', finderAct('close'))}</div>
    <div class="find-from"><input class="find-text" value="${html(d.text)}" aria-label="搜索歌词" placeholder="歌名 歌手" ${send(finderAct('search'), 'action.text')}><button class="btn" title="也可以把歌词文件拖到这里" onclick="finderFile()">导入本地歌词…</button>${snap.lyrics_lines.length ? '<button class="btn" onclick="saveFile(\'what=lyrics\')">导出歌词文件…</button>' : ''}</div>
    <div class="find-tabs">${[['all', '全部'], ['kg', '酷狗'], ['tx', 'QQ'], ['wy', '网易云'], ['kw', '酷我'], ['mg', '咪咕'], ['qs', '汽水']].map(t => tab(...t)).join('')}</div>
    ${d.chosen ? `<div class="find-tabs"><span>现在使用：${html(d.chosen)}</span>${button('恢复自动歌词', finderAct('restore'))}</div>` : ''}
    ${d.found.map(row).join('') || `<div class="lyr-none">${none}</div>`}
    ${d.failed.length ? `<div class="find-tabs"><span>${html(d.failed.join('、'))}没有回应</span></div>` : ''}</div>`
}
const keyAct = (op, args = {}) => ({ cmd: 'song-key', action: { op, ...args } })
const keyNow = d => { const ms = snap.playback.position_ms; let i = d.segments.length ? 0 : -1; d.segments.forEach((x, n) => { if (x.at_ms <= ms) i = n }); return i }
const keyText = d => { const now = d.segments[keyNow(d)]; return now ? now.name : d.busy ? '识别调性…' : '歌曲调性' }
const keyTag = (d, cls = 'lyr-key') => d.enabled && snap.playback.current_track ? button(keyText(d), keyAct(d.open ? 'close' : 'open'), { cls: cls + (d.open ? ' on' : '') }) : ''
/** Opens the settings of the key from anywhere: at the button in the bar, or on the page of the lyrics if the bar has none. */
function openKey() {
  const at = document.querySelector('.lcd-key[data-key]')
  if (!compact() && at?.offsetWidth && page !== 'lyrics') return showKey(true)
  if (page !== 'lyrics') toggleLyricsStage()
  phoneWords = true
  sendCmd(keyAct('open'))
}
/** What the playing song has in the bar: its key and the heart. */
const lcdMore = t => {
  if (!t) return ''
  const d = snap.song_key, now = d.segments[keyNow(d)], name = t.liked ? '取消喜欢' : '喜欢'
  return (filmHas(snap) ? `<button class="lcd-key ${snap.video.on && page === 'lyrics' ? '' : 'none'}" title="看这首歌的视频，声音不会断" onclick="showFilm(!(snap.video.on&&page==='lyrics'))">视频</button>` : '') + (d.enabled ? `<button class="lcd-key ${now ? '' : 'none'}" data-key title="歌曲调性，点击可以手动设置" onclick="compact()?openKey():showKey()">${now ? html(now.name.slice(0, -3)) : d.busy ? '识别中' : '调性'}</button>` : '')
    + `<button class="icon-mini ${t.liked ? 'liked' : ''}" title="${name}" aria-label="${name}" onclick="likeNow()"><svg width="17" height="17" viewBox="0 0 24 24" fill="${t.liked ? 'currentColor' : 'none'}" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round">${HEART}</svg></button>`
}
/** The settings of the key, below the button in the bar. On the page of the lyrics they have a place of their own. */
const keyPop = { on: false, box: null }
function showKey(on = !keyPop.on) {
  if (on === keyPop.on) return
  keyPop.on = on
  if (on) {
    keyPop.box = document.createElement('div')
    keyPop.box.className = 'key-pop'
    keyPop.box.setAttribute('role', 'dialog')
    keyPop.box.setAttribute('aria-label', '歌曲调性')
    document.body.append(keyPop.box)
    drawKey()
    sendCmd(keyAct('look'))
  } else { keyPop.box.remove(); keyPop.box = null }
}
function drawKey() {
  const from = document.querySelector('.lcd-key[data-key]'), box = keyPop.box
  if (!box) return
  if (!from || !from.offsetWidth || !snap.playback.current_track) return showKey(false)
  // A slider that is being moved stays as it is.
  if (box.querySelector('input:active')) return
  const body = keyPanel(snap.song_key, '<button class="btn" onclick="showKey(false)">完成</button>')
  if (box.body !== body) { const top = box.scrollTop; box.body = body; box.innerHTML = body; box.scrollTop = top }
  const r = from.getBoundingClientRect(), gap = 10, [T, R, B, L] = edges(), below = innerHeight - B - r.bottom - 2 * gap, above = r.top - T - 2 * gap, up = below < Math.min(box.scrollHeight, 420) && above > below
  box.style.maxHeight = (up ? above : below) + 'px'
  box.style.left = Math.max(L + gap, Math.min((r.left + r.right - box.offsetWidth) / 2, innerWidth - R - box.offsetWidth - gap)) + 'px'
  box.style.top = up ? 'auto' : r.bottom + gap + 'px'
  box.style.bottom = up ? innerHeight - r.top + gap + 'px' : 'auto'
}
document.addEventListener('pointerdown', e => { if (keyPop.on && !keyPop.box.contains(e.target) && !e.target.closest?.('.lcd-key')) showKey(false) }, true)
document.addEventListener('keydown', e => { if (keyPop.on && e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); showKey(false) } }, true)
addEventListener('resize', () => showKey(false))

/** The heart is for the favourites alone. Every other list is a step further, see `collect`. */
const likeNow = () => { const t = snap.playback.current_track; if (t) sendCmd({ cmd: 'toggle-like', track_id: t.id }) }
/** Where the playing song is kept: any list of the library, and the lists of accounts. */
function collect() {
  const p = snap.playback, t = p.current_track
  if (!t) return
  const items = []
  if (pluginOn('library.native-sqlite')) {
    for (const l of snap.playlists.filter(l => l.id.startsWith('native:') && !['native:history', 'native:queue'].includes(l.id))) {
      const on = p.kept_in.includes(l.id)
      items.push([l.name, () => sendCmd(listsCmd('put', { list_id: l.id, track_id: t.id, on: !on })), on, l.id === 'native:favorites' ? LIST_ICONS[l.id] : SONGS_ICON])
    }
    items.push(['新建歌单…', async () => { const name = await ask('歌单名称'); if (name?.trim()) sendCmd(listsCmd('add', { track_ids: [t.id], new_list: name.trim() })) }])
  }
  const d = snap.accounts, fits = a => a.source === t.platform || a.source !== 'bili'
  if (d.enabled) {
    items.push(null)
    for (const a of d.accounts.filter(fits)) {
      const lists = a.playlists.filter(l => l.editable).map(l => [l.name, () => sendCmd({ cmd: 'account', action: { op: 'add', id: a.id, playlist: l.id, tracks: [t.id] } }), undefined, SONGS_ICON])
      items.push([`${a.label} · ${a.nickname}`, lists.length ? lists : [[a.loading ? '正在加载…' : '没有可以收藏的歌单', null]], undefined, PLATFORM_ICON])
    }
    if (!d.accounts.some(fits)) items.push(['登录平台账号，收藏到平台歌单…', () => setPage('accounts'), undefined, PLATFORM_ICON])
  }
  menu('添加到歌单', items, { head: { art: playingArt(t, 0), title: t.title, note: '添加到歌单' } })
}
const PLATFORM_ICON = '<circle cx="12" cy="8" r="4"/><path d="M4 20.500c1-4.200 4-6 8-6s7 1.800 8 6"/>'
const NOTE_NAMES = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'F#', 'G', 'Ab', 'A', 'Bb', 'B']
const keyPanel = (d, shut = button('完成', keyAct('close'))) => {
  const ms = snap.playback.position_ms, time = v => `${Math.floor(v / 60000)}:${String(Math.floor(v / 1000) % 60).padStart(2, '0')}`
  const now = d.segments[keyNow(d)], own = d.segments[d.selected], minor = !!own?.minor, hand = d.own && !d.auto
  const origin = { user: '手动设置', library: '来自内置曲库' }[d.origin] || `自动识别 · 可信度 ${now?.sure}%`
  const about = now ? `${now.camelot} · ${origin}${d.shift ? ` · 变调 ${d.shift > 0 ? '+' : ''}${d.shift}` : ''}` : d.busy ? '整首歌听完只要几秒' : d.error || '不等识别也可以在下面手动设置'
  const pick = (label, on, op, args) => button(label, keyAct(op, args), { cls: on ? 'on' : '' })
  return `<div class="talk find"><div class="find-top"><strong>歌曲调性</strong>${shut}</div>
    <div class="key-now"><b>${html(now ? now.name : d.busy ? '正在识别…' : d.error ? '没有结果' : '等待歌曲缓冲完')}</b><small>${html(about)}</small></div>
    <div class="key-mode" role="group" aria-label="使用哪一个">${[['自动识别', false], ['手动设置', true]].map(([n, own]) => `<button class="${own === hand ? 'on' : ''}" aria-pressed="${own === hand}" data-cmd="${html(JSON.stringify(keyAct('use', { own })))}">${n}</button>`).join('')}</div>
    <p class="key-hint">${hand ? d.hand_over ? '已记住，以后播放这首歌都用你设置的调，Auto-Tune 也用它' : '已记住，以后播放这首歌都用你设置的调' : d.own ? '这首歌现在用自动识别的结果，你设置的调还留着' : '改过的调会记住，以后播放这首歌都用它'}</p>
    <div class="key-mode" role="group" aria-label="歌曲调性">${[['整首统一', true], ['分段设置', false]].map(([n, on]) => `<button class="${on === d.whole ? 'on' : ''}" aria-pressed="${on === d.whole}" data-cmd="${html(JSON.stringify(keyAct('whole', { on })))}">${n}</button>`).join('')}</div>
    ${d.whole ? '<p class="key-hint">整首歌用同一个调，Auto-Tune 中途不会换调</p>' : ''}
    ${d.whole ? '' : `<div class="find-tabs">${d.segments.map((x, i) => pick(`${time(x.at_ms)}  ${x.name.slice(0, -3)}`, i === d.selected, 'select', { index: i })).join('')}${button('+ 从现在分段', keyAct('split'))}</div>`}
    ${d.segments.length > 1 ? `<div class="find-tabs">${button('删除这一段', keyAct('remove', { index: d.selected }))}${d.selected ? button('提前 1 秒', keyAct('move', { at_ms: Math.max(0, own.at_ms - 1000) })) + button('延后 1 秒', keyAct('move', { at_ms: own.at_ms + 1000 })) : ''}</div>` : ''}
    <p class="key-hint"><b>${hand ? '我的调' : '改成手动'}</b>　点一个音名，再选大调或小调</p>
    <div class="key-notes">${NOTE_NAMES.map((n, i) => pick(n, own?.note === i, 'note', { note: i, minor })).join('')}</div>
    <div class="key-notes two">${['大调', '小调'].map((n, i) => pick(n, own && minor === !!i, 'note', { note: own?.note ?? 0, minor: !!i })).join('')}</div>
    <div class="find-tabs">${hand ? '' : button('重新识别', keyAct('listen'))}${d.own ? button('删除我设置的', keyAct('restore')) : ''}</div>
    <div class="find-top key-sync"><div><b>同步给 Auto-Tune</b><small>${!d.hand_over ? '播放时把调性告诉机架里的 Auto-Tune' : d.retune_to ? `修音速度 ${d.retune}（0 最硬）· MIDI 控制器 14 · ${html(d.retune_to)}` : '没有 MIDI 输出，修音速度要在 Auto-Tune 里调'}</small></div>${toggle(d.hand_over, keyAct('set'), 'action.hand_over')}</div>
    ${d.hand_over && d.retune_to ? range(d.retune, 0, 100, '', keyAct('set'), 'action.retune') : ''}</div>`
}
let talkNew = false
const talkCount = n => n < 1e4 ? n : n < 1e8 ? (n / 1e4).toFixed(1).replace('.0', '') + '万' : (n / 1e8).toFixed(1).replace('.0', '') + '亿'
const talkTime = t => !t ? '' : Date.now() - t < 30 * 864e5 ? ago(t) : new Date(t).toLocaleDateString('zh-CN')
const talkHead = (c, more = '') => `<div class="talk-head"><b>${html(c.user || '匿名用户')}</b><span>${html([talkTime(c.time), c.place].filter(Boolean).join(' · '))}</span>${more}</div>`
const commentPanel = d => {
  const done = button('完成', { cmd: 'comments', action: { op: 'close' } })
  if (!d.available) return `<div class="lyr-none">${d.platform ? html(d.platform) + '没有提供歌曲评论' : '本地歌曲没有评论'}<br>${done}</div>`
  const part = talkNew ? d.new : d.hot
  const act = (op, args = {}) => ({ cmd: 'comments', action: { op, ...args } })
  const tab = (is, name, p) => `<button class="${talkNew === is ? 'on' : ''}" onclick="talkNew=${is};render()">${name} ${p.total ? talkCount(p.total) : ''}</button>`
  const item = (c, i) => `<div class="talk-item"><div class="talk-face" style="${coverStyle(c.avatar, i)}"></div><div>
    ${talkHead(c, c.likes ? `<i>${talkCount(c.likes)} 赞</i>` : '')}<p>${html(c.text)}</p>
    ${c.pictures.length ? `<div class="talk-pics">${c.pictures.map(u => `<a href="${html(u)}" target="_blank" rel="noreferrer noopener" style="${coverStyle(u, i)}"></a>`).join('')}</div>` : ''}
    ${c.replies.length ? `<div class="talk-reply">${c.replies.map(r => `${talkHead(r)}<p>${html(r.text)}</p>`).join('')}</div>` : ''}</div></div>`
  const foot = part.loading ? '<span class="talk-head">正在加载…</span>' : part.error ? button('加载失败，重试', act('more', { hot: !talkNew }))
    : part.more ? button('加载更多', act('more', { hot: !talkNew })) : `<span class="talk-head">${part.list.length ? '没有更多评论了' : '还没有评论'}</span>`
  return `<div class="talk"><div class="talk-tabs">${tab(false, '热门', d.hot)}${tab(true, '最新', d.new)}${done}</div>${part.list.map(item).join('')}${foot}</div>`
}

let plazaAll = false
const plazaCmd = (op, args = {}) => sendCmd({ cmd: 'plaza', action: { op, ...args } })
const pickCategory = id => { plazaAll = false; plazaCmd('open', { tag: id }) }
// The next page is asked for before the end comes into view.
document.addEventListener('scroll', e => {
  const v = snap?.plaza, box = e.target
  if (page === 'songlist' && !plazaAll && !v?.order && v?.more && !v.loading && !v.error && box.scrollHeight - box.scrollTop - box.clientHeight < 500) {
    v.loading = true
    plazaCmd('more')
  }
}, true)

// Suggestions below the search box.
let tipTimer = 0, tipPick = -1, tipText = ''
const searchBox = () => document.getElementById('globalSearch')
const closeTips = () => { clearTimeout(tipTimer); tipText = ''; tipPick = -1; document.getElementById('searchTips').hidden = true }
// A delayed blur must not cancel suggestions typed after returning to the box.
const closeBlurredTips = () => { if (document.activeElement !== searchBox()) closeTips() }
/** Empties the box. The search page shows the words to begin with again. */
function clearSearch() {
  searchBox().value = ''
  if (page === 'search') triggerOnlineSearch('')
  else closeTips()
  searchBox().focus()
}
const takeTip = word => { searchBox().value = word; triggerOnlineSearch(word) }
function drawTips() {
  const pop = document.getElementById('searchTips'), at = searchBox().getBoundingClientRect()
  const list = tipText && snap.search.tips_for === tipText ? snap.search.tips : []
  pop.hidden = !list.length
  pop.innerHTML = list.map((w, i) => `<div class="${i === tipPick ? 'on' : ''}" onmousedown="event.preventDefault()" onclick="takeTip(this.textContent)">${html(w)}</div>`).join('')
  pop.style.top = at.bottom + 6 + 'px'
  pop.style.left = Math.max(8, Math.min(at.left, innerWidth - 300)) + 'px'
}
function searchTyped() {
  // An edit replaces the highlighted suggestion immediately, even if
  // Enter arrives before the next lookup. Arrow keys do not fire input.
  closeTips()
  tipTimer = setTimeout(async () => {
    const text = searchBox().value.trim()
    tipText = text
    await sendCmd({ cmd: 'search', action: { op: 'tips', source: searchSrc, text } })
    // The answer comes from the platform a moment later.
    for (let i = 0; i < 10 && text && tipText === text; i++) {
      drawTips()
      if (snap.search.tips_for === text && snap.search.tips.length && i > 1) break
      await new Promise(done => setTimeout(done, 200))
      await load()
    }
  }, 220)
}
function searchKey(event) {
  if (event.isComposing || event.keyCode === 229) return
  const list = document.getElementById('searchTips').hidden ? [] : snap.search.tips
  const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
  if (event.key === 'Enter') triggerOnlineSearch(searchBox().value)
  else if (event.key === 'Escape') list.length || !searchBox().value ? closeTips() : clearSearch()
  else if (step && list.length) {
    event.preventDefault()
    tipPick = tipPick < 0 ? (step > 0 ? 0 : list.length - 1) : (tipPick + step + list.length) % list.length
    searchBox().value = list[tipPick]
    drawTips()
  }
}
const askHot = () => { if (snap.plugins.some(p => p.enabled && p.manifest.id === 'library.hot-search')) sendCmd({ cmd: 'search', action: { op: 'hot', source: searchSrc } }) }

// Results grow while the reader comes near their end.
let moreAsked = 0
document.addEventListener('scroll', e => {
  const v = snap?.search, box = e.target
  if (page === 'search' && lastQuery && v?.more && !(searchLists && v.order) && !v.loading_more && !v.error && Date.now() - moreAsked > 800 && box.scrollHeight - box.scrollTop - box.clientHeight < 500) {
    moreAsked = Date.now()
    sendCmd({ cmd: 'search', action: { op: 'more' } })
  }
}, true)

// Controls for settings. `path` says where the new value goes in the command.
const send = (cmd, path) => `data-send="${html(JSON.stringify(cmd))}" data-path="${path}"`
const toggle = (on, cmd, path) => `<input type="checkbox" class="switch" ${on ? 'checked' : ''} ${send(cmd, path)}>`
const choose = (now, items, cmd, path) => `<select class="tb-select" ${send(cmd, path)}>${items.map(([v, name]) => `<option value="${html(v)}" ${String(v) === String(now) ? 'selected' : ''}>${html(name)}</option>`).join('')}</select>`
const range = (now, min, max, unit, cmd, path) => `<input type="range" min="${min}" max="${max}" value="${now}" ${send(cmd, path)} data-unit="${unit}"><output>${now}${unit}</output>`
const entry = (now, hint, cmd, path) => `<input class="p-input" value="${html(now)}" placeholder="${html(hint)}" ${send(cmd, path)}>`
const row = (name, control, note = '') => `<div class="s-row${name.startsWith('　') ? ' sub' : ''}${/class="p-input|<\/select><button/.test(control) ? ' wide' : /<\/(button|a)>\s*<(button|a)/.test(control) ? ' many' : ''}"><div><span>${html(name)}</span>${note ? `<small>${html(note)}</small>` : ''}</div><div class="p-actions">${control}</div></div>`
const card = (title, rows) => `<div class="s-head">${html(title)}</div><div class="s-card">${rows.join('')}</div>`
const group = (title, rows) => {
  rows = rows.filter(Boolean)
  return !shelves ? card(title, rows) : shelves.find ? shelves.find(title, rows) : shelves.part(title, rows)
}
/** While the settings are put together: what takes the rows of each group, see `settingsPage` and `settingsFound`. */
let shelves = null, settingsFind = '', settingsMore = new Set()
const rowName = r => (r.match(/^<div class="s-row[^>]*><div><span>([^<]*)/) || [])[1] || ''
const withShelves = (how, f) => { shelves = how; try { return f() } finally { shelves = null } }
/** What few people need waits at the end behind 「高级设置」. A row that begins with a space belongs to the one above it. */
function settingsPage(s, tab) {
  const names = new Set((ADVANCED_TABLE.trim().split('\n').map(l => l.trim().split('\t')).find(l => l[0] === tab)?.[1] || '').split('|')), rest = []
  let count = 0
  const part = (title, rows) => {
    let to = false
    const late = [], usual = rows.filter(r => { const name = rowName(r); if (!name.startsWith('　')) to = names.has(name); if (to) late.push(r); return !to })
    if (late.length) { rest.push(card(title, late)); count += late.length }
    return usual.length ? card(title, usual) : ''
  }
  const body = withShelves({ part }, () => SETTINGS[tab](s)), open = settingsMore.has(tab)
  return body + (count ? `<button class="s-more ${open ? 'on' : ''}" aria-expanded="${open}" onclick="settingsMore.${open ? 'delete' : 'add'}('${tab}');render()"><span>高级设置</span><small>${count} 项</small>${line(open ? '<path d="m6 15 6-6 6 6"/>' : '<path d="m6 9 6 6 6-6"/>')}</button><div class="s-rest" ${open ? '' : 'hidden'}>${rest.join('')}</div>` : '')
}
/** Every setting whose name, note or group says all the words. They work right there. */
function settingsFound(s, tabs) {
  const same = SAME_WORDS.toLowerCase().trim().split('\n').map(l => l.trim().split('|')), both = text => `${text} ${say(text)}`.toLowerCase()
  const words = settingsFind.toLowerCase().split(/\s+/).filter(Boolean).map(w => [w, ...same.filter(l => l.includes(w)).flat()])
  // All the words in the place or the text, and at least one in the text.
  const meant = (place, text) => { const has = t => w => w.some(x => t.includes(x)), p = has(place), t = has(text); return words.every(w => p(w) || t(w)) && words.some(t) }
  let tab, out = []
  const find = (title, rows) => {
    let to = false
    const own = meant(both(tab[1]), both(title)), place = both(tab[1]) + both(title)
    const fits = rows.filter(r => { const name = rowName(r); if (!name.startsWith('　') || !to) to = own || meant(place, both(name) + both((r.match(/<small>([^<]*)/) || [])[1] || '')); return to })
    if (fits.length) out.push(card(`${tab[1]} › ${title}`, fits))
    return ''
  }
  for (tab of tabs) {
    withShelves({ find }, () => tryDraw(() => SETTINGS[tab[0]](s), () => ''))
    if (tab[0] === 'keys' && (meant('', both('快捷键')) || s.hotkeys.list.some(h => meant(both('快捷键'), both(h.name || ''))))) out.push(card(tab[1], [row('快捷键', `<button class="btn" onclick="settingsFind='';settingsTab='keys';render()">打开</button>`)]))
  }
  return out.join('') || `<p class="p-note">没有找到「${html(settingsFind)}」。换个说法试试，或者到「插件中心」里找</p>`
}
document.addEventListener('change', async event => {
  const input = event.target
  if (!input.dataset?.send) return
  const cmd = JSON.parse(input.dataset.send), path = input.dataset.path.split('.'), last = path.pop()
  const value = input.type === 'checkbox' ? input.checked : input.type === 'range' || input.dataset.number !== undefined ? +input.value : input.dataset.words !== undefined ? input.value.split(/\s+/).filter(Boolean) : input.value
  path.reduce((at, key) => at[key] ??= {}, cmd)[last] = value
  input.blur()
  const result = await sendCmd(cmd)
  // Shows the real value again after one that was refused.
  if (!result?.ok) { document.getElementById('stage').lastPage = null; render() }
})
document.addEventListener('input', event => {
  const input = event.target
  if (input.type === 'range' && input.dataset?.send) input.nextElementSibling.textContent = input.value + input.dataset.unit
})

// The colours of the lyrics page: hue from 0 to 360, saturation and brightness in percent.
const toHsv = c => {
  const [r, g, b] = rgbOf(c).map(v => v / 255), most = Math.max(r, g, b), d = most - Math.min(r, g, b)
  const hue = !d ? 0 : most === r ? (g - b) / d : most === g ? (b - r) / d + 2 : (r - g) / d + 4
  return [(hue * 60 + 360) % 360, most ? d / most * 100 : 0, most * 100]
}
const fromHsv = ([h, s, v]) => '#' + [5, 3, 1].map(n => {
  const k = (n + h / 60) % 6
  return Math.round((v - v * s / 100 * Math.max(0, Math.min(k, 4 - k, 1))) * 2.55).toString(16).padStart(2, '0')
}).join('').toUpperCase()
/** The parts of the colours in use. A grey has no hue: without these the sliders would jump on the way through one. */
const wordTones = {}
const toneOf = (key, now) => (wordTones[key]?.hex === now ? wordTones[key] : wordTones[key] = { hex: now, hsv: toHsv(now) }).hsv
const TONE_UNITS = ['°', '%', '%']
/** What a slider would make of the colour along its way. */
const toneTrack = (hsv, part) => `linear-gradient(90deg,${(part ? [0, 25, 50, 75, 100] : [0, 60, 120, 180, 240, 300, 360]).map(v => fromHsv(part ? hsv.map((was, i) => i === part ? v : was) : [v, 100, 100])).join()})`
/** Below the choice, so that nobody has to leave the settings to see what a colour does. */
const toneRows = (key, now) => {
  if (!now) return []
  const hsv = toneOf(key, now)
  return [row('　颜色代码', `<input class="p-input tone-code" value="${html(now)}" placeholder="#353535" spellcheck="false" autocapitalize="characters" data-code="${key}">`),
    ...['　色相', '　饱和度', '　明度'].map((name, i) => row(name, `<input type="range" class="tone" min="0" max="${i ? 100 : 359}" value="${Math.round(hsv[i])}" data-tune="${key}" data-part="${i}" style="--track:${toneTrack(hsv, i)}"><output>${Math.round(hsv[i])}${TONE_UNITS[i]}</output>`))]
}
const tuneRange = (key, now) => `<input type="range" min="0" max="100" value="${now}" data-tune="${key}"><output>${now}%</output>`
/** A code with or without its sign, short or long. Anything else is left for the player to refuse. */
const typedColor = text => {
  const digits = text.trim().replace(/^[#＃]+/, ''), long = digits.length === 3 ? digits.replace(/./g, '$&$&') : digits
  return /^[\da-f]{6}$/i.test(long) ? '#' + long.toUpperCase() : text.trim()
}
/** What a held slider makes of the layout, before the player hears of it. */
let tuning = null
document.addEventListener('input', event => {
  const { tune: key, part } = event.target.dataset || {}
  if (!key) return
  const value = +event.target.value
  if (part === undefined) {
    event.target.nextElementSibling.textContent = value + '%'
    tuning = { ...tuning, [key]: value }
  } else {
    const hsv = [...wordTones[key].hsv]; hsv[part] = value
    wordTones[key] = { hex: fromHsv(hsv), hsv }
    event.target.nextElementSibling.textContent = value + TONE_UNITS[part]
    document.querySelectorAll(`[data-tune="${key}"][data-part]`).forEach(el => el.style.setProperty('--track', toneTrack(hsv, +el.dataset.part)))
    document.querySelector(`[data-code="${key}"]`).value = wordTones[key].hex
    tuning = { ...tuning, [key]: wordTones[key].hex }
  }
  applyTheme()
})
document.addEventListener('change', async event => {
  const { tune, code, themeCode } = event.target.dataset || {}
  if (themeCode) {
    const text = event.target.value
    event.target.blur()
    if (!(await sendCmd(appearance('edit', { theme: { [themeCode]: typedColor(text) } })))?.ok) redraw()
    return
  }
  if (!tune && !code) return
  let layout = tuning
  if (code) layout = { [code]: typedColor(event.target.value) }
  event.target.blur()
  if (!layout) return
  const done = await sendCmd(arrangeCmd('set', { layout }))
  if (tuning === layout || code) tuning = null
  applyTheme()
  if (!done?.ok) redraw()
})

// Shortcuts. Keys are named by their place, so they do not depend on the language of the keyboard.
let recording = null
const KEY_CODES = { Space: 'space', ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down', Enter: 'enter', NumpadEnter: 'enter', Tab: 'tab', Home: 'home', End: 'end', PageUp: 'pageup', PageDown: 'pagedown', Insert: 'insert', Delete: 'delete', Backspace: 'backspace', Pause: 'pause', NumpadAdd: 'numadd', NumpadSubtract: 'numsub', NumpadMultiply: 'nummul', NumpadDivide: 'numdiv', NumpadDecimal: 'numdot', Minus: '-', Equal: '=', BracketLeft: '[', BracketRight: ']', Semicolon: ';', Quote: "'", Comma: ',', Period: '.', Slash: '/', Backslash: '\\', Backquote: '`' }
const KEY_NAMES = { ctrl: 'Ctrl', alt: 'Alt', shift: 'Shift', win: 'Win', space: '空格', left: '←', right: '→', up: '↑', down: '↓', enter: '回车', tab: 'Tab', home: 'Home', end: 'End', pageup: 'PgUp', pagedown: 'PgDn', insert: 'Insert', delete: 'Delete', backspace: 'Backspace', pause: 'Pause', numadd: '小键盘 +', numsub: '小键盘 -', nummul: '小键盘 *', numdiv: '小键盘 /', numdot: '小键盘 .', mediaplay: '播放键', medianext: '下一首键', mediaprev: '上一首键', mediastop: '停止键' }
const MAC_KEYS = { ctrl: '⌃', alt: '⌥', shift: '⇧', win: '⌘' }
const keyLabel = key => key.split('+').filter(Boolean).map(k => snap.system === 'macos' && MAC_KEYS[k] || KEY_NAMES[k] || (/^num\d$/.test(k) ? '小键盘 ' + k[3] : k.toUpperCase())).join(' + ')
function keyOf(e) {
  const code = e.code, key = KEY_CODES[code] || (/^(Key[A-Z]|Digit\d|F\d+)$/.test(code) ? code.replace(/^(Key|Digit)/, '').toLowerCase() : /^Numpad\d$/.test(code) ? 'num' + code.slice(6) : '')
  return key && [e.ctrlKey && 'ctrl', e.altKey && 'alt', e.shiftKey && 'shift', e.metaKey && 'win', key].filter(Boolean).join('+')
}
const redraw = () => { document.getElementById('stage').lastPage = null; render() }
function recordKey(scope, action) { recording = { scope, action }; redraw() }
/** The cursor goes into the search box, for which a folded sidebar comes back. */
async function focusSearch() {
  if (snap.layout.sidebar_hidden && !compact()) { await sendCmd(arrangeCmd('set', { layout: { sidebar_hidden: false } })); render() }
  document.getElementById('globalSearch').select()
}
// Those for the window of the program do nothing here.
const HERE = { 'toggle-play': () => togglePlayWebAware(), 'focus-search': () => focusSearch(), 'new-list': () => quickCreatePlaylist(), 'add-files': () => addLocal() }
const ELSEWHERE = ['toggle-hide', 'toggle-min', 'min', 'close']
document.addEventListener('keydown', async e => {
  if (!snap) return
  const key = keyOf(e)
  if (recording) {
    e.preventDefault(); e.stopPropagation()
    if (e.key !== 'Escape' && !key) return
    const args = recording
    recording = null
    if (e.key !== 'Escape') await sendCmd({ cmd: 'hotkeys', action: { op: 'set', ...args, key: ['delete', 'backspace'].includes(key) ? '' : key } })
    return redraw()
  }
  if (!key || !snap.hotkeys.local_on || !pluginOn('integration.tray-hotkeys') || document.querySelector('dialog[open]') || e.target.closest?.('input, textarea, select, [contenteditable]')) return
  // Space and Enter press a focused button.
  if ((key === 'space' || key === 'enter') && e.target.closest?.('button, a, [role=button]')) return
  const action = snap.hotkeys.list.find(h => h.local === key)?.action
  if (!action || !inApp && ELSEWHERE.includes(action)) return
  e.preventDefault()
  if (ELSEWHERE.includes(action)) return void fetch('/api/window?do=' + action, { method: 'POST' })
  if (e.repeat && !/^(volume|seek)-/.test(action)) return
  HERE[action] ? HERE[action]() : sendCmd({ cmd: 'hotkeys', action: { op: 'press', action } })
}, true)
document.addEventListener('pointerdown', () => { if (recording) { recording = null; setTimeout(redraw) } }, true)

// Lists as a whole and several songs at once.
const listsCmd = (op, args = {}) => ({ cmd: 'lists', action: { op, ...args } })
const pluginOn = id => !!snap.plugins.find(x => x.manifest.id === id)?.enabled
// Fields that find while one types, with a cross that empties them.
const findBox = (to, words, label) => `<span class="find-box ${words ? 'has' : ''}" data-find="${to}"><input class="p-input" type="text" enterkeyhint="search" autocomplete="off" placeholder="${label}" aria-label="${label}" value="${html(words)}"><button class="find-x" type="button" title="清空" aria-label="清空">${ICONS.remove}</button></span>`
const FINDERS = { settings: words => {
  settingsFind = words.trim()
  // The field stays, it is being typed into.
  const stage = document.getElementById('stage'), was = stage.querySelector('.set-body'), fresh = document.createElement('div')
  fresh.innerHTML = PAGES.settings(snap)
  if (was) { was.replaceWith(fresh.querySelector('.set-body')); stage.lastPage = PAGES.settings(snap); sayAll(stage.querySelector('.set-body')); paintRanges() }
}, list: keyword => sendCmd({ cmd: 'filter-current-playlist', keyword }), queue: words => findQueued(words) }
const findSoon = {}
function leaveSettings() {
  clearTimeout(findSoon.settings)
  delete findSoon.settings
  settingsFind = ''
}
function finding(field, wait) {
  const box = field.closest('.find-box')
  box.classList.toggle('has', !!field.value)
  const to = box.dataset.find, list = snap.active_playlist_id
  clearTimeout(findSoon[to])
  findSoon[to] = setTimeout(() => {
    delete findSoon[to]
    if (to === 'settings' && (page !== 'settings' || !field.isConnected)) return
    if (to !== 'list' || snap.active_playlist_id === list) FINDERS[to](field.value)
  }, wait)
}
const findField = e => e.target.matches?.('.find-box input') ? e.target : null
// Letters on their way to a Chinese word are not looked for.
document.addEventListener('input', e => { if (findField(e) && !e.isComposing) finding(e.target, 160) })
document.addEventListener('compositionend', e => { if (findField(e)) finding(e.target, 0) })
document.addEventListener('keydown', e => { if (e.key === 'Escape' && findField(e)?.value && !e.isComposing) { e.stopPropagation(); e.target.value = ''; finding(e.target, 0) } }, true)
document.addEventListener('click', e => {
  const field = e.target.closest?.('.find-x')?.parentElement.querySelector('input')
  if (field) { field.value = ''; field.focus(); finding(field, 0) }
})
/** While somebody types there, the field stays and only what it found is drawn again. */
function keepFinding(stage, body) {
  const field = document.activeElement
  if (page !== 'library' || !field?.matches('#stage .find-box input') || !stage.lastPage || stage.finds !== snap.active_playlist_id) { stage.finds = page === 'library' ? snap.active_playlist_id : ''; return false }
  if (stage.lastPage === body) return true
  const fresh = document.createElement('div')
  fresh.innerHTML = body
  const [was, now] = [stage.querySelector('.list-name'), fresh.querySelector('.list-name')]
  if (was && now) was.replaceWith(now)
  // Buttons come and go with the songs, around the field.
  const box = field.closest('.find-box'), next = fresh.querySelector('.list-tools .find-box')
  if (next) {
    const tools = box.parentNode, all = [...next.parentNode.childNodes], at = all.indexOf(next)
    for (const old of [...tools.childNodes]) if (old !== box) old.remove()
    all.slice(0, at).forEach(n => tools.insertBefore(n, box))
    all.slice(at + 1).forEach(n => tools.appendChild(n))
  }
  // All below the head: the songs, and the button over them, which lies beside them so that it can float over the head as well.
  const head = (root, el) => { while (el && el.parentNode !== root) el = el.parentNode; return el }
  const [old, made] = [head(stage, box), head(fresh, next)]
  if (old && made) {
    while (old.nextSibling) old.nextSibling.remove()
    while (made.nextSibling) stage.appendChild(made.nextSibling)
  } else stage.lastElementChild.replaceWith(fresh.lastElementChild)
  stage.lastPage = body
  return true
}

/** Two clicks of the mouse start a song when the user wants that. A finger and the keyboard need one. */
let aimedAt = ''
function onlyAimed(event, id) {
  if (!snap.options.double_click || !event.detail || pressed.touch) return false
  // Two clicks on two songs beside each other are not a double click.
  const first = event.detail === 1 || aimedAt !== id
  aimedAt = id
  return first
}
// The first page has songs of its own, whatever list was opened last.
const onScreen = () => page === 'home' ? snap.home.tracks : snap.tracks
const listId = () => page === 'home' ? 'home:' : snap.active_playlist_id
const ownList = () => /^(native|doubles):/.test(listId())
/** Songs can be taken out of what is on screen: an own list, the one on the first page, the local songs, a list of a platform. */
const canRemove = () => pluginOn('library.native-sqlite') && (ownList() || listId() === 'local:all' || page === 'home' && !!snap.home.list_id) || platformList()
const platformList = () => snap.accounts.accounts.some(a => a.playlists.some(p => p.editable && listId() === `account:${a.id}:${p.id}`))
let picked = { list: '', ids: new Set(), anchor: '', on: false }
const picking = () => picked.on || picked.ids.size > 0
const unpick = () => { picked = { list: '', ids: new Set(), anchor: '', on: false }; render() }
/** A finger that stays on a song chooses it, and more with a tap each. Everything else is behind the 「⋯」 of the row. */
const fingerPress = e => e.pointerType === 'touch' || pressed.touch
let songHeld = 0
{
  let timer = 0, from = null
  const end = () => { clearTimeout(timer); from = null }
  document.addEventListener('touchstart', e => {
    const row = e.touches.length === 1 && !e.target.closest?.('button, .t-tools, .t-grips') && e.target.closest?.('.track-row[data-song]'), t = e.touches[0]
    end()
    if (!row) return
    from = [t.clientX, t.clientY]
    timer = setTimeout(() => {
      from = null; songHeld = Date.now(); navigator.vibrate?.(12); row.classList.add('on')
      pickSongs([...new Set([...picking() && picked.list === listId() ? chosen() : [], row.dataset.song])])
    }, 480)
  }, { passive: true })
  document.addEventListener('touchmove', e => { const t = e.touches[0]; if (from && Math.hypot(t.clientX - from[0], t.clientY - from[1]) > 9) end() }, { passive: true })
  for (const kind of ['touchend', 'touchcancel']) document.addEventListener(kind, () => { end(); if (songHeld) songHeld = Date.now() }, { passive: true })
}
function pickSongs(ids) { picked = { list: listId(), ids: new Set(ids), anchor: ids[0] || '', on: true }; render() }
function trackClick(event, id) {
  // The end of the press that chose it.
  if (songHeld) { const late = Date.now() - songHeld; songHeld = 0; if (late < 400) return }
  if (!picking() && !event.ctrlKey && !event.metaKey && !event.shiftKey) return onlyAimed(event, id) || playTrackWebAware(id)
  if (picked.list !== listId()) picked = { list: listId(), ids: new Set(), anchor: '', on: picked.on }
  const at = x => onScreen().findIndex(t => t.id === x)
  if (event.shiftKey && at(picked.anchor) >= 0) {
    const [a, b] = [at(picked.anchor), at(id)].sort((x, y) => x - y)
    onScreen().slice(a, b + 1).forEach(t => picked.ids.add(t.id))
  } else {
    picked.anchor = id
    if (!picked.ids.delete(id)) picked.ids.add(id)
  }
  getSelection()?.removeAllRanges()
  render()
}
const chosen = () => onScreen().filter(t => picked.ids.has(t.id)).map(t => t.id)
async function withPicked(run) { await run(chosen()); unpick() }
function pickBar() {
  if (picked.list !== listId() && picking()) picked = { list: '', ids: new Set(), anchor: '', on: false }
  if (!picking()) return ''
  const n = chosen().length
  const b = (name, act, cls = '') => `<button class="btn ${cls}" onclick="${act}">${name}</button>`
  return `<div class="pick-bar"><span>${n ? `已选 ${n} 首` : '点击歌曲来选择'}</span>${b(n && n === onScreen().length ? '取消全选' : '全选', 'pickSongs(chosen().length===onScreen().length?[]:onScreen().map(t=>t.id))', 'quiet')}` + (n
    ? b('下一首播放', "withPicked(ids=>sendCmd(listsCmd('queue',{track_ids:ids})))") + b('添加到…', 'menu(\'添加到歌单\',targets(chosen(),false))')
      + (canRemove() ? b('移除', 'removeTracks(chosen())') : '') + b('更多…', 'songMenu(chosen())') : '') + b('完成', 'unpick()', 'btn-accent') + '</div>'
}
function targets(ids, move, here = listId().replace('doubles:', 'native:')) {
  const add = args => sendCmd(listsCmd('add', { track_ids: ids, move, ...args })).then(unpick)
  return [['新建歌单…', async () => { const name = await ask('歌单名称'); if (name?.trim()) add({ new_list: name.trim() }) }], null,
    ...snap.playlists.filter(l => l.id.startsWith('native:') && !['native:history', 'native:queue', here].includes(l.id)).map(l => [l.name, () => add({ list_id: l.id }), undefined, SONGS_ICON])]
}
// A press can keep the old rows on screen while a newer snapshot is already here.
const removalList = () => page === 'home' ? snap.home.list_id : snap.active_playlist_id
function removalSource() {
  const rows = document.querySelector('#stage [data-song-list]')
  return rows ? { from: rows.dataset.listPage, list: rows.dataset.songList } : { from: page, list: removalList() }
}
async function removeTracks(ids, { from, list } = removalSource()) {
  const stillHere = () => page === from && removalList() === list
  const changed = () => toast('歌单已变化，未移除歌曲。请重新选择。')
  if (!ids.length || !list) return
  if (!stillHere()) return changed()
  const tracks = { track_ids: [...ids] }
  let text = ''
  // Platform actions use the currently open account list. All local lists have explicit IDs.
  if (platformList()) text = `从平台歌单移除 ${ids.length} 首歌曲？其他设备上也会一起移除。`
  else tracks.list_id = list.replace(/^doubles:/, 'native:')
  if (list === 'local:all') {
    const r = await sendCmd(listsCmd('ask-remove', tracks))
    if (r?.ok !== true) return
    if (!stillHere()) return changed()
    if (typeof r.message !== 'string' || !r.message.trim() || typeof r.confirmation !== 'string' || !r.confirmation.trim()) {
      return toast('没能查清哪些歌单会受影响，未移除歌曲。请稍后重试。')
    }
    // Only this reply describes what the user saw, even when there was nothing to ask.
    tracks.confirmation = r.confirmation
    if (r.message !== 'ok') text = `从本地音乐移除 ${tracks.track_ids.length} 首？${r.message}`
  }
  if (text && !await sure(text)) return
  if (!stillHere()) return changed()
  const result = await sendCmd(listsCmd('remove', tracks))
  if (result.ok && stillHere()) unpick()
}
/** The file of a song lies elsewhere now. */
async function relocate(id) {
  if (!await phoneMay('files')) return
  const old = id.replace(/^path:/, ''), folder = old.replace(/[\\/][^\\/]*$/, ''), name = old.slice(folder.length + 1)
  const paths = await choosePath(`找到「${name}」`, folder, 'song', '在这个文件夹里找')
  if (paths) sendCmd(listsCmd('relocate', { track_id: id, path: paths[0] }))
}
function songMenu(ids) {
  const songs = onScreen().filter(t => ids.includes(t.id)), t = songs[0]
  if (!t) return
  const one = songs.length === 1, local = songs.every(x => x.platform === 'local'), items = [], rest = []
  const many = (op, args = {}) => () => sendCmd(listsCmd(op, { track_ids: ids, ...args })).then(unpick), library = pluginOn('library.native-sqlite')
  // First what is wanted every day, in the same order everywhere. Everything else is one step further.
  if (one) items.push(['播放', () => playTrackWebAware(t.id)])
  if (library) items.push(['下一首播放', many('queue')])
  if (library && one) items.push([t.liked ? '取消喜欢' : '喜欢', () => sendCmd({ cmd: 'toggle-like', track_id: t.id })])
  if (library) items.push(['添加到歌单', targets(ids, false)])
  if (!local && pluginOn('integration.downloader')) items.push(['下载…', () => downloadTracks(ids)])
  if (one && t.missing) items.push(['重新定位…', () => relocate(t.id)])
  if (canRemove()) {
    const source = removalSource()
    items.push([source.list === 'local:all' ? '从本地音乐移除' : '从歌单移除', () => removeTracks(ids, source)])
  }
  if (one) items.push(['选择多首', () => pickSongs([t.id])])

  if (library && ownList()) rest.push(['移动到歌单', targets(ids, true)])
  const onPlatform = snap.accounts.accounts.filter(a => songs.every(x => x.platform === a.source)).flatMap(a => a.playlists.filter(p => p.editable)
    .map(p => [`${p.name} · ${a.nickname}`, () => sendCmd({ cmd: 'account', action: { op: 'add', id: a.id, playlist: p.id, tracks: ids } }).then(unpick), undefined, SONGS_ICON]))
  if (onPlatform.length) rest.push(['加入平台歌单', onPlatform])
  if (/^native:(?!history)/.test(listId())) rest.push(['调整位置…', async () => { const n = parseInt(await ask('移到第几位', onScreen().indexOf(t) + 1, 'type="number" min="1"')); if (n > 0) snap.playlist_filter ? sendSorted(ids, n - 1) : many('place', { position: n })() }])
  rest.push(null)
  if (one) rest.push(['搜索这首歌', () => triggerOnlineSearch(`${t.title} ${t.artist}`)], ['同歌手作品', () => related(t.id, true)], ...(hasAlbum(t) ? [['查看专辑', () => sendCmd({ cmd: 'load-album', track_id: t.id }).then(r => r.ok && setPage('library'))]] : []), ['相似歌曲', () => related(t.id, false)])
  rest.push(null)
  if (one && t.id === snap.playback.current_track?.id && snap.song_key.enabled) rest.push(['歌曲调性…', () => openKey()])
  if (local && one && pluginOn('dsp.wav-converter')) rest.push(['转换格式…', () => convertTrack(t.id)])
  if (one) rest.push(['复制歌名', () => copyText([t.title, t.artist].filter(Boolean).join(' - '), '已复制歌名')])
  if (one && t.page) rest.push(['在网页中打开', () => open(t.page, '_blank', 'noopener')])
  if (pluginOn('library.dislike-list')) rest.push(null, ['不喜欢，以后跳过', one ? () => sendCmd({ cmd: 'toggle-dislike', track_id: t.id }) : many('dislike')])
  if (rest.some(Boolean)) items.push(null, ['更多', rest])
  menu(`${songs.length} 首歌曲`, items, { kind: 'song', about: { tracks: ids }, ...(one ? { head: { cover: t.cover, i: onScreen().indexOf(t), title: t.title, note: t.artist } } : {}) })
}
/** These name no album, or it leads nowhere. */
const hasAlbum = t => !['bili', 'git'].includes(t.platform) && (!!t.album || !['', 'local', 'https'].includes(t.platform))
const related = (id, artist) => sendCmd({ cmd: 'load-related', track_id: id, artist_only: artist }).then(r => r.ok && setPage('library'))
const saveFile = query => { const a = document.createElement('a'); a.href = '/api/export-list?' + query; a.download = ''; a.click() }
const FILE_KINDS = [['洛雪歌单（.lxmc）', 'lxmc'], ['JSON（.json）', 'json'], ['文本（.txt）', 'txt'], ['表格（.csv）', 'csv']]
const saveList = id => menu('导出歌单', FILE_KINDS.map(([name, kind]) => [name, () => saveFile(`id=${encodeURIComponent(id)}&kind=${kind}`)]))
const saveAll = () => saveList('')
const MOVING = [['lists', '歌单'], ['settings', '设置'], ['hotkeys', '快捷键'], ['sources', '自定义音源'], ['dislikes', '不喜欢的歌曲'], ['effects', '音效预设'], ['lyrics', '改过的歌词']]
function moveIn() {
  const box = document.createElement('dialog')
  box.className = 'pick'
  box.innerHTML = `<form method="dialog"><strong>从原版 LX Music 导入</strong><p class="p-note">已有的歌单会保留，只补充新的歌曲。原版的数据不会改动。</p>
    ${snap.original_dir ? '' : '<div style="margin-bottom:10px">' + pathField('<input class="p-input" name="folder" placeholder="原版的数据文件夹">', '选择原版 LX Music 的数据文件夹') + '</div>'}
    ${MOVING.map(([id, name]) => `<label class="pick-row"><span>${name}</span><input type="checkbox" name="part" value="${id}" checked></label>`).join('')}
    <div class="pick-end"><button class="btn" value="">取消</button><button class="btn btn-accent" value="go">导入</button></div></form>`
  box.onclose = () => {
    const form = new FormData(box.querySelector('form')), parts = form.getAll('part')
    box.remove()
    if (box.returnValue === 'go' && parts.length) sendCmd({ cmd: 'moving', action: { op: 'original', folder: form.get('folder') || '', parts } }).then(r => r?.ok && toast(r.message))
  }
  document.body.append(box)
  box.showModal()
}
function loadList() {
  chooseFile('.lxmc,.json', async file => {
    const d = await (await fetch('/api/import-list?have=' + have(), { method: 'POST', body: file })).json()
    if (d.snapshot) { ++revision; take(d.snapshot); render() }
    toast(d.ok ? d.message : d.error)
  })
}
/** Whether what happens to a list happens on other devices too. */
const shares = l => !['native:history', 'native:queue'].includes(l.id) && (snap.sync.enabled && snap.sync.role !== 'off' && snap.sync.kinds.includes('list') || snap.cloud.enabled && snap.cloud.auto && !!snap.cloud.url)
const clearText = l => `清空「${l.name}」的 ${l.count} 首歌曲？音乐文件会保留。${shares(l) ? '其他设备上也会清空。' : ''}${l.follow ? '会停止和平台自动同步，平台上的歌单不受影响。' : ''}`
/** `least`: so many are known to be in it, should the state be a moment behind. */
async function clearList(id, least = 0) {
  const l = snap.playlists.find(p => p.id === id)
  if (l && await sure(clearText({ ...l, count: Math.max(l.count, least) }))) sendCmd(listsCmd('clear', { list_id: id })).then(unpick)
}
function listItems(l) {
  if (!l.id.startsWith('native:')) return []
  const raw = l.id.slice(7), items = [], act = (op, args = {}) => () => sendCmd(listsCmd(op, { list_id: l.id, ...args }))
  if (l.platform) {
    items.push([`从${PLATFORM_NAMES[l.platform] || '平台'}更新`, act('update')], ['和平台自动同步', act('follow', { on: !l.follow }), l.follow])
    if (l.page) items.push(['在网页中打开', () => open(l.page, '_blank', 'noopener')])
    items.push(null)
  }
  if (l.count) items.unshift(['播放全部', () => sendCmd({ cmd: 'open-playlist', playlist_id: l.id }).then(() => sendCmd({ cmd: 'play-all', shuffle: false }))], ['随机播放', () => sendCmd({ cmd: 'open-playlist', playlist_id: l.id }).then(() => sendCmd({ cmd: 'play-all', shuffle: true }))], null)
  if (raw !== 'history' && l.count > 1) {
    const by = [['name', '歌名 A 到 Z', '歌名 Z 到 A'], ['artist', '歌手 A 到 Z', '歌手 Z 到 A'], ['album', '专辑 A 到 Z', '专辑 Z 到 A'], ['duration', '时长从短到长', '时长从长到短'], ['platform', '按平台']]
    items.push(['排序', [...by.flatMap(([by, up, down]) => [[up, act('sort', { by, order: 'up' })], ...(down ? [[down, act('sort', { by, order: 'down' })]] : [])]), null, ['随机打乱', act('sort', { order: 'random' })]]],
      ['查找重复歌曲', () => sendCmd(listsCmd('doubles', { list_id: l.id })).then(() => setPage('library'))])
  }
  if (!['history', 'queue'].includes(raw) && pluginOn('library.local-folder')) items.push(['添加本地歌曲…', () => addLocal(l.id)])
  if (l.count) items.push(['导出歌单', () => saveList(l.id)])
  items.push(null)
  if (l.removable) {
    const own = snap.playlists.filter(p => p.removable), at = own.findIndex(p => p.id === l.id)
    items.push(['重命名…', async () => { const name = await ask('歌单名称', l.name); if (name?.trim()) sendCmd({ cmd: 'rename-playlist', playlist_id: l.id, new_name: name.trim() }) }])
    if (at > 0) items.push(['上移', act('arrange', { position: at })])
    if (at + 1 < own.length) items.push(['下移', act('arrange', { position: at + 2 })])
    items.push(['删除歌单', async () => { if (await sure(`删除歌单「${l.name}」？音乐文件会保留。`)) sendCmd({ cmd: 'delete-playlist', playlist_id: l.id }) }])
  }
  if (l.count) items.push(['清空歌单…', () => clearList(l.id)])
  return items
}
const listMenu = id => { const l = snap.playlists.find(p => p.id === id); if (!l) return; const items = listItems(l); menu(l.name, items.some(Boolean) ? items : [['还没有歌曲']], { kind: 'list', about: { list: l.id } }) }
const NOW_ICON = line('<circle cx="12" cy="12" r="6.500"/><circle cx="12" cy="12" r="1.500" fill="currentColor"/><path d="M12 2.500v3M12 18.500v3M2.500 12h3M18.500 12h3"/>')
/** Whether the song that plays is one of the list on screen, even if a filter hides it. */
const playsHere = () => {
  const t = snap.playback.current_track
  return !!t && (!!snap.playlist_filter && snap.playback.list.id === snap.active_playlist_id || snap.tracks.some(x => x.id === t.id))
}
/** Opens the list that plays, unless the song is in the one on screen, and brings the song into view. */
async function locate() {
  const t = snap.playback.current_track, from = snap.playback.list.id
  if (!t) return
  if (page !== 'library' || !playsHere()) { if (from !== snap.active_playlist_id) await openPlaylist(from); else setPage('library') }
  if (snap.playlist_filter && !snap.tracks.some(x => x.id === t.id)) await sendCmd({ cmd: 'filter-current-playlist', keyword: '' })
  const at = snap.tracks.findIndex(x => x.id === t.id)
  if (page !== 'library' || at < 0) return
  render()
  const stage = document.getElementById('stage'), long = stage.querySelector('.rows-long'), rows = long ? long.children : stage.querySelectorAll('.track-row')
  const one = rows[long ? 0 : at]
  if (!one) return
  const high = one.getBoundingClientRect().height, top = long ? long.getBoundingClientRect().top + at * (rows[rows.length - 1].getBoundingClientRect().bottom - one.getBoundingClientRect().top) / rows.length : one.getBoundingClientRect().top
  stage.scrollTop += top - stage.getBoundingClientRect().top - (stage.clientHeight - high) / 2
  fillRows()
  const row = long ? long.children[at - long.from] : one
  if (row) { row.classList.add('found'); setTimeout(() => row.classList.remove('found'), 1600) }
}
function libraryMenu() {
  const items = [], l = snap.playlists.find(p => p.id === snap.active_playlist_id)
  if (snap.tracks.length) {
    items.push(['选择歌曲', () => pickSongs([])])
    if (pluginOn('integration.downloader')) items.push(['下载全部…', () => downloadTrack('')])
    if (!snap.active_playlist_id.startsWith('native:')) items.push(['收藏为歌单', () => sendCmd(listsCmd('keep'))])
    items.push(null)
  }
  if (l) items.push(...listItems(l), null)
  items.push(['导入歌单文件…', loadList])
  if (snap.playlists.some(p => p.platform)) items.push(['更新全部平台歌单', () => sendCmd(listsCmd('update'))])
  if (snap.playback.current_track && snap.playback.list.id && !snap.playback.list.id.startsWith('downloads:')) items.push(['定位到正在播放的歌曲', locate])
  if (snap.playback.current_track) items.push(['与正在播放的相似', () => related(snap.playback.current_track.id, false)])
  menu(snap.active_playlist_title || '歌单', items, { kind: 'list', about: { list: snap.active_playlist_id } })
}
const since = at => { const s = Date.now() / 1000 - at; return s < 120 ? '刚刚更新' : s < 3600 ? `${s / 60 | 0} 分钟前更新` : s < 86400 ? `${s / 3600 | 0} 小时前更新` : `${s / 86400 | 0} 天前更新` }
/** The picture of the list on screen: its own, or that of its first song that has one. */
const listCover = () => snap.playlists.find(p => p.id === snap.active_playlist_id)?.cover || snap.tracks.find(t => t.cover)?.cover || ''
const listArt = () => {
  const cover = listCover(), l = { id: snap.active_playlist_id, cover }
  return cover ? `<div class="art list-art" style="${coverStyle(cover, 1)}"></div>` : listFace(l, 1, 'art list-art', 64)
}
const listTime = () => {
  const m = Math.round(snap.tracks.reduce((all, t) => all + (t.duration_sec || 0), 0) / 60)
  return !m ? '' : m < 60 ? `${m} 分钟` : `${m / 60 | 0} 小时 ${m % 60} 分钟`
}
// The colour behind the top of the first page and of lists comes from a cover. The player reads it, as a page may
// not look into pictures of other servers. What is known stays until the next one is.
const tones = new Map()
function drawTone() {
  const l = snap.layout, home = page === 'home', on = l.cover_tint && !carView() && (home || page === 'library')
  const now = snap.playback.current_track, cover = !on ? '' : home ? (now ? now.cover : snap.recent[0]?.cover) || '' : listCover()
  const file = /^file:/.test(cover), key = !on ? '' : home && now && !/^(https?|find):/.test(cover) ? 'song=' + encodeURIComponent(now.id) : file || /^(https?|find):/.test(cover) ? 'cover=' + encodeURIComponent(cover) : ''
  const known = tones.get(key), style = document.documentElement.style
  if (key && known === undefined) {
    if (tones.size > 200) tones.clear()
    tones.set(key, 0)
    let failed = false
    fetch('/api/tone?' + key + whose()).then(r => r.json()).catch(() => { failed = true; return null }).then(pair => {
      tones.set(key, pair)
      // A file without a picture will not get one while we wait.
      if (!pair && !failed && file && key.startsWith('cover=')) return drawTone()
      if (!pair) setTimeout(() => { tones.delete(key); if (!drawTone.again) { drawTone.again = true; drawTone() } }, drawTone.again ? 15000 : 3000)
      else drawTone.again = false
      drawTone()
    })
  }
  if (known === 0) return
  const c = known ? known[snap.theme.dark ? 0 : 1] : '', tone = c ? `rgba(${[1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16)).join()},${l.cover_tint / 100})` : 'transparent'
  if (drawTone.now !== tone) style.setProperty('--tone', drawTone.now = tone)
}
const listNote = long => { const l = snap.playlists.find(p => p.id === snap.active_playlist_id); return [`${snap.tracks.length} 首`, long && listTime(), ...(l?.platform ? [PLATFORM_NAMES[l.platform], l.updating ? '正在更新…' : l.updated ? since(l.updated) : ''] : [])].filter(Boolean).join(' · ') }

const listTrouble = () => { const l = snap.playlists.find(p => p.id === snap.active_playlist_id); return l?.failed && !l.updating ? `<small style="font-size:calc(12.5px * var(--fs, 1));font-weight:400;color:var(--text-muted)">${html(`上次同步失败：${l.failed}`)}</small>` : '' }

const LEVELS = [['128k', '128K 标准'], ['320k', '320K 高品'], ['flac', 'FLAC 无损'], ['hires', 'Hi-Res 24bit'], ['atmos', '臻品音质'], ['atmos_plus', '臻品音质 2.0'], ['master', '臻品母带']]
const transfer = (op, args = {}) => ({ cmd: 'download', action: { op, ...args } })
const levelItems = () => LEVELS.map(([id, name]) => [name, () => sendCmd({ cmd: 'set-preferred-quality', quality: id }), id === (snap.playback.preferred_quality || '320k')])
// A small list over the page: which quality, which format.
function pick(title, items, then) {
  const box = document.createElement('dialog')
  box.className = 'pick'
  box.innerHTML = `<strong>${html(title)}</strong>${items.map(([id, name]) => `<button class="btn" value="${html(id)}">${html(name)}</button>`).join('')}`
  box.addEventListener('click', e => {
    const choice = e.target.closest('button')
    if (choice || e.target === box) box.close()
    if (choice) then(choice.value)
  })
  box.addEventListener('close', () => box.remove())
  document.body.append(box)
  box.showModal()
}
const downloadTracks = ids => pick('下载音质', LEVELS, quality => sendCmd(transfer('add', { track_ids: ids, quality })).then(unpick))
const downloadTrack = id => pick(id ? '下载音质' : '下载全部歌曲', LEVELS, quality => sendCmd(transfer('add', { track_ids: id ? [id] : [], quality })))
const convertTrack = id => pick('转换为', snap.transfers.formats.filter(f => f.usable).map(f => [f.id, f.name]), format => sendCmd(transfer('convert', { track_ids: [id], format })))
let settingsTab = 'play', downloadTab = 'all'
const seg = (items, now, name, label) => `<div class="seg" aria-label="${label}">${items.map(([id, label]) => `<button class="${id === now ? 'on' : ''}" onclick="${name}='${id}';render()">${html(label)}</button>`).join('')}</div>`

/** Bytes the way people read them, like `amount` of the contract. */
const amount = n => n >= 1e9 ? `${(n / 1e9).toFixed(2)} GB` : n >= 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.round(n / 1e3)} KB`
const options = settings => ({ cmd: 'options', action: { op: 'set', settings: settings || {} } })
const appearance = (op, args = {}) => ({ cmd: 'appearance', action: { op, ...args } })
function themeTile(t, a) {
  const on = a.follow ? t.id === a.light || t.id === a.dark : t.id === a.active, ink = t.dark ? '#fff' : '#000'
  const bar = (x, y, w, color, o = 1) => `<rect x="${x}" y="${y}" width="${w}" height="4" rx="2" fill="${color}" opacity="${o}"/>`
  const half = !a.follow ? '' : t.id === a.light ? '浅 · ' : t.id === a.dark ? '深 · ' : ''
  return `<button class="theme ${on ? 'on' : ''}" ${on ? 'aria-pressed="true"' : ''} data-cmd="${html(JSON.stringify(appearance('use', { id: t.id })))}" title="${html(t.name)}"><i style="display:block;background:${t.canvas}"><svg viewBox="0 0 112 66" preserveAspectRatio="none">
    <rect width="32" height="66" fill="${t.sidebar}"/>${bar(8, 12, 17, t.accent)}${bar(8, 24, 13, ink, .2)}${bar(8, 36, 15, ink, .2)}${bar(42, 12, 44, ink, .45)}${bar(42, 24, 58, ink, .18)}${bar(42, 36, 50, ink, .18)}
    <rect x="42" y="47" width="24" height="9" rx="4.5" fill="${t.accent}"/></svg></i><span>${half}${html(t.name)}</span></button>`
}
/** What the layout says about covers and colours, and which one is in use. */
function lookSettings(s) {
  const l = s.layout, set = key => [arrangeCmd('set', { layout: {} }), 'action.layout.' + key], ready = ['', 'quiet'].includes(l.icons)
  const parts = [['album', '专辑'], ['like', '喜欢标记'], ['quality', '音质'], ['time', '时长']]
  const flip = id => arrangeCmd('set', { layout: { row_parts: l.row_parts.includes(id) ? l.row_parts.filter(p => p !== id) : [...l.row_parts, id] } })
  return group('界面样式', [
    row('布局', `<select class="tb-select" onchange="usePlugin(this.value)">${s.plugins.filter(p => p.manifest.group === 'layout').map(p => `<option value="${html(p.manifest.id)}" ${p.active ? 'selected' : ''}>${html(p.manifest.name)}</option>`).join('')}</select>`, '每套布局都记得自己的设置，随时可以换回来'),
    !onPhone() && row('调整布局', '<button class="btn" onclick="toggleArrange()">开始</button>', '拖动界面上的部件，松开就保存。可以存成多套预设'),
    row('封面颜色', choose(l.cover_tint, [[0, '关'], [30, '淡'], [60, '标准'], [90, '浓'], ...([0, 30, 60, 90].includes(l.cover_tint) ? [] : [[l.cover_tint, l.cover_tint + '%']])], ...set('cover_tint')).replace('data-send', 'data-number data-send'), '主页和歌单的顶部带上封面的颜色。车机上不显示，避免滑动变慢'),
    row('歌单顶部', choose(l.list_header, [['cover', '大封面'], ['plain', '一行标题']], ...set('list_header'))),
    row('图标颜色', choose(ready ? l.icons : 'own', [['', '跟随主题'], ['quiet', '灰色'], [ready ? s.theme.accent : 'own', '自定义']], ...set('icons')) + (ready ? '' : `<input type="color" value="${html(l.icons)}" ${send(...set('icons'))}>`)),
    !compact() && row('收起侧边栏', toggle(l.sidebar_hidden, ...set('sidebar_hidden')), '点页面边上的小箭头也可以收起和展开'),
    row('侧边栏显示歌单封面', toggle(l.list_covers, ...set('list_covers'))),
    row('歌曲行显示', parts.map(([id, name]) => button(name, flip(id), { cls: l.row_parts.includes(id) ? 'btn-accent' : '' })).join('')),
    optionFlag(s)('显示歌曲的平台', 'show_platform', '在歌曲列表里标出来自哪个平台'),
    optionFlag(s)('动画', 'animations', '关闭后页面直接到位，也更省电'),
  ])
}
function themeSettings(s) {
  const a = s.appearance, now = a.themes.find(t => t.id === a.active && t.own), e = a.edited || {}
  const set = key => [appearance('edit'), 'action.theme.' + key]
  let out = group('主题', [
    row('跟随系统深浅色', toggle(a.follow, appearance('follow'), 'action.on'), a.follow ? '分别选择一个浅色主题和一个深色主题' : '系统切换深浅色时，自动更换主题'),
    `<div class="themes">${a.themes.map(t => themeTile(t, a)).join('')}</div>`,
    row('新建主题', button('新建', appearance('new')), '以正在使用的主题为起点，改动立即可见'),
  ])
  if (!now) return out
  const th = s.theme
  const color = (name, key, value, auto = true) => row(name, `<input class="p-input tone-code" value="${html(value.toUpperCase())}" placeholder="#353535" aria-label="${name} · 颜色代码" spellcheck="false" autocapitalize="characters" data-theme-code="${key}"><input type="color" aria-label="${name}" value="${value}" ${send(...set(key))}>` + (auto && e[key] ? button('自动', appearance('edit', { theme: { [key]: null } })) : ''))
  return out + group('编辑主题', [
    row('名称', entry(now.name, '主题名称', appearance('rename'), 'action.name')),
    row('深色', toggle(now.dark, ...set('dark'))),
    color('主题色', 'accent', e.accent || th.accent, false),
    row('界面染色', range(e.tint ?? 0, 0, 100, '%', ...set('tint')), '背景带多少主题色'),
    color('背景颜色', 'bg_canvas', th.bg_canvas), color('侧栏颜色', 'bg_sidebar', th.bg_sidebar), color('文字颜色', 'text_primary', th.text_primary),
    row('自带歌词页颜色', toggle(!!e.lyric, ...set('lyric')), '打开后，「设置 › 歌词」里的背景、文字颜色、透明度和模糊存进这个主题，换主题时一起换'),
    row('背景', pathField(entry('', '输入图片或视频的路径，回车使用', appearance('picture'), 'action.path'), '选择背景', 'picture') + (now.picture ? button('移除', appearance('picture', { path: '' })) : ''), '可以用图片、GIF 动图和视频。视频没有声音，看不见时自动暂停；关闭「动画」后停住不动'),
    row('　从相册或本机选择', `<button class="btn" onclick="sendPicture()">选择…</button>`),
    now.picture && row('背景遮盖', range(th.dim, 0, 100, '%', ...set('dim')), '越高文字越清楚'),
    row('删除这个主题', button('删除', appearance('remove', { id: now.id }), { ask: `删除「${now.name}」？文件会保留在插件目录的 .removed 文件夹。` })),
  ])
}
// Shows what the link brings, as `link_page` does for the window.
async function openLink(input) {
  const link = input.value.trim()
  if (!link) return
  const goes = /^lxmusic:\/\/music\/search[/?]/.test(link) ? 'search' : /^lxmusic:\/\/songlist\//.test(link) ? 'library' : link.startsWith(JOIN) ? 'sync' : ''
  if ((await sendCmd({ cmd: 'open-link', link })).ok && goes) setPage(goes)
}
const optionFlag = s => (name, key, note) => row(name, toggle(s.options[key], options(), 'action.settings.' + key), note)
/** MB for songs that were played, as in the contract. */
const SONG_ROOM = [[0, '不保存'], [500, '500 MB'], [2000, '2 GB'], [5000, '5 GB'], [20000, '20 GB']]
const STEPS = [['script', '换音源'], ['quality', '降低音质'], ['platform', '换平台']]
function setStep(place, id) {
  const all = [...snap.options.steps], old = all.indexOf(id)
  if (!id) all.splice(place, 1)
  else if (old < 0) all[Math.min(place, all.length)] = id
  else if (place < all.length) [all[old], all[place]] = [all[place], all[old]]
  sendCmd(options({ steps: all }))
}

/** Whether the computer that runs LX Music has the window and the tray. */
const hasWindow = () => snap.system === 'windows'
/** Lyrics above the desktop and the island: on Windows, and on a Mac when the app runs there and not only the server. */
const hasDesk = () => hasWindow() || snap.platform.startsWith('macOS App')
/** The same, or an app on Android that draws them above the other apps. */
const hasOverlay = () => hasDesk() || snap.platform.startsWith('Android App')
/** This page is shown in the window of the app, or in a browser. Each offers the other one. */
const inApp = navigator.userAgent.includes('LXMusicApp')
/** The window of a Mac without a title bar: an empty place at the top of the page is what it is taken by. */
const macWindow = inApp && window.webkit?.messageHandlers?.lxWindow
if (macWindow) {
  document.documentElement.classList.add('framed')
  let from = null
  addEventListener('mousedown', e => {
    from = null
    if (e.button || e.clientY > 56 || desk.on || document.fullscreenElement || !e.target.closest?.('.shell') || e.target.closest('input, select, textarea, dialog, [draggable=true], [contenteditable]')) return
    // Pressed and pulled, a button takes the window along; only pressed, it does what it does.
    if (e.target.closest('button, a, label, [onclick], [role]') || getComputedStyle(e.target).cursor === 'pointer') from = [e.clientX, e.clientY]
    else { e.preventDefault(); macWindow.postMessage('take') }
  })
  addEventListener('mousemove', e => {
    if (!from || !(e.buttons & 1)) return void (from = null)
    if (Math.max(Math.abs(e.clientX - from[0]), Math.abs(e.clientY - from[1])) < 6) return
    from = null; macWindow.postMessage('take')
  })
}
let windowThere = false
const switchIcon = d => `<svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`
const showSwitch = () => {
  const at = document.getElementById('sideSwitch')
  at.hidden = onPhone() || !inApp && !windowThere
  at.innerHTML = `<span class="nav-left">${inApp ? switchIcon('<circle cx="12" cy="12" r="8.5"/><path d="M3.500 12h17M12 3.500c5 5 5 12 0 17M12 3.500c-5 5-5 12 0 17"/>') + '<span>打开网页</span>' : switchIcon('<rect x="3.500" y="5" width="17" height="14" rx="2.500"/><path d="M3.500 9.500h17"/>') + '<span>打开应用</span>'}</span>`
}
const switchSide = async () => {
  if (inApp) return void open(location.origin, '_blank')
  const done = await fetch('/api/window', { method: 'POST' }).then(r => r.json()).catch(() => ({}))
  toast(done.ok ? '已打开应用窗口' : '没有打开应用窗口')
}
fetch('/api/window').then(r => r.json()).then(r => { windowThere = r.ok; showSwitch() }).catch(showSwitch)
// Windows lets only the user choose the usual program, so it gets a way to that page.
const nearby = () => ['127.0.0.1', 'localhost'].includes(location.hostname)
/** macOS refused. How to do it by hand stays on screen, as it takes a while to read. */
let notDefault = false
const songFiles = s => !hasDesk() || !pluginOn('integration.links') ? [] : hasWindow() ? [
  optionFlag(s)('用 LX Music 打开歌曲文件', 'files', '在资源管理器里双击歌曲就能播放，右键的「打开方式」里也有'),
  s.options.files && nearby() && row('默认播放器', '<a class="btn" href="ms-settings:defaultapps?registeredAppUser=LXMusicNative">打开系统设置</a>', 'Windows 规定默认程序只能由你自己选：在打开的页面里把歌曲选成 LX Music'),
] : [nearby() && row('默认播放器', '<button class="btn" onclick="beDefault()">设为默认…</button>', notDefault ? 'macOS 没有更改默认播放器。可以在访达里选中一首歌，按 ⌘I，在「打开方式」里选 LX Music，再点「全部更改…」' : '在访达里双击歌曲就能播放。macOS 会每种格式问一次。右键的「打开方式」里一直都有')]
const beDefault = async () => {
  const r = await (await phoneDoes('default-player')).json()
  notDefault = !!r.failed
  render()
  if (!notDefault) toast(r.ok ? '请在系统弹出的窗口里选择 LX Music' : '已经是默认播放器')
}
const startIn = s => row('启动方式', choose(s.options.start_in, [['', '每次询问'], ['window', '应用窗口'], ['browser', '网页']], options(), 'action.settings.start_in'), s.system === 'macos' ? '打开 LX Music 应用时' : '网页在浏览器里打开，程序留在托盘')
const findMpv = async () => { const p = await choosePath('选择 mpv 程序', snap.options.mpv_path || (snap.system === 'macos' ? '/Applications' : ''), 'mpv', '使用这个程序'); if (p) sendCmd(options({ mpv_path: p[0] })) }
// How downloaded files are called. The words stand for what they say.
const NAME_WORDS = [['歌名', '晴天'], ['歌手', '周杰伦'], ['专辑', '叶惠美'], ['平台', 'QQ音乐'], ['音质', '无损']]
const NAMINGS = ['歌名 - 歌手', '歌手 - 歌名', '歌名', '歌手 - 专辑 - 歌名']
let nameOwn = false
const nameExample = pattern => !pattern.includes('歌名') ? '必须有「歌名」' : '例如：' + pattern.trim().replace('專輯', '专辑').replace('音質', '音质').replace(new RegExp(NAME_WORDS.map(w => w[0]).join('|'), 'g'), w => NAME_WORDS.find(x => x[0] === w)[1]).replace(/[\\/:*?#"<>|]/g, '') + '.flac'
const naming = (now, [cmd, path]) => {
  const own = nameOwn || !NAMINGS.includes(now)
  return [row('文件命名', `<select class="tb-select" onchange="pickNaming(this.value)">${[...NAMINGS.map(n => [n, n]), ['', '自定义…']].map(([v, name]) => `<option value="${v}" ${(own ? '' : now) === v ? 'selected' : ''}>${name}</option>`).join('')}</select>`, own ? '' : nameExample(now)),
    own && `<div class="s-row name-own"><input class="p-input" id="nameOwn" aria-label="文件命名" autocomplete="off" spellcheck="false" maxlength="80" value="${html(now)}" oninput="document.getElementById('nameSays').textContent=nameExample(this.value)" onchange="saveNaming()">
      <div class="p-actions"><span class="p-note">插入</span>${NAME_WORDS.map(([w]) => `<button class="btn" onmousedown="event.preventDefault()" onclick="addNaming('${w}')">${w}</button>`).join('')}</div>
      <small id="nameSays">${html(nameExample(now))}</small><small>这五个词会换成每首歌自己的内容，其他文字和符号照样保留。没有专辑等信息时自动省略</small></div>`]
}
const pickNaming = name => {
  nameOwn = !name
  if (name) return sendCmd(transfer('set', { settings: { name } }))
  document.activeElement?.blur(); render(); document.getElementById('nameOwn').focus()
}
const saveNaming = () => {
  const name = document.getElementById('nameOwn').value.trim()
  if (name.includes('歌名') && name !== snap.transfers.settings.name) sendCmd(transfer('set', { settings: { name } }))
}
const addNaming = word => {
  const box = document.getElementById('nameOwn')
  if (document.activeElement !== box) { box.focus(); box.setSelectionRange(box.value.length, box.value.length) }
  box.setRangeText(word, box.selectionStart, box.selectionEnd, 'end')
  box.dispatchEvent(new Event('input')); saveNaming()
}
// The fonts of the computer the player runs on and those that came as files, each shown in itself.
let fontNames = null
const allFonts = async () => { const all = await (await fetch('/api/fonts')).json(); fontNames = Object.fromEntries(all.map(f => [f.family, f.name])); return all }
const fontName = family => {
  if (family && !fontNames) { fontNames = {}; allFonts().then(() => render()) }
  return snap.appearance.fonts.find(f => f.family === family)?.name || fontNames?.[family] || family || '跟随主题'
}
const fontButton = (now, lyric = false) => `<button class="btn font-now" title="选择字体" onclick="pickFont(${lyric})"><span ${now ? 'data-raw' : ''} style="font-family:${html(now ? JSON.stringify(now) + ',' : '')}var(--font)">${html(fontName(now))}</span></button>`
/** The picture behind the window from the device that shows this page: the chooser of the system, with small pictures. */
const sendPicture = () => chooseFile('image/*', async file => {
  if (file.size > 40 << 20) return toast('图片不能超过 40 MB')
  toast('正在使用这张图片…')
  // Read first: what the chooser of a phone hands over may still be on its way, and a connection may have died meanwhile.
  const body = await file.arrayBuffer().catch(() => null)
  if (!body) return toast('无法读取这张图片，请重新选择')
  const send = () => fetch(`/api/upload-picture?have=${have()}${whose()}`, { method: 'POST', body }).then(r => r.json())
  const r = await send().catch(() => new Promise(r => setTimeout(r, 400)).then(send)).catch(() => ({ error: '无法连接播放器' }))
  if (r.snapshot) { ++revision; take(r.snapshot); applyTheme(); render() }
  toast(r.ok ? '已更换背景' : r.error)
})
async function sendFont(file, lyric) {
  const have0 = snap.appearance.fonts.map(f => f.family)
  toast('正在导入字体…')
  const r = await (await fetch(`/api/upload-font?name=${encodeURIComponent(file.name)}&apply=${lyric ? 0 : 1}&have=${have()}`, { method: 'POST', body: file })).json()
  if (r.snapshot) { ++revision; take(r.snapshot); applyTheme(); render() }
  toast(r.ok ? r.message : r.error)
  const fresh = r.ok && snap.appearance.fonts.find(f => !have0.includes(f.family))
  if (lyric && fresh) lyricFont(fresh.family)
}
const lyricFont = font => sendCmd({ cmd: 'desktop-lyric', action: { op: 'set', settings: { font } } })
async function pickFont(lyric) {
  const now = lyric ? snap.desktop_lyric.font : snap.theme.font, use = family => lyric ? lyricFont(family) : sendCmd({ cmd: 'font', action: { op: 'use', family } })
  const box = document.createElement('dialog')
  box.className = 'pick fonts'
  box.innerHTML = `<strong>${lyric ? '桌面歌词的字体' : '界面字体'}</strong><input class="p-input" type="search" placeholder="查找字体" aria-label="查找字体" autocomplete="off" spellcheck="false">
    <div class="font-list" role="listbox"><p class="p-note">正在读取字体…</p></div><p class="p-note">系统字体要在显示界面的这台设备上也装有才看得到，导入的字体在哪里都能用</p>
    <div class="pick-end"><button class="btn" data-file>导入字体文件…</button><span></span><button class="btn" data-end>完成</button></div>`
  const list = box.querySelector('.font-list'), find = box.querySelector('input')
  let all = [], chosen = now
  const show = () => {
    const words = find.value.trim().toLowerCase(), fits = f => !words || (f.name + ' ' + f.family).toLowerCase().includes(words)
    const row = f => `<button role="option" aria-selected="${f.family === chosen}" class="${f.family === chosen ? 'on' : ''}" data-font="${html(f.family)}"><span ${f.family ? 'data-raw' : ''} style="font-family:${html(f.family ? JSON.stringify(f.family) + ',' : '')}var(--font)">${html(f.name)}</span>${f.family && f.chinese ? '<small style="font-family:' + html(JSON.stringify(f.family)) + '" data-raw>永和九年</small>' : ''}</button>`
    const part = (title, fonts) => { const some = fonts.filter(fits); return some.length ? `<h4>${title}</h4>${some.map(row).join('')}` : '' }
    list.innerHTML = (words ? '' : row({ family: '', name: '跟随主题' })) + part('导入的字体', all.filter(f => f.plugin)) + part('中文字体', all.filter(f => !f.plugin && f.chinese)) + part('西文和其他字体', all.filter(f => !f.plugin && !f.chinese)) || '<p class="p-note">没有找到这个字体</p>'
  }
  find.oninput = show
  list.onclick = e => { const b = e.target.closest('[data-font]'); if (!b) return; chosen = b.dataset.font; list.querySelectorAll('[data-font]').forEach(x => { x.classList.toggle('on', x === b); x.setAttribute('aria-selected', x === b) }); use(chosen) }
  box.querySelector('[data-end]').onclick = () => box.close()
  box.querySelector('[data-file]').onclick = () => chooseFile('.ttf,.otf,.ttc', file => { box.close(); sendFont(file, lyric) })
  box.onclick = e => { if (e.target === box) box.close() }
  box.onclose = () => box.remove()
  document.body.append(box); box.showModal()
  all = await allFonts(); show()
  list.querySelector('.on')?.scrollIntoView({ block: 'center' })
}
const BACKDROPS = [['', '透明'], ['#00FF00', '绿幕'], ['#0000FF', '蓝幕'], ['#000000', '黑色']]
function copyLive() {
  const url = location.origin + '/live'
  navigator.clipboard?.writeText(url).then(() => toast(`已复制「${url}」`), () => showText('OBS 浏览器源', url)) ?? showText('OBS 浏览器源', url)
}
const SETTINGS = {
  play(s) {
    const p = s.playback, scripts = s.sources.scripts, o = s.options, flag = optionFlag(s)
    const number = (key, items) => choose(o[key], items, options(), 'action.settings.' + key).replace('data-send', 'data-number data-send')
    const of = group => s.plugins.filter(x => x.manifest.group === group && (!x.manifest.platforms?.length || x.manifest.platforms.includes(s.system)))
    const engines = of('audio-engine'), videos = of('video-engine'), players = of('video-player')
    const pick = (all, use) => `<select class="tb-select" onchange="${use}(this.value,this)">${all.map(x => `<option value="${html(x.manifest.id)}" ${x.active ? 'selected' : ''}>${html(x.manifest.name)}</option>`).join('')}</select>`
    return group('声音', [
      row('播放引擎', `<select class="tb-select" onchange="useEngine(this.value,this)">${engines.map(x => `<option value="${html(x.manifest.id)}" ${x.active ? 'selected' : ''}>${html(x.manifest.name)}</option>`).join('')}</select>`),
      !onPhone() && mpvRow(s.mpv),
      engines.find(x => x.active)?.manifest.id !== 'audio.web-stream' && row('输出设备', choose(p.active_device, (s.audio_devices.length ? s.audio_devices : ['默认输出设备']).map(d => [d, d]), { cmd: 'set-audio-device' }, 'device'), !inApp && !onPhone() && s.audio_devices.length > 1 ? '这是播放器那台电脑的设备。网页里的视频从这个浏览器自己的设备出声' : ''),
      row('优先音质', choose(p.preferred_quality || '320k', LEVELS, { cmd: 'set-preferred-quality' }, 'quality'), '歌曲没有这个音质时，按下面「无法播放时」的顺序处理'),
      row('音效', '<button class="btn" onclick="setPage(\'effects\')">打开</button>'),
    ]) + (engines.find(x => x.active)?.manifest.id === 'audio.mpv-adapter' ? group('MPV', [
      flag('原样输出', 'mpv_pure', '不使用音效和音量均衡'), flag('独占输出设备', 'mpv_exclusive', '播放时其他程序没有声音'),
      row('采样率', number('mpv_rate', [[0, '跟随歌曲'], [44100, '44.1 kHz'], [48000, '48 kHz'], [88200, '88.2 kHz'], [96000, '96 kHz'], [176400, '176.4 kHz'], [192000, '192 kHz']])),
      row('启动参数', entry(o.mpv_args.join(' '), '--audio-buffer=0.5', options(), 'action.settings.mpv_args').replace('data-send', 'data-words data-send'), '用空格分开，只接受声音输出和缓冲相关的参数'),
      inApp ? row('程序位置', (o.mpv_path ? button('自动查找', options({ mpv_path: '' })) : '') + '<button class="btn" onclick="findMpv()">选择…</button>', o.mpv_path || p.engine_note || '自动找到的 MPV')
        : row('程序位置', `<span class="p-note">${html(o.mpv_path || '自动查找')}</span>`, '为了安全，只能在运行 LX Music 的电脑的应用窗口里选择'),
    ]) : '') + group('音源', [
      row('音源', choose(p.active_lx_source || 'auto', [['auto', `按顺序使用全部音源（${scripts.filter(x => x.enabled).length} 个）`], ...scripts.map(x => [x.id, `优先「${x.name}」`]), ['public', '只用公开的免费歌曲']], { cmd: 'set-active-lx-source' }, 'source_id')
        + '<button class="btn" onclick="setPage(\'sources\')">管理</button>', '音源负责提供歌曲的播放地址'),
      pluginOn('source.song-index') && row('歌曲索引', entry(s.options.song_index, 'https://…/audio_database.json', { cmd: 'options', action: { op: 'index' } }, 'action.url'), '搜索和播放自己服务器或代码仓库里的歌曲。JSON 列表，格式与原版的 GitCode 音乐索引相同'),
      pluginOn('source.song-index') && s.options.song_index && row('索引的访问令牌', entry('', s.options.song_index_token ? '已保存' : '公开的地址不用填', { cmd: 'options', action: { op: 'index', url: s.options.song_index } }, 'action.token').replace('<input', '<input type="password" autocomplete="new-password"')),
    ]) + (videos.length + players.length > 2 ? group('视频', [
      videos.length > 1 && row('视频引擎', pick(videos, 'useVideo'), '由谁解码插件里的视频。画面都在播放器的窗口里'),
      players.length > 1 && row('视频播放器', pick(players, 'usePlugin'), '视频下方的控制条'),
    ]) : '') + group('播放', [
      row('播放模式', choose(p.active_mode_idx, s.playback_modes.map((m, i) => [i, m]), { cmd: 'set-playback-mode' }, 'index').replace('data-send', 'data-number data-send')),
      row('播放速度', `<select class="tb-select" onchange="setSpeedWebAware(+this.value)">${[...new Set([50, 75, 100, 110, 125, 150, 175, 200, p.speed_percent])].sort((a, b) => a - b).map(v => `<option value="${v}" ${v === p.speed_percent ? 'selected' : ''}>${(v / 100).toFixed(2)}x</option>`).join('')}</select>`),
      row('启动后自动播放', toggle(p.startup_auto_play, { cmd: 'set-startup-auto-play' }, 'enabled')),
      flag('记住播放进度', 'keep_position', '下次启动时从上次的位置继续'), flag('提前加载下一首', 'prepare_next', '切到下一首时不用等待'),
      !onPhone() && flag('双击歌曲才播放', 'double_click', '避免误点。只影响鼠标，手指点按仍是一下就播放'),
      flag('手动选歌后重新随机', 'fresh_shuffle', '随机播放会放完整个歌单再重复，开启后每次选歌都重新开始'), flag('定时停止前播完当前歌曲', 'finish_song', '时间到了也先把这首歌放完'),
      flag('输出设备断开时暂停', 'stop_on_unplug', '关闭时改用系统默认设备继续播放'), !['linux', 'android', 'ios'].includes(s.system) && flag('播放时阻止电脑睡眠', 'keep_awake', '屏幕仍然可以关闭'),
      pluginOn('library.song-cache') && row('歌曲缓存', number('song_cache', SONG_ROOM.some(r => r[0] === o.song_cache) ? SONG_ROOM : [...SONG_ROOM, [o.song_cache, o.song_cache + ' MB']].sort((a, b) => a[0] - b[0])), '听过的平台歌曲再听时马上开始。满了先删最久没听的'),
      pluginOn('library.song-cache') && s.kept_songs.songs > 0 && row('已缓存的歌曲', button('清空', { cmd: 'options', action: { op: 'empty-songs' } }), `${s.kept_songs.songs} 首 · ${amount(s.kept_songs.bytes)}`),
    ]) + group('无法播放时', [
      row('重试次数', number('retries', [[0, '不重试'], [1, '1 次'], [2, '2 次'], [3, '3 次'], [5, '5 次']]), '播放失败时，同一首歌再试几次'),
      row('每首歌询问的音源', number('scripts', [[1, '1 个'], [2, '2 个'], [3, '3 个'], [0, '全部']]), '一个音源没有找到时，最多问几个'),
      ...['先尝试', '然后', '最后'].slice(0, Math.min(3, o.steps.length + 1)).map((name, i) => row(name, `<select class="tb-select" onchange="setStep(${i},this.value)">${[...STEPS, ['', '无']].map(([id, label]) => `<option value="${id}" ${id === (o.steps[i] || '') ? 'selected' : ''}>${label}</option>`).join('')}</select>`, i ? '' : '换平台：播放其他平台上的同一首歌')),
      o.steps.length > 0 && flag('严格音质', 'strict_quality', '实际音质低于音源所说的音质时，按上面的顺序继续尝试'),
      row('仍然失败时自动切歌', toggle(p.auto_skip_on_error, { cmd: 'set-auto-skip-on-error' }, 'enabled'), '连续播放时才会。自己点的那首放不了会停下来，告诉你原因'),
    ]) + recordGroup(s)
  },
  lyrics(s) {
    const flag = optionFlag(s), l = s.layout, set = key => [arrangeCmd('set', { layout: {} }), 'action.layout.' + key]
    const pick = (key, usual, own, start) => choose(l[key] ? 'own' : '', [['', usual], [l[key] ? 'own' : start, own]], ...set(key))
    const elsewhere = [s.system === 'macos' && hasDesk() && flag('在菜单栏显示歌词', 'menu_lyric', '正在唱的一句跟在图标右边。图标在「常规」里打开'),
      onPhone() && inApp && flag('在车载屏幕上显示歌词', 'title_lyric', '把正在唱的一句放在系统显示歌名的地方，用蓝牙连接的汽车和手表也能看到')]
    return group('歌词页', [
      row('显示方式', choose(s.options.lyric_view, views(), options(), 'action.settings.lyric_view'), '滚动显示整首歌词，流动、阶梯、倾诉每次演一句，K 歌显示音高和下一句的开始时间'),
      s.appearance.edited?.lyric && row('颜色存在主题里', '', '下面的颜色只属于正在使用的主题，换主题时一起换'),
      (l.lyric_back || l.lyric_ink) && '<div class="s-row lyr-sample"><strong>正在唱的一句</strong><span>其他句和译文</span></div>',
      row('背景', pick('lyric_back', '跟随封面', '统一颜色', '#26304A'), '统一颜色用在所有歌曲上，动效歌词和 K 歌也一样'),
      ...toneRows('lyric_back', l.lyric_back),
      l.lyric_back && (s.theme.picture ? row('　背景透明度', tuneRange('lyric_clear', l.lyric_clear), '透出「外观」里选的背景图片') : row('　背景透明度', '', '先在「外观」里选一张背景图片，这里才能透出来')),
      lyricThrough(l) && row('　背景图片模糊', tuneRange('lyric_blur', l.lyric_blur), '动图和视频不模糊'),
      row('文字颜色', pick('lyric_ink', '自动', '自定义', lyricInk(l)), '自动会按背景选白字或黑字。其他句和译文比正在唱的一句淡'),
      ...toneRows('lyric_ink', l.lyric_ink),
      (l.lyric_back || l.lyric_ink) && row('歌词页的颜色', button('恢复默认', arrangeCmd('set', { layout: { lyric_back: '', lyric_ink: '', lyric_clear: 0, lyric_blur: 40 } }))),
      row('歌词页字号', range(s.options.lyric_size, 70, 200, '%', options(), 'action.settings.lyric_size')),
      row('对齐', choose(s.options.lyric_align, [['left', '靠左'], ['center', '居中'], ['right', '靠右']], options(), 'action.settings.lyric_align')),
      flag('逐字点亮', 'lyric_words', '关闭后整行一起点亮'),
      flag('火花', 'lyric_sparks', '每个字唱出时向四周散开，滚动时不显示'),
      row('频谱', toggle(pluginOn('lyrics.visualizer'), { cmd: 'toggle-plugin', plugin_id: 'lyrics.visualizer' }, 'on'), '在歌词页随音乐起伏'),
      flag('歌词页屏幕常亮', 'lyric_awake', '打开歌词页并且正在播放时，屏幕不自动关闭。会多用一些电'),
      flag('显示歌曲总时长', 'lyric_length', '歌词页进度条右边显示歌曲一共多长，关闭时显示还剩多久。点那个时间也能切换'),
      hasDesk() && flag('启动时全屏显示歌词', 'start_full', '用应用窗口启动时'),
    ]) + group('歌词内容', [
      flag('显示繁体字', 'traditional'), flag('罗马音放在译文上方', 'swap_lyrics'),
      row('歌词时间每次移动', `<button class="btn" onclick="menu('每次移动多少', lyricSteps(), { plain: true })">${secs(s.options.lyric_step)} 秒</button>`, '歌词页调整时间的按钮每按一次，歌词提前或延后多少'),
    ]) + group('K 歌', [
      row('K 歌下方的字', range(s.options.sing_words, 60, 250, '%', options(), 'action.settings.sing_words'), '音高条下面那排字，直播歌词也用这个大小'),
      row('音高区高度', range(s.options.sing_band, 40, 200, '%', options(), 'action.settings.sing_band'), 'K 歌和直播歌词里音高条占的高度'),
    ]) + (elsewhere.some(Boolean) ? group('其他位置', elsewhere) : '')
  },
  look(s) {
    const spoken = s.plugins.filter(p => p.manifest.group === 'language')
    return themeSettings(s) + lookSettings(s) + group('文字', [row('字体', fontButton(s.theme.font), '可以选已安装的任意字体，也可以导入字体文件，导入的字体是插件'), ...[['字号', 'font_size', [[15, '小'], [16, '标准'], [18, '大']]], ['字重', 'font_weight', [[300, '细'], [400, '标准'], [500, '中'], [600, '粗']],
      // Browsers before Chrome 62 know one weight only of a file that holds several, the one it starts with.
      s.appearance.fonts.some(f => f.variable && f.family === s.theme.font) && !CSS.supports('font-variation-settings', 'normal') ? '这台设备的浏览器太旧，只能显示这个字体的默认粗细。字太细时，请导入单一字重的字体文件' : '字体没有这一档时，用最接近的']].map(([name, key, all, note]) => row(name, `<div class="seg">${all.map(([n, label]) => `<button class="${s.layout[key] === n ? 'on' : ''}" onclick="sendCmd({cmd:'layout',action:{op:'set',layout:{${key}:${n}}}})">${label}</button>`).join('')}</div>`, note)), row('界面语言', choose(spoken.find(p => p.active)?.manifest.id, spoken.map(p => [p.manifest.id, p.manifest.name]), { cmd: 'activate-plugin' }, 'plugin_id'))])
      + group('预设', s.presets.map(x => row(x.name, (x.id === s.active_preset ? '<span class="p-note">使用中</span>' : '') + button(x.id === s.active_preset ? '恢复' : '应用', { cmd: 'apply-preset', preset_id: x.id }), x.description)))
  },
  desktop(s) {
    if (!hasDesk()) return floatSettings(s)
    const id = 'lyrics.desktop-overlay', d = s.desktop_lyric, isle = pluginOn('lyrics.island')
    const island = group('歌词岛', [row('显示歌词岛', toggle(isle, { cmd: 'toggle-plugin', plugin_id: 'lyrics.island' }, 'on'), '屏幕顶部的黑色胶囊，鼠标停留时展开成迷你播放器'),
      isle && optionFlag(s)('保持展开', 'island_open'), isle && s.options.island_place && row('位置', button('放回屏幕顶部', options({ island_place: null })))])
    if (!pluginOn(id)) return disabled('桌面歌词插件', id) + island
    const act = (op, args = {}) => ({ cmd: 'desktop-lyric', action: { op, ...args } })
    const set = key => [act('set'), 'action.settings.' + key]
    const back = d.backdrop.toUpperCase(), ready = BACKDROPS.some(b => b[0] === back)
    const flag = (name, key, note) => row(name, toggle(d[key], ...set(key)), note)
    const color = (name, key) => row(name, `<input type="color" value="${d[key] || s.theme.accent}" ${send(...set(key))}>` + (key === 'played' && d.played ? button('跟随主题', act('set', { settings: { played: '' } })) : ''))
    return `<p class="p-note">${hasWindow() ? '歌词窗口显示在运行 LX Music 的 Windows 电脑上。' : '歌词窗口显示在运行 LX Music 的 Mac 上。'}</p>` + group('桌面歌词', [
      row('显示桌面歌词', toggle(s.playback.desktop_lyrics_open, act('show'), 'action.on')),
      row('显示方式', choose(d.mode, [['single', '单行'], ['double', '双行'], ['translation', '翻译'], ...VIEWS.slice(1), ['live', '直播']], ...set('mode')), d.mode === 'live' && '和歌词页的 K 歌一样：开唱前倒数，下方滚动显示每个字的时间和音高'),
      row('对齐', choose(d.align, [['left', '靠左'], ['center', d.mode === 'single' ? '居中' : '左右错开'], ['right', '靠右']], ...set('align'))),
      flag('竖排', 'vertical'), flag('逐字点亮', 'words', '关闭后整行一起点亮'),
    ]) + group('样式', [
      row('字体', fontButton(d.font, true)),
      row('字号', range(d.size, 12, 96, '', ...set('size'))), row('行距', range(d.gap, 0, 80, '', ...set('gap'))), row('不透明度', range(d.opacity, 10, 100, '%', ...set('opacity'))),
      color('已唱颜色', 'played'), color('未唱颜色', 'color'), color('阴影颜色', 'shadow'),
    ]) + group('窗口', [
      flag('锁定歌词', 'locked', '鼠标穿透'), flag('总在其他窗口之上', 'on_top'), flag('自动刷新置顶', 'raise', '置顶后仍被某些程序遮挡时开启'), flag('不能拖出屏幕', 'inside'),
      flag('有程序全屏时隐藏', 'fullscreen_hide'), flag('暂停时变淡', 'pause_fade'), flag('暂停时隐藏', 'pause_hide', '继续播放时再出现'), flag('锁定后鼠标移入时变淡', 'hover_fade'), hasWindow() && flag('在任务栏显示', 'taskbar', '录屏软件找不到歌词窗口时开启'),
      row('恢复默认', button('窗口位置', act('reset-window')) + button('全部设置', act('reset'), { ask: '恢复桌面歌词的全部默认设置？' })),
    ]) + group('直播', [
      row('背景', choose(back, [...BACKDROPS, [ready ? '#202020' : back, '自定义']], ...set('backdrop')) + (ready ? '' : `<input type="color" value="${back}" ${send(...set('backdrop'))}>`), '录屏软件抠像时选一种纯色。显示方式选「直播」时，窗口可以被录屏软件找到'),
      row('OBS 浏览器源', `<button class="btn" onclick="copyLive()">复制地址</button>`, '在 OBS 里添加「浏览器」来源并填入地址，背景透明，不用显示歌词窗口。字体、字号和颜色跟随上面的设置'),
    ]) + island
  },
  download(s) {
    const on = id => s.plugins.find(x => x.manifest.id === id)?.enabled
    if (!on('integration.downloader')) return disabled('下载中心插件', 'integration.downloader')
    const d = s.transfers.settings, set = key => [transfer('set'), 'action.settings.' + key]
    const flag = (name, key, note) => row(name, toggle(d[key], ...set(key)), note)
    const kinds = x => d[x + '_lyrics'] ? [flag('　包含翻译', x + '_translation', '外语歌词下面加上中文翻译'), flag('　包含罗马音', x + '_roman', '标出日语、韩语、粤语等歌词的读音'), flag('　包含逐字歌词', x + '_words', '用 LX Music 播放时能逐字点亮')] : []
    return group('保存', [
      row('下载目录', pathField(entry(d.folder, '默认目录', ...set('folder')), '选择下载目录', '', s.downloads_dir) + (d.folder ? button('恢复默认', transfer('set', { settings: { folder: '' } })) : ''), s.downloads_dir), flag('按歌单分文件夹', 'by_list', '每个歌单的歌曲放进一个同名文件夹'),
...naming(d.name, set('name')),
      flag('跳过同名文件', 'skip_existing', '关闭后会覆盖原有文件'),
    ]) + group('下载', [
      row('同时下载', choose(d.parallel, [1, 2, 3, 4, 5, 6].map(n => [n, n + ' 首']), ...set('parallel')).replace('data-send', 'data-number data-send'), '数量过多可能会被音源限制'),
      flag('自动换源', 'other_source', '原平台无法下载时，用其他平台的同一首歌'),
    ]) + group('写进歌曲文件的内容', [flag('嵌入封面', 'picture', '封面图片存进歌曲文件里，在其他播放器、手机和车机上也能看到'), flag('嵌入歌词', 'tag_lyrics', '歌词存进歌曲文件里，支持的播放器能直接显示'), ...kinds('tag')])
      + group('歌词文件', [flag('同时保存歌词文件', 'file_lyrics', '在歌曲旁边存一个同名的 .lrc 文件，给不显示内嵌歌词的播放器用'), ...kinds('file'), d.file_lyrics && flag('使用 GBK 编码', 'gbk', '某些设备上中文乱码时开启')])
      + (on('dsp.wav-converter') ? group('格式转换', [flag('下载无损歌曲后转换格式', 'convert', '例如把 FLAC 转成 MP3，文件更小'),
        d.convert && row('目标格式', choose(d.format, s.transfers.formats.filter(f => f.usable).map(f => [f.id, f.name]), ...set('format'))), d.convert && flag('转换成功后删除原文件', 'delete_source', '只留下转换后的文件')]) : disabled('音频格式转换插件', 'dsp.wav-converter'))
  },
  keys(s) {
    const id = 'integration.tray-hotkeys', k = s.hotkeys
    if (!pluginOn(id)) return disabled('快捷键插件', id)
    const act = (op, args = {}) => ({ cmd: 'hotkeys', action: { op, ...args } })
    const box = (h, scope, on) => {
      const waits = recording?.scope === scope && recording.action === h.action
      return `<button class="key-box ${waits ? 'on' : ''} ${on && h[scope] ? '' : 'off'}" onclick="recordKey('${scope}','${h.action}')">${waits ? '请按下按键…' : html(keyLabel(h[scope]) || '未设置')}</button>`
    }
    return '<p class="p-note">点按按键框，再按下新的按键。Delete 清除，Esc 取消。</p>' + group('开关', [
      row('窗口内快捷键', toggle(k.local_on, act('enable', { scope: 'local' }), 'action.on'), '网页中同样有效，浏览器保留的按键除外'),
      hasDesk() && row('全局快捷键', toggle(k.global_on, act('enable', { scope: 'global' }), 'action.on'), '在运行 LX Music 的电脑上，其他程序里也能使用'),
      hasDesk() && row('键盘上的播放键', toggle(k.media, act('media'), 'action.on'), !hasWindow() && !s.options.media_card && '要先在「常规」里打开「在控制中心显示」'),
    ]) + [...new Set(k.list.map(h => h.group))].map(name =>
      `<div class="s-head key-head"><span>${html(name)}</span><small>窗口内</small>${hasDesk() ? '<small>所有程序</small>' : ''}</div><div class="s-card">${k.list.filter(h => h.group === name).map(h => row(h.name, box(h, 'local', k.local_on) + (hasDesk() ? box(h, 'global', k.global_on) : ''), h.taken ? '全局快捷键已被其他程序占用' : '')).join('')}</div>`).join('')
      + group('修改', [row('恢复默认快捷键', button('恢复默认', act('reset'), { ask: '恢复全部默认快捷键？' }))])
  },
  link(s) {
    const mcp = location.origin + '/mcp', flag = optionFlag(s)
    return group('连接', [
      onPhone() ? '' : inApp ? row('网页版', '<button class="btn" onclick="switchSide()">打开网页</button>', location.origin) : windowThere && row('应用窗口', '<button class="btn" onclick="switchSide()">打开应用</button>'),
      !onPhone() && row('MCP', button(s.mcp_enabled ? '停用' : '开启', { cmd: 'toggle-plugin', plugin_id: 'integration.mcp-server' }, { cls: s.mcp_enabled ? '' : 'btn-accent' }), '让 AI 助手搜歌、播放和修改设置'),
      !onPhone() && s.mcp_enabled && row('HTTP 端点', `<code>${html(mcp)}</code>`, '填进 AI 助手的 MCP 设置里'), !onPhone() && s.mcp_enabled && row('Stdio 命令', '<code>lx-harness --mcp</code>'),
      hasDesk() && pluginOn('integration.links') && flag('打开 lxmusic:// 链接', 'links', '在运行 LX Music 的电脑上，点击网页里的链接时搜索、打开歌单或播放'),
      pluginOn('integration.links') && row('打开链接', '<input class="p-input" placeholder="lxmusic://…" onchange="openLink(this)">'),
    ]) + (pluginOn('integration.open-api') ? group('开放 API', [
      flag('开放 API 端口', 'api_on', s.open_api.error || s.open_api.addresses.join('　') || '供直播歌词等第三方程序读取播放状态和控制播放。开启后任何网页都能使用'),
      s.options.api_on && flag('局域网内的设备也能使用', 'api_lan'),
      s.options.api_on && row('端口', entry(s.options.api_port, '23330', options(), 'action.settings.api_port').replace('data-send', 'data-number data-send')),
    ]) : '') + group('网络', [
      flag('使用代理', 'proxy_on', '关闭时按系统设置连接。局域网内的地址不经过代理'),
      row('代理地址', entry(s.options.proxy, '127.0.0.1:7890', options(), 'action.settings.proxy'), 'HTTP 代理，格式为「主机:端口」'),
    ]) + group('数据', [
      pluginOn('integration.webdav-sync') && row('导入备份', '<button class="btn" onclick="loadList()">选择文件…</button>', '歌单或设置，也可以是原版导出的文件'),
      pluginOn('integration.webdav-sync') && row('导出', '<button class="btn" onclick="saveAll()">歌单…</button><button class="btn" onclick="saveFile(\'what=settings&kind=json\')">设置</button>', '歌单可以存成 LXMC、JSON、文本或表格'),
      !onPhone() && pluginOn('library.legacy-lxdb-ro') && row('从原版 LX Music 导入', '<button class="btn" onclick="moveIn()">导入…</button>', s.original_dir || '没有在运行 LX Music 的电脑上找到，可以填写它的文件夹'),
      row('设备同步与备份', '<button class="btn" onclick="setPage(\'sync\')">打开</button>'),
    ]) + foliaSettings(s)
  },
  general(s) {
    const flag = optionFlag(s), o = s.options
    const number = (key, items) => choose(o[key], items, options(), 'action.settings.' + key).replace('data-send', 'data-number data-send')
    const window = hasWindow() ? [startIn(s), ...songFiles(s), flag('关闭窗口时收到托盘', 'close_to_tray', '继续在后台播放，从托盘图标打开或退出'), flag('窗口打开时也显示托盘图标', 'tray_always'), row('托盘图标', choose(o.tray_icon, [['app', '软件图标'], ['origin', '原版绿色'], ['white', '白色'], ['black', '黑色'], ['auto', '跟随系统深浅']], options(), 'action.settings.tray_icon')), flag('在任务栏图标上显示进度', 'taskbar_progress'), flag('在系统媒体面板中显示', 'media_card')]
      : s.system !== 'macos' ? [] : !hasDesk() ? [startIn(s)] : [startIn(s), ...songFiles(s), flag('在菜单栏显示图标', 'menu_bar', '不用打开窗口就能切歌、开关歌词'), flag('在控制中心显示', 'media_card', '键盘和耳机上的播放键也要靠它'), flag('在程序坞图标上显示进度', 'taskbar_progress')]
    return (window.length ? group('启动与窗口', window) : '') + phoneSettings(s) + group('歌单', [
      row('新添加的歌曲', button('放在顶部', listsCmd('add-first', { on: true }), { cls: s.lists.add_first ? 'btn-accent' : '' }) + button('放在底部', listsCmd('add-first', { on: false }), { cls: s.lists.add_first ? '' : 'btn-accent' })),
      flag('试听的歌自动加入「试听列表」', 'keep_tried', '在搜索、排行榜和歌单广场里点歌播放时'),
      pluginOn('library.dislike-list') && row('不喜欢的歌曲', '<button class="btn" onclick="editDislikes()">编辑…</button>', s.disliked_count ? `${s.disliked_count} 条规则` : '没有规则'),
      row('导入本地音乐', `<span class="path-field">${entry('', '输入文件夹，回车导入', { cmd: 'import-local-paths' }, 'paths.0')}<button class="btn" onclick="addLocal()">选择…</button></span>`, '选择运行 LX Music 的设备上的文件夹或歌曲'),
    ]) + group('搜索', [
      row('搜索记录', number('history', [[0, '不保存'], [12, '12 条'], [30, '30 条'], [50, '50 条']])), flag('显示热门搜索', 'hot_search'), flag('打开搜索页时定位到搜索框', 'focus_search'), flag('离开搜索页时清空搜索框', 'clear_search'),
    ]) + group('更新与插件', [
      ...updateRows(s),
      row('插件中心', '<button class="btn" onclick="setPage(\'plugins\')">打开</button>', s.plugins_dir),
    ]) + group('关于', [
      row(`LX Music 原生版 ${s.version}`, `<a class="btn" href="${SITE}" target="_blank" rel="noopener">项目主页</a>${s.update?.enabled ? '' : `<a class="btn" href="${SITE}/releases" target="_blank" rel="noopener">下载新版本</a>`}<a class="btn" href="${SITE}/issues" target="_blank" rel="noopener">反馈问题</a>`, '预览版 · Apache License 2.0'),
      row('声明', '', '非官方的个人分支，与 LX Music 原作者无关。播放器本身不提供音频、歌词和封面，代码由 AI 编程助手完成。'),
    ])
  },
}

const updateCmd = op => ({ cmd: 'update', action: { op } })
/** Whether there is a new version of the player, and what to do about it. */
function updateRows(s) {
  const u = s.update
  if (!u?.enabled) return []
  const page = `<a class="btn" href="${html(/^https:\/\//.test(u.page) ? u.page : SITE + '/releases')}" target="_blank" rel="noopener">打开发布页</a>`, check = button('检查更新', updateCmd('check'))
  const size = u.megabytes ? ` · ${u.megabytes} MB` : '', here = u.kind === 'android' && onPhone() && inApp
  const [note, act] = {
    checking: ['正在检查…', ''], latest: [`${u.now} · 已经是最新版本`, check], unpublished: [`${u.now} · 还没有发布可以自动更新的版本`, check + page], failed: [u.note, button('重试', updateCmd(u.title ? 'download' : 'check')) + page],
    found: u.kind ? [`有新版本：${u.title}${size}`, button('下载并安装', updateCmd('download'), { cls: 'btn-accent' }) + page] : [`有新版本：${u.title}`, page],
    loading: [`正在下载 ${u.title} · ${u.percent}%`, button('取消', updateCmd('cancel'))],
    ready: [u.note || `${u.title} 已经下载好`, here ? installButtons() : u.kind === 'android' ? '' : `<button class="btn btn-accent" onclick="updateNow()">重启并更新</button>`],
  }[u.state] || [u.now, check]
  return [
    row('软件更新', act, note), u.state === 'found' && u.how && row('怎么更新', '', u.how).replace(/\n/g, '<br>'), ['found', 'loading', 'ready'].includes(u.state) && u.notes && row('更新内容', '', u.notes.replace(/\n/g, ' · ')),
    row('有新版本时', choose(s.options.update, u.kind && u.kind !== 'android' ? [['auto', '自动下载，退出时装好'], ['tell', '先问我'], ['off', '不检查']] : [...(u.kind ? [['auto', '自动下载']] : []), ['tell', '先问我'], ['off', '不检查']], options(), 'action.settings.update'), u.how ? '这里只提醒，不会自己下载' : '安装包走插件市场的下载线路，国内国外都能下。核对过签名和校验值才会安装'),
    pluginOn('integration.plugin-market') && row('插件有新版本时', button('检查', { cmd: 'market', action: { op: 'check' } }) + choose(s.options.plugin_update, PLUGIN_NEWS, options(), 'action.settings.plugin_update'), '启动时查一次，以后每 3 小时查一次。新版本要更多权限时，总会先问你'),
    pluginOn('source.lx-sandbox') && row('音源有新版本时', button('检查', { cmd: 'sources', action: { op: 'check' } }) + choose(s.options.source_update, SOURCE_NEWS, options(), 'action.settings.source_update'), '每 12 小时到导入音源的网址查一次。音源的服务器说脚本太旧时，马上查'),
    pluginOn('integration.plugin-market') && row('下载线路', '<button class="btn" onclick="openLines()">管理…</button>', 'GitHub 连不上时换用的镜像站，可以自己添加和测速'),
  ]
}
/** The player goes away for a moment and comes back as the new version. */
async function updateNow() {
  if (!await sure('重启并更新？播放会停几秒，歌单和设置都保留。')) return
  const old = snap.update.now, r = await sendCmd(updateCmd('install'))
  if (!r.ok) return
  toast('正在更新，马上回来…')
  for (let i = 0; i < 60; i++) {
    await new Promise(done => setTimeout(done, 1000))
    const s = await fetch('/api/snapshot').then(r => r.json()).catch(() => null)
    if (s && s.update.now !== old) return location.reload()
  }
}

const SITE = 'https://github.com/xinzhihong-ship-it/lx-music-desktop-enhanced'

async function acrSettings() {
  const r = snap.recognition, kept = r.acr_secret_set
  const v = await askAll('ACRCloud 设置', '在 acrcloud.com 创建 Audio & Video Recognition 项目后获得。Secret 加密保存在运行 LX Music 的设备上。', [['启用 ACRCloud（可识别翻唱与现场版）', r.acr_enabled, 'switch'],
    ['主机', r.acr_host, 'text', 'identify-….acrcloud.com'], ['Access Key', r.acr_key], [kept ? 'Access Secret（留空则保持不变）' : 'Access Secret', '', 'password']])
  if (!v) return
  if (v[0] && (!v[1] || !v[2] || !v[3] && !kept)) return toast('启用前请填写完整的主机、Access Key 和 Access Secret。')
  sendCmd({ cmd: 'recognize', action: { op: 'acrcloud', enabled: v[0], host: v[1], key: v[2], ...(v[3] ? { secret: v[3] } : {}) } })
}
/** The page is open on the computer that the player runs on. */
const atHome = () => ['127.0.0.1', 'localhost', '[::1]'].includes(location.hostname)
const PAGES = {
  settings(s) {
    // The order and the names are those of `lx_contract::settings::TABS`.
    const tabs = [['play', '播放'], ['lyrics', '歌词'], hasOverlay() && ['desktop', '桌面歌词'], ['look', '外观'], ['download', '下载'], !onPhone() && ['keys', '快捷键'], ['link', '连接与备份'], ['general', '常规']].filter(Boolean)
    return heading('设置', '', findBox('settings', settingsFind, '搜索设置')).replace('"p-actions"', '"p-actions list-tools"') + `<div class="set-body">${settingsFind ? settingsFound(s, tabs)
      : `<div class="plaza-bar">${seg(tabs, settingsTab, 'settingsTab', '分类')}</div>` + tryDraw(() => settingsPage(s, settingsTab), wrongPage)}</div>`
  },
  downloads(s) {
    const on = id => s.plugins.find(x => x.manifest.id === id)?.enabled
    const turns = s.transfers.conversions, busy = ['queued', 'running', 'paused']
    const fits = { all: () => true, busy: t => busy.includes(t.state), done: t => t.state === 'done', failed: t => t.state === 'failed' }
    const count = (name, n) => n ? `${name} ${n}` : name
    const bar = `<div class="plaza-bar">${seg([['all', '全部'], ['busy', '进行中'], ['done', '已完成'], ['failed', '出错']].map(([id, name]) => [id, count(name, s.downloads.filter(fits[id]).length)])
      .concat([['convert', count('格式转换', turns.length)]]), downloadTab, 'downloadTab', '状态')}</div>`
    const list = (rows, text) => rows.length ? `<div class="s-card">${rows.join('')}</div>` : `<p class="p-note">${text}</p>`
    const item = (title, note, percent, state, tools) => `<div class="p-row d-row"><div class="p-main"><strong>${html(title)}</strong><small>${html(note)}</small>
      ${percent < 100 && ['running', 'paused'].includes(state) ? `<div class="d-bar"><i style="width:${percent}%"></i></div>` : ''}</div>${tools}</div>`
    if (downloadTab === 'convert') {
      const states = { queued: '等待转换', running: '正在转换' }
      const clear = turns.some(t => t.state === 'done') ? button('清除已完成', transfer('remove-conversions')) : ''
      return heading('下载', '', clear) + bar + (on('dsp.wav-converter') ? list(turns.map(t => item(t.name, `${t.format} · ${states[t.state] || t.note || '已完成'}`, t.percent, t.state,
        (t.state === 'running' ? button('停止', transfer('stop-conversion', { id: t.id })) : '') + (t.state === 'failed' ? button('重试', transfer('retry-conversion', { id: t.id })) : '')
        + (t.state === 'running' ? '' : button('移除', transfer('remove-conversions', { ids: [t.id] }))))), '没有转换任务。本地歌曲右侧的按钮可以转换格式。') : disabled('音频格式转换插件', 'dsp.wav-converter'))
    }
    if (!on('integration.downloader')) return heading('下载', '') + bar + disabled('下载中心插件', 'integration.downloader')
    const some = (...states) => s.downloads.some(t => states.includes(t.state))
    const tools = (some('queued', 'running') ? button('全部暂停', transfer('pause')) : some('paused', 'failed') ? button('全部开始', transfer('start')) : '') + (some('done') ? button('清除已完成', transfer('clear')) : '')
    const status = t => ({ queued: '等待下载', paused: `已暂停 · ${t.progress_pct}%`, failed: t.note, done: '',
      running: t.note || `${t.progress_pct}% · ${t.speed > 1048576 ? (t.speed / 1048576).toFixed(1) + ' MB/s' : Math.round(t.speed / 1024) + ' KB/s'}` })[t.state]
    return heading('下载', s.downloads_dir, tools) + bar + list(s.downloads.filter(fits[downloadTab]).map(t => item(t.title, [t.artist, t.quality, status(t)].filter(Boolean).join(' · '), t.progress_pct, t.state,
      (t.state === 'done' ? button('播放', transfer('play', { id: t.id })) : ['queued', 'running'].includes(t.state) ? button('暂停', transfer('pause', { ids: [t.id] })) : button('开始', transfer('start', { ids: [t.id] })))
      + button('移除', transfer('remove', { ids: [t.id] })))), '这里还没有歌曲。在歌曲的「更多」菜单里点「下载」，歌曲会出现在这里')
  },
  search(s) {
    const v = s.search, q = lastQuery, songs = s.tracks.length, lists = s.search_songlists.length
    const waiting = pendingSearch && q && (s.last_search_query !== q || s.last_search_source !== searchSrc || s.search_lists_mode !== searchLists)
    const count = searchLists ? lists : songs
    const note = !q ? '' : waiting || s.catalog_loading ? '正在搜索…' : count ? `${count}${v.more ? '+' : ''} ${searchLists ? '个歌单' : '首歌'}` : ''
    const order = q && searchLists ? `<select class="tb-select" aria-label="排序" onchange="sendCmd({cmd:'search',action:{op:'order',order:this.value}})">${v.orders.map(o => `<option value="${o.id}" ${o.id === v.order ? 'selected' : ''}>${html(o.name)}</option>`).join('')}</select>` : ''
    const save = q && !waiting && !searchLists && !s.catalog_loading && songs ? playAll() + button('存为歌单', { cmd: 'save-current-to-playlist' }) : ''
    const names = { wy: '网易云', tx: 'QQ', kg: '酷狗', kw: '酷我', mg: '咪咕', bili: 'B 站', qs: '汽水', git: '索引', all: '聚合' }
    const head = heading(q ? `“${q}”` : '搜索', '', `<span class="p-note">${note}</span>${order}${save}`) + `<div class="plaza-bar">
      <div class="seg" aria-label="平台">${s.platforms.filter(p => p.enabled).map(p => `<button class="${searchSrc === p.id ? 'on' : ''}" onclick="selectSearchPlat('${p.id}')">${names[p.id] || html(p.label)}</button>`).join('')}</div>
      <div class="seg" aria-label="类型"><button class="${searchLists ? '' : 'on'}" onclick="selectSearchType(false)">单曲</button><button class="${searchLists ? 'on' : ''}" onclick="selectSearchType(true)">歌单</button></div></div>`
    if (!q) {
      const history = s.search_history.length ? `<div class="sec-row"><div class="sec-h2">最近搜索</div><button class="link-btn" onclick="sendCmd({cmd:'clear-search-history'})">清空</button></div>
        <div class="plaza-tags" style="margin-bottom:26px">${s.search_history.map(w => `<button class="pill-btn" onclick="takeTip(this.textContent)">${html(w)}</button>`).join('')}</div>` : ''
      const words = s.options.hot_search ? v.hot : []
      const one = words.length === 1 && words[0]
      const columns = one ? [0, 10].map(from => [from ? '' : one.name, from, one.words.slice(from, from + 10)]).filter(c => c[2].length) : words.map(h => [h.name, 0, h.words.slice(0, 10)])
      const hot = columns.length ? `<div class="sec-h2" style="margin-bottom:12px">热门搜索</div><div class="hot-cols">${columns.map(([name, from, words]) => `<div><h4>${html(name)}</h4>${words.map((w, i) =>
        `<button class="hot-row ${from + i < 3 ? 'top' : ''}" onclick="takeTip(this.lastElementChild.textContent)"><b>${from + i + 1}</b><span>${html(w)}</span></button>`).join('')}</div>`).join('')}</div>`
        : v.hot_loading ? '<p class="p-note">正在读取热门搜索…</p>' : history ? '' : '<p class="p-note">在左上角输入歌名、歌手，或粘贴歌单链接</p>'
      return head + history + hot
    }
    if (waiting) return head
    const more = { cmd: 'search', action: { op: 'more' } }
    const end = count && (v.more || v.loading_more || v.error) ? `<div class="plaza-end">${v.loading_more ? '正在加载更多…' : button(v.error ? '加载失败，重试' : searchLists && v.order ? '加载更多并重新排列' : '加载更多', more)}</div>` : ''
    if (!searchLists) return head + trackRowsHtml(s.tracks) + end
    if (!lists) return head + `<p class="p-note">${s.catalog_loading ? '正在搜索歌单…' : html(v.error || '没有找到相关歌单')}</p>`
    return head + `<div class="p-tiles">${s.search_songlists.map((l, i) => tile(l.cover, i, l.name, [names[l.source], v.order === 'plays' && l.play_count ? talkCount(l.play_count) + ' 次播放' : l.track_count ? l.track_count + ' 首' : '', l.author].filter(Boolean).join(' · '), { cmd: 'open-songlist', source: l.source, name: l.name, playlist_id: l.id }, 'library', listDay(l))).join('')}</div>` + end
  },
  songlist(s) {
    const v = s.plaza
    const picker = (items, key, label) => choose(v[key], items.map(i => [i.id, i.name]), { cmd: 'plaza', action: { op: 'open' } }, 'action.' + key).replace('<select', `<select aria-label="${label}"`)
    const seg = (items, key, label) => narrow.matches ? picker(items, key, label) : `<div class="seg" aria-label="${label}">${items.map(i => `<button class="${i.id === v[key] ? 'on' : ''}" data-cmd="${html(JSON.stringify({ cmd: 'plaza', action: { op: 'open', [key]: i.id } }))}">${html(i.name)}</button>`).join('')}</div>`
    const chip = t => `<button class="pill-btn ${t.id === v.tag.id ? 'on' : ''}" data-id="${html(t.id)}" onclick="pickCategory(this.dataset.id)">${html(t.name)}</button>`
    const from = v.sources.length ? seg(v.sources, 'source', '平台') : ''
    const link = `<button class="btn plaza-link" aria-label="打开链接…" title="粘贴各平台的歌单链接" onclick="openListLink()">${narrow.matches ? line('<path d="m9 15 6-6m-4-3 2-2a5 5 0 0 1 7 7l-2 2m-5 5-2 2a5 5 0 0 1-7-7l2-2"/>') : '打开链接…'}</button>`
    const head = findHead('songlist', from + link)
    if (!v.sources.length) return head + disabled('音乐平台', 'source.netease-public')
    const sorts = `<div class="plaza-sort">${v.sorts.length > 1 ? seg(v.sorts, 'sort', '平台顺序') : ''}${picker(v.orders, 'order', '排序')}</div>`
    const toggle = `<button class="pill-btn ${plazaAll || v.tag.id ? 'on' : ''}" onclick="plazaAll=!plazaAll;render()">${html(plazaAll || !v.tag.name ? '全部分类' : v.tag.name)} ${plazaAll ? '▴' : '▾'}</button>`
    if (plazaAll) {
      const all = chip({ id: '', name: '全部歌单' })
      return head + `<div class="plaza-find"><div class="plaza-tags all">${toggle}${narrow.matches ? '' : all}</div>${sorts}</div>${narrow.matches ? `<div class="plaza-tags">${all}</div>` : ''}` + (v.groups.map(g => `<div class="plaza-group"><span>${html(g.name)}</span><div class="plaza-tags">${g.tags.map(chip).join('')}</div></div>`).join('') || '<p class="p-note">正在加载分类…</p>')
    }
    const note = l => [l.play_count && v.order !== 'songs' || !l.track_count ? l.play_count ? talkCount(l.play_count) + ' 次播放' : '' : l.track_count + ' 首', l.author].filter(Boolean).join(' · ')
    const more = { cmd: 'plaza', action: { op: v.lists.length ? 'more' : 'refresh' } }
    const end = v.loading ? '正在加载…' : v.order && v.more && !v.error ? `<p class="p-note">已排列 ${v.lists.length} 个歌单</p>` + button('加载更多并重新排列', more) : v.error ? html(v.error) + ' ' + button('重试', more) : v.more ? button('加载更多', more) : v.lists.length ? '没有更多歌单了' : '这个分类下没有歌单'
    return head + `<div class="plaza-find"><div class="plaza-tags">${toggle}${v.hot.filter(t => t.id !== v.tag.id).map(chip).join('')}</div>${sorts}</div>`
      + `<div class="p-tiles">${v.lists.map((l, i) => tile(l.cover, i, l.name, note(l), { cmd: 'open-songlist', source: l.source, name: l.name, playlist_id: l.id }, 'library', listDay(l))).join('')}</div><div class="plaza-end">${end}</div>`
  },
  lyrics(s) {
    const p = s.playback
    const cur = p.current_track
    const i = cur ? Math.max(0, s.tracks.findIndex(t => t.id === cur.id)) : 0
    const art = playingArt(cur, i)
    const talk = s.comments
    const lines = s.lyrics_lines.map(l => `<div class="lyr-line">${lyricWords(l)}${
      (s.options.swap_lyrics ? ['roman', 'translation'] : ['translation', 'roman']).map(k => p['show_' + k] && l[k] ? `<small>${html(l[k])}</small>` : '').join('')}</div>`).join('')
    const find = s.lyric_finder
    const view = viewNow(), panel = talk.open || find.open || s.song_key.open, singing = view === 'sing' && !panel && s.sing.lines.length > 0
    const right = singing ? `<div class="lyr-play lyr-sing"><canvas></canvas>${singKeys(s)}</div>` : talk.open ? commentPanel(talk) : find.open ? finderPanel(find) : s.song_key.open ? keyPanel(s.song_key) : lines && !['scroll', 'sing'].includes(view) ? `<div class="lyr-play" style="--lyr:${s.options.lyric_size / 100}"><canvas></canvas><div></div></div>` : lines ? `<div class="lyr-lines ${s.options.lyric_align}" style="--lyr:${s.options.lyric_size / 100}">${lines}</div>` : `<div class="lyr-none">${noLyrics(s)}${cur && find.enabled ? `<br>${button('搜索歌词', finderAct('open'))} <button class="btn" onclick="finderFile()">导入歌词文件…</button>` : ''}</div>`
    const picture = filmOn(s) && !singing, offset = lines && p.lyric_offset_ms
    return `<div class="lyr ${phoneWords || panel || pop.preview ? 'words' : ''} ${pop.preview ? 'preview' : ''} ${singing ? 'sing' : ''} ${picture ? film.wide && !panel ? 'film-on wide' : 'film-on' : ''}"><div class="lyr-bg" style="background:${html(lyricBack(cur))}"></div>
      <div class="lyr-top"><button class="lyr-icon" title="收起" aria-label="收起" onclick="toggleLyricsStage()">${line('<path d="m5.500 9 6.500 6.500L18.500 9"/>')}</button><span></span>
        <button class="btn lyr-time ${offset ? 'on' : ''}" data-pop="time" title="歌词和歌声对不上时，在这里调整" onclick="showPop('time',event)">${offset ? secs(offset, true) + 's' : '时间'}</button><button class="lyr-icon lyr-looks" data-pop="looks" title="歌词样式" aria-label="歌词样式" onclick="showPop('looks',event)">Aa</button><button class="lyr-icon lyr-more" title="更多" aria-label="更多" onclick="playingMenu()">${line('<path d="M5 12h.01M12 12h.01M19 12h.01"/>')}</button>${
        document.fullscreenEnabled && desktopLyrics() ? `<button class="lyr-icon" title="${full.on ? '退出全屏' : '全屏'}" aria-label="${full.on ? '退出全屏' : '全屏'}" onclick="fullLyrics()">${line(full.on ? '<path d="M9.500 4.500v5h-5M14.500 4.500v5h5M9.500 19.500v-5h-5M14.500 19.500v-5h5"/>' : '<path d="M4.500 9.500v-5h5M19.500 9.500v-5h-5M4.500 14.500v5h5M19.500 14.500v5h-5"/>')}</button>` : ''}</div>
      <div class="lyr-body"><div class="lyr-song">${picture ? `<div class="lyr-film" style="background:${html(art)};aspect-ratio:${film.ratio || 16 / 9}" title="${full.on ? '' : film.wide ? '显示歌词' : '放大画面'}" onclick="filmClick(event)"></div>` : `<div class="lyr-art" role="button" title="${p.playing ? '暂停' : '播放'}" aria-label="封面，${p.playing ? '暂停' : '播放'}" style="background:${html(art)}" onclick="togglePlayWebAware()"></div>`}
        <strong>${html(cur ? cur.title : 'LX Music')}</strong>${compact() ? '' : keyTag(s.song_key)}<small>${html(cur ? [cur.artist, cur.album].filter(Boolean).join(' — ') : '还没有播放歌曲')}</small>${pluginOn('lyrics.visualizer') ? '<canvas class="lyr-bars"></canvas>' : ''}${compact() ? '' : deckKeys(p)}</div>${right}${compact() ? nowKeys(p) : ''}</div></div>`
  },
  sources(s) {
    const d = s.sources
    if (!d.enabled) return heading('音源', '') + disabled('自定义音源插件', 'source.lx-sandbox')
    const act = (op, args = {}) => ({ cmd: 'sources', action: { op, ...args } })
    const first = s.playback.active_lx_source
    const state = x => ({
      off: '已停用', unknown: '使用时自动启动', starting: '正在启动…', failed: `启动失败：${x.error}`,
      ready: x.running ? `运行中 · ${(x.memory_kb / 1024).toFixed(1)} MB` : '就绪，闲置时已释放内存',
    })[x.phase]
    const card = (x, i) => `<div class="set-card"><div class="set-row"><div class="p-main"><strong><span data-raw>${i + 1}. ${html(x.name)}</span>${x.id === first ? ' <span class="p-first">优先</span>' : ''}</strong>
        <small>${html([x.version && `v${x.version.replace(/^v/i, '')}`, x.author, state(x)].filter(Boolean).join(' · '))}</small></div>
        <div class="p-actions">${button('↑', act('move', { id: x.id, delta: -1 }), { off: i === 0 })}${button('↓', act('move', { id: x.id, delta: 1 }), { off: i === d.scripts.length - 1 })}
        ${button(x.enabled ? '停用' : '启用', { cmd: 'toggle-plugin', plugin_id: x.id }, { cls: x.enabled ? '' : 'btn-accent' })}</div></div>
      ${x.platforms.length || x.local ? `<div class="p-actions">${x.platforms.map(p => `<span class="p-chip" title="${html(p.qualities.join('、'))}">${html(p.label)} <b>${html(p.qualities[0])}</b></span>`).join('')}${x.local ? '<span class="p-chip">本地歌曲 <b>歌词封面</b></span>' : ''}</div>`
        : `<span class="p-note">${html(x.description)}</span>`}
      ${x.note ? `<div class="set-row"><span style="color:var(--accent)">${html(x.note)}</span>${{ update: button('更新', act('update', { id: x.id }), { cls: 'btn-accent' }), check: button('检查更新', act('check', { id: x.id })), address: sourceFrom(x),
        open: `<a class="btn" href="${html(x.update_url)}" target="_blank" rel="noreferrer noopener">打开链接</a>` }[x.remedy] || ''}</div>` : ''}
      <details><summary class="p-note">更多</summary><div class="p-actions" style="margin-top:8px">
        ${x.enabled ? button(x.id === first ? '不再优先使用' : '优先使用', { cmd: 'set-active-lx-source', source_id: x.id === first ? 'auto' : x.id }) + button('立即启动', act('start', { id: x.id })) : ''}
        ${button(x.alerts ? '不再提醒新版本' : '有新版本时提醒', act('alerts', { id: x.id, enabled: !x.alerts }))}
        <button class="btn" onclick="saveFile('what=source&id=${encodeURIComponent(x.id)}')">导出脚本…</button>
        <button class="btn" onclick="savePlugin(${html(JSON.stringify(x.id))})">打包成文件</button><button class="btn" onclick="marketSubmit(${html(JSON.stringify(x.id))})">提交到插件市场…</button>
        ${x.url && x.remedy !== 'check' ? button('检查更新', act('check', { id: x.id })) : ''}${x.remedy === 'address' ? '' : sourceFrom(x)}
        ${onPhone() ? '' : button('打开所在位置', { cmd: 'reveal-plugin', plugin_id: x.id })}
        ${button('删除', { cmd: 'remove-user-plugin', plugin_id: x.id }, { ask: `删除音源「${x.name}」？脚本会移到插件目录的 .removed 文件夹。` })}</div></details></div>`
    const imports = '<button class="btn btn-accent" onclick="openOnlineModal()">从链接导入</button><button class="btn" onclick="triggerPickLxJs()">从文件导入</button>'
    const top = heading('音源', '从上往下依次询问，用第一个给出地址的', (d.scripts.some(x => x.url && x.enabled) ? button('检查更新', act('check')) : '') + imports)
    if (!d.scripts.length) return top + '<div class="set-card p-hero"><strong>还没有自定义音源</strong><span class="p-note">导入落雪音源脚本（.js）后，可以播放各平台的完整歌曲。没有音源时只能播放免费歌曲和本地音乐。</span></div>'
    const t = d.test
    sourceWords ??= { ...t.words }
    const form = `<div class="set-card"><div class="set-row"><strong>音质测试</strong><div class="p-actions">${t.blocks.length && !t.running ? '<button class="btn" onclick="copySourceTest()">复制结果</button>' : ''}
        ${t.running ? button('停止', act('stop-test')) : '<button class="btn btn-accent" onclick="testSources([])">测试已启用的音源</button>'}</div></div>
      ${t.running ? `<span class="p-note">${html(t.now)}（${t.done} / ${t.total}）</span><progress max="${t.total}" value="${t.done}" style="width:100%"></progress>`
        : `<span class="p-note">填歌名，或「歌名 歌手」，没填的平台会跳过。会逐档请求地址并读取文件开头，核对真实音质。</span>
      <div class="p-grid">${['wy', 'tx', 'kg', 'kw', 'mg'].map(id => `<label class="p-note p-field">${PLATFORM_NAMES[id]}<input class="p-input" value="${html(sourceWords[id] || '')}" oninput="sourceWords.${id}=this.value"></label>`).join('')}</div>`}</div>`
    const got = r => r.kind === 'pass' ? html(r.got) : r.kind === 'less' ? `<span style="color:var(--accent)">降级为 ${html(r.got || '较低音质')}</span>`
      : r.kind === 'unknown' ? '无法确认' : r.kind === 'unsupported' ? '—' : '<span style="color:var(--accent)">获取失败</span>'
    const blocks = t.blocks.map(b => `<div class="set-card"><div class="set-row"><div class="p-main"><strong>${html([b.script, b.label].filter(Boolean).join(' · '))}</strong><small>${html([b.song, b.summary].filter(Boolean).join('　'))}</small></div>
      <span class="p-note">${b.best ? `实际最高 ${html(b.best)}` : ''}</span></div>
      <table class="p-table">${b.rows.map(r => `<tr class="${r.kind}"><td>${html(r.level)}</td><td>${got(r)}</td><td>${html(r.detail)}</td></tr>`).join('')}</table></div>`).join('')
    return top + d.scripts.map(card).join('') + form + blocks
  },
  sync(s) {
    const d = s.sync
    const w = s.cloud
    const cloudAct = (op, args = {}) => ({ cmd: 'cloud', action: { op, ...args } })
    const cloud = w.enabled ? `<div class="set-card"><div class="set-row"><strong>WebDAV 云端</strong>${w.url ? button(w.auto ? '关闭自动同步' : '开启自动同步', cloudAct('auto', { enabled: !w.auto })) : ''}</div>
      <span class="p-note">${html(!w.url ? '歌单存在自己的网盘或 NAS，不用两台同时在线' : w.busy ? '正在同步…' : w.message || (w.last_sync ? `上次同步 ${ago(w.last_sync)}` : '尚未同步歌单'))}</span>
      ${w.url ? `<div class="p-actions">${button('立即同步', cloudAct('sync'), { cls: 'btn-accent', off: w.busy })}
        ${button('覆盖云端', cloudAct('upload'), { off: w.busy, ask: '云端的全部歌单会换成本机的歌单，确定吗？' })}
        ${button('覆盖本机', cloudAct('download'), { off: w.busy, ask: '本机的全部歌单会换成云端的歌单，当前歌单会先备份。确定吗？' })}
        ${button('上传音源', cloudAct('upload-sources'), { off: w.busy, ask: '云端的自定义音源会换成已启用的音源，确定吗？' })}
        ${button('下载音源', cloudAct('download-sources'), { off: w.busy, ask: '安装云端保存的自定义音源？请只安装来源可信的脚本。' })}</div>` : ''}
      <details><summary class="p-note">${w.url ? html(w.url) : '设置'}</summary><div class="p-actions" style="margin-top:8px">
        <input id="cloud-url" class="p-input" aria-label="服务器地址" placeholder="https://…" value="${html(w.url)}" style="flex:1 1 220px">
        <input id="cloud-user" class="p-input" aria-label="用户名" placeholder="用户名" autocomplete="off" value="${html(w.user)}">
        <input id="cloud-pass" class="p-input" type="password" aria-label="应用密码" autocomplete="new-password" placeholder="${w.pass_set ? '沿用已保存的密码' : '应用密码'}">
        <input id="cloud-path" class="p-input" aria-label="文件夹" value="${html(w.path)}">
        <label><input id="cloud-auto" type="checkbox" ${w.auto || !w.url ? 'checked' : ''}> 自动同步</label><button class="btn btn-accent" onclick="cloudSave()">保存</button></div></details></div>` : ''
    if (!d.enabled) return heading('设备同步', '') + disabled('设备同步插件', 'integration.device-sync') + cloud
    const act = (op, args = {}) => ({ cmd: 'sync', action: { op, ...args } })
    const c = d.choice
    const choice = c ? `<div class="set-card"><strong>与「${html(c.device)}」首次同步${c.kind === 'list' ? '歌单' : '不喜欢的歌曲'}，两边都有内容</strong>
      <span class="p-note">合并会保留两边内容并去重，覆盖会替换其中一边。操作前自动备份。</span>
      <div class="p-actions">${SYNC_MODES.slice(0, c.kind === 'list' ? 6 : 4).map(([mode, label], i) => button(label, act('choose', { mode }), { cls: i ? '' : 'btn-accent' })).join('')}${button('取消同步', act('choose', { mode: 'cancel' }))}</div></div>` : ''
    const what = `<div class="set-card"><strong>同步内容</strong>${SYNC_KINDS.map(([id, name, note]) => { const on = d.kinds.includes(id), all = syncThings(id)
      return `<div class="set-row"><div class="sync-what"><span>${name}</span><small>${note}</small></div><span class="p-actions">${on && all.length ? `<button class="btn" onclick="syncPick('${id}')">选择…</button>` : ''}<input type="checkbox" class="switch" aria-label="${name}" ${on ? 'checked' : ''} onchange="sendCmd({cmd:'sync',action:{op:'share',kind:'${id}',enabled:this.checked}})"></span></div>` }).join('')}
      <span class="p-note">设置、音源和插件加密传输，只在新版播放器之间同步，两台都要打开。一台上删除，不影响另一台。</span></div>`
    const history = d.history.length ? `<div class="set-card"><strong>同步前的备份</strong>${d.history.map(k => `<div class="p-row"><div class="p-main"><strong>${html(k.reason)}</strong>
      <small>${ago(k.id)} · ${k.settings ? '设置' : `${k.lists} 个歌单 · ${k.songs} 首歌曲`}</small></div>${button('恢复', act('restore', { id: k.id }), { ask: k.settings ? '恢复这份设置？只改这台设备，当前设置会先备份。' : '恢复到这个备份？已连接的设备也会随之更改，当前内容会先备份。' })}</div>`).join('')}</div>` : ''
    return heading('设备同步', '在设备之间保持一致，内容可以自己选') + syncAsked(d) + choice + syncServer(d) + syncClient(d) + syncDevices(d) + what + cloud + history
  },
  accounts(s) {
    const data = s.accounts
    if (!data.enabled) return heading('平台音乐', '') + disabled('平台账号插件', 'integration.platform-accounts')
    const act = (op, args = {}) => ({ cmd: 'account', action: { op, ...args } })
    const login = data.login && data.login.stage !== 'done' ? data.login : null
    const app = login?.wechat ? '微信' : login?.source === 'qs' && login.scan ? '抖音或汽水音乐' : login?.label
    const state = login && {
      starting: '请稍候…', waiting: `打开手机上的${app}，扫描二维码`, scanned: '已扫码，请在手机上确认登录',
      expired: '二维码已失效，请重新获取', failed: login.message,
    }[login.stage]
    // QQ Music takes a code of its own app or one of WeChat.
    const ways = login?.scan && login.source === 'tx' ? `<div class="seg" aria-label="登录方式">${[['QQ 音乐', false], ['微信', true]].map(([name, wechat]) =>
      `<button class="${wechat === !!login.wechat ? 'on' : ''}" aria-pressed="${wechat === !!login.wechat}" data-cmd="${html(JSON.stringify(act('scan', { source: 'tx', wechat })))}">${name}</button>`).join('')}</div>` : ''
    const card = login ? `<div class="set-card p-login">
      <div class="p-code">${login.image && ['waiting', 'scanned'].includes(login.stage) ? `<img alt="登录二维码" src="${html(login.image)}">` : `<span>${{ starting: login.scan ? '正在获取二维码' : '正在验证', expired: '二维码已失效' }[login.stage] || '登录未完成'}</span>`}</div>
      <div><strong>${html(login.scan ? `用${app}扫码登录` : `登录${app}`)}</strong><p class="p-note">${html(state)}</p>${ways}
      <div class="p-actions">${login.scan ? button('换个二维码', act('scan', { source: login.source, wechat: login.wechat })) : ''}${button('取消', act('cancel'))}</div></div></div>` : ''
    const add = `<div class="set-card"><strong>${data.accounts.length ? '添加账号' : '登录你常用的音乐平台'}</strong>
      <div class="p-actions">${ACCOUNT_PLATFORMS.map(([id, name]) => button(name, act('scan', { source: id }))).join('')}</div>
      <details><summary class="p-note">粘贴 Cookie 登录</summary><div class="p-actions" style="margin-top:8px">
        <select id="cookie-source" class="p-input" aria-label="平台">${ACCOUNT_PLATFORMS.map(([id, name]) => `<option value="${id}">${name}</option>`).join('')}</select>
        <input id="cookie-text" class="p-input" type="password" autocomplete="off" placeholder="名称=值; 名称=值" style="flex:1">
        <button class="btn" onclick="pasteCookie()">登录</button></div></details></div>`
    const a = data.accounts.find(x => x.id === data.selected) || data.accounts[0]
    // Signing in stays at the top, however many accounts and playlists follow.
    const top = heading('平台音乐', '自己的歌单和每日推荐') + add + card
    if (!a) return top
    const chips = data.accounts.map(x => button(`${x.nickname} · ${x.label}`, act('select', { id: x.id }), { cls: x.id === a.id ? 'btn-accent' : '' })).join('')
    const status = a.loading ? '正在读取歌单…' : a.error || `${a.playlists.length} 个歌单`
    return top +
      `<div class="set-card"><div class="set-row"><div class="p-actions">${chips}</div><div class="p-actions">
        ${a.daily ? button('每日推荐', act('daily', { id: a.id }), { cls: 'btn-accent', page: 'library' }) : ''}
        ${button('刷新', act('refresh', { id: a.id }))}${button('退出登录', act('logout', { id: a.id }), { ask: `退出账号「${a.nickname}」？本机保存的登录状态会删除。` })}</div></div>
        <span class="p-note">${html(status)}</span></div>
      <div class="p-tiles">${a.playlists.map((l, i) => tile(l.cover, i, l.name, `${l.count} 首`, act('open', { id: a.id, playlist: l.id }))).join('')}</div>`
  },
  effects(s) {
    const fx = s.effects
    const vst = (op, args = {}) => ({ cmd: 'vst3', action: { op, ...args } })
    const tabs = `<div class="plaza-bar"><div class="seg" aria-label="分类"><button class="${effectsVst ? '' : 'on'}" onclick="effectsVst=false;render()">内置音效</button><button class="${effectsVst ? 'on' : ''}" onclick="effectsVst=true;render()">VST3 效果链</button></div></div>`
    if (!effectsVst) return heading('音效', '', button('恢复原声', { cmd: 'sound', action: { op: 'reset' } })) + tabs + soundCards(s.sound)
    if (!fx.enabled) return heading('音效', '') + tabs + disabled('VST3 效果器机架', 'dsp.vst3-bridge')
    const state = fx.error || (!fx.supported ? '当前引擎不经过效果链，请切换到 Rust 原生引擎'
      : fx.loading ? '正在加载效果链…' : fx.active ? `运行中，延迟 ${fx.latency_ms.toFixed(1)} ms` : '播放歌曲后自动加载')
    const chain = fx.slots.map((x, i) => `<div class="p-row">
      <div class="p-main"><strong>${html(x.name)}</strong><small>${html(x.vendor)}</small></div>
      ${x.enabled && atHome() ? button('打开界面', vst('editor', { id: x.id, open: true })) : ''}${button(x.enabled ? '旁通' : '启用', vst('enable', { id: x.id, enabled: !x.enabled }))}
      ${button('上移', vst('move', { id: x.id, delta: -1 }), { off: i === 0 })}
      ${button('下移', vst('move', { id: x.id, delta: 1 }), { off: i === fx.slots.length - 1 })}
      ${button('移除', vst('remove', { id: x.id }))}</div>`).join('')
    const bad = fx.plugins.filter(x => x.error)
    return heading('音效', '', `<button class="btn" onclick="choosePath('选择包含 VST3 插件的文件夹').then(p=>p&&sendCmd({cmd:'vst3',action:{op:'add-folder',path:p[0]}}))">添加文件夹…</button>` + button(fx.scanning ? '扫描中…' : '扫描插件', vst('scan'), { cls: 'btn-accent', off: !!fx.scanning })) + tabs +
      `<div class="set-card"><div><strong>效果链</strong> <span class="p-note">${html(state)}</span></div>${chain || '<span class="p-note">从下方列表添加效果器</span>'}</div>
      <div class="set-card" style="position:relative">${fx.plugins.some(x => !x.error) ? `<input class="search-input vst-find" type="search" placeholder="搜索名称、缩写、厂商或类型" aria-label="搜索插件" autocomplete="off" spellcheck="false" value="${html(vstText)}" oninput="findVst(this.value)">` : ''}<div id="vstList">${vstList(fx)}</div></div>`
      + (bad.length ? `<div class="set-card"><details><summary class="p-note">${bad.length} 个插件无法加载</summary>${bad.map(x => `<div class="p-row"><div class="p-main"><strong>${html(x.name)}</strong><small>${html(x.error)}</small></div></div>`).join('')}<div class="p-actions" style="margin-top:8px">${button('重新检查全部插件', vst('scan', { full: true }), { off: !!fx.scanning })}</div></details></div>` : '')
      + group('设置', [row('缓冲', `<select class="tb-select" onchange="sendCmd({cmd:'vst3',action:{op:'buffer',frames:+this.value}})">${fx.buffer_options.map(n => `<option ${n === fx.buffer ? 'selected' : ''}>${n}</option>`).join('')}</select>`, '声音断续时调大，调大后效果器反应会慢一点'),
        ...fx.folders.map(path => row(path, button('移除', vst('remove-folder', { path })), '另外添加的文件夹'))])
  },
  recognize(s) {
    const r = s.recognition
    if (!r.enabled) return heading('听歌识曲', '') + disabled('听歌识曲插件', 'integration.recognizer')
    const act = (op, args = {}) => ({ cmd: 'recognize', action: { op, ...args } })
    const busy = r.stage === 'listening' || r.stage === 'identifying'
    const title = {
      idle: '播放歌曲后开始', listening: `正在聆听… ${Math.round(r.progress * r.seconds)} / ${r.seconds} 秒`, identifying: '正在比对曲库…', matched: '识别完成',
      uncertain: '可能是这首歌，请核对候选', 'not-found': '没有找到匹配的歌曲', failed: r.message,
    }[r.stage]
    const row = (m, kind) => `<div class="p-row">
      <div class="p-main"><strong>${html(m.title)}</strong><small>${html([m.artist, m.album, m.provider_label].filter(Boolean).join(' · '))}${m.uncertain && kind !== 'candidate' ? ' · 待确认' : ''}</small></div>
      ${button('搜索', act('search', { id: m.id }), { cls: 'btn-accent', page: 'search' })}
      ${kind === 'candidate' ? button('就是这首', act('confirm', { id: m.id })) : ''}
      ${kind === 'history' ? button('删除', act('forget', { id: m.id })) : ''}</div>`
    const section = (name, list, kind, right = '') => list.length
      ? `<div class="set-card"><div class="set-row"><strong>${name}</strong>${right}</div>${list.map(m => row(m, kind)).join('')}</div>` : ''
    return heading('听歌识曲', '声音由运行本程序的设备采集', `<button class="btn ${r.acr_enabled ? 'btn-accent' : ''}" onclick="acrSettings()">ACRCloud 设置</button>`) +
      `<div class="set-card p-hero"><strong>${html(title)}</strong><div class="p-actions">${busy ? button('停止', act('stop'))
        : (onPhone() ? '' : button('识别电脑声音', act('start', { mic: false }), { cls: 'btn-accent' })) + button('使用麦克风', act('start', { mic: true }), { cls: onPhone() ? 'btn-accent' : '' })}</div></div>` +
      section('识别结果', r.result ? [r.result] : [], 'result') + section('其他候选', r.alternatives, 'candidate') +
      section('识别历史', r.history, 'history', button('清空历史', act('clear-history')))
  },
}

document.addEventListener('click', async event => {
  const target = event.target.closest('[data-cmd]')
  if (!target || target.disabled || target.dataset.id && onlyAimed(event, target.dataset.id)) return
  if (target.dataset.ask && !await sure(target.dataset.ask)) return
  const result = await sendCmd(JSON.parse(target.dataset.cmd))
  if (result.ok && target.dataset.pageAfter) {
    if (target.dataset.pageAfter === 'search') {
      lastQuery = snap.last_search_query
      searchSrc = snap.last_search_source
      searchLists = snap.search_lists_mode
    }
    setPage(target.dataset.pageAfter)
  }
})

// Sound from this page. The player decides what plays and where, the page follows and reports back.
const here = { on: localStorage.getItem('lx-sound-here') !== 'off', sound: 0, intent: 0, jump: 0, told: 0, blocked: false, waited: 0, retry: false, titled: '', handoff: null }
const speaker = document.getElementById('webAudio')
function tell(more = {}) {
  if (!here.sound) return
  here.told = performance.now()
  const report = { sound: here.sound, intent: here.intent, jump: here.jump, position: speaker.currentTime || 0, duration: Number.isFinite(speaker.duration) ? speaker.duration : 0, sounding: !speaker.paused && !speaker.seeking && speaker.readyState > 2, ...more }
  return fetch('/api/heard', { method: 'POST', body: JSON.stringify(report), keepalive: true }).catch(() => {})
}
/** The next song is known a moment after this one ended. */
async function chase(sound) {
  for (let i = 0; i < 80 && here.sound === sound; i++) {
    await new Promise(done => setTimeout(done, i < 20 ? 100 : 400))
    await load().catch(() => {})
  }
}
function playHere() {
  const p = snap.playback, b = p.browser
  webOut = !!b && here.on
  // The element can fall silent before the player thread's paused snapshot
  // arrives. A render of the previous snapshot must not restart the old song.
  const h = here.handoff
  // A later play of the same stream is an explicit resume even when the
  // intermediate pause was coalesced by the browser's snapshot requests.
  if (h && webOut && p.playing && h.sound === b.sound && !(b.intent > h.intent) && (!h.cancelledAt || h.cancelledAt === p)) return
  here.handoff = null
  here.intent = b?.intent || 0
  if (!webOut || !b.sound) {
    if (here.sound) {
      here.sound = 0
      speaker.pause()
      speaker.removeAttribute('src')
      speaker.load()
    }
    return
  }
  const at = p.position_ms / 1000
  // A seek made the old failure obsolete. A failed media element cannot
  // seek or report a new failure until it gets a fresh source.
  if (here.sound === b.sound && here.jump !== b.jump && speaker.error) here.retry = true
  if (here.sound !== b.sound || here.retry && p.playing) {
    here.retry = false
    here.waited = 0
    here.sound = b.sound
    here.jump = b.jump
    speaker.src = '/api/audio?sound=' + b.sound
    if (at > 0.3) speaker.currentTime = at
  } else if (here.jump !== b.jump && !here.retry) {
    here.jump = b.jump
    speaker.currentTime = at
  }
  speaker.volume = p.muted ? 0 : p.volume / 100
  if (speaker.playbackRate !== p.speed_percent / 100) speaker.defaultPlaybackRate = speaker.playbackRate = p.speed_percent / 100
  if (p.playing && speaker.paused && !speaker.ended && !here.blocked) {
    speaker.play().catch(e => {
      if (e.name !== 'NotAllowedError') return
      // Browsers stay silent until somebody touched the page.
      here.blocked = true
      render()
    })
  } else if (!p.playing && !speaker.paused) {
    speaker.pause()
    tell()
  }
  onLockScreen(p)
}
speaker.addEventListener('timeupdate', () => { if (performance.now() - here.told > 1000) tell() })
speaker.addEventListener('playing', () => { here.blocked = false; tell() })
speaker.addEventListener('waiting', () => tell({ sounding: false }))
speaker.addEventListener('seeked', () => tell())
speaker.addEventListener('ended', async () => {
  const sound = here.sound, p = snap.playback
  if (!speaker.ended || !here.on || !sound || sound !== p.browser?.sound) return
  if (!p.playing || here.handoff?.sound === sound) { here.retry = true; return }
  await tell({ ended: true, sounding: false })
  chase(sound)
})
speaker.addEventListener('error', async () => {
  if (!speaker.error || !speaker.getAttribute('src') || !here.on || !here.sound || here.sound !== snap.playback.browser?.sound) return
  // Preloading can fail after a pause. Do not resume music or advance the queue
  // while another player has the sound. Retry on the next explicit play.
  if (!snap.playback.playing || here.handoff?.sound === here.sound) { here.retry = true; return }
  const sound = here.sound
  // Aborted and dropped transfers are asked for again, the others are formats it does not know.
  if (speaker.error.code === 2 && here.waited++ < 3) { const at = speaker.currentTime; speaker.load(); speaker.currentTime = at; speaker.play().catch(() => {}); return }
  here.waited = 0
  await tell({ failed: true, sounding: false })
  chase(sound)
})
// Headphones were pulled out, a call came in: stay stopped until somebody wants to go on.
speaker.addEventListener('pause', () => {
  // Another song or a broken one stops the element as well.
  if (!speaker.paused || speaker.ended || speaker.error || speaker.readyState < 2 || !here.sound || here.handoff?.sound === here.sound || !snap.playback.playing) return
  snap.playback.playing = false
  sendCmd({ cmd: 'toggle-play' })
})
for (const kind of ['pointerdown', 'keydown']) document.addEventListener(kind, () => { if (here.blocked) { here.blocked = false; playHere(); render() } }, true)
addEventListener('pagehide', () => {
  if (here.sound && !speaker.paused) navigator.sendBeacon('/api/heard', JSON.stringify({ sound: here.sound, intent: here.intent, jump: here.jump, position: speaker.currentTime, sounding: false }))
})
function onLockScreen(p) {
  const session = navigator.mediaSession, t = p.current_track
  if (!session || !t) return
  session.playbackState = p.playing ? 'playing' : 'paused'
  if (here.titled === t.id) return
  here.titled = t.id
  const cover = /^https?:/.test(t.cover) ? t.cover.replace(/^http:/, 'https:') : new URL('/api/cover?song=' + encodeURIComponent(t.id), location.href).href
  session.metadata = new MediaMetadata({ title: t.title, artist: t.artist, album: t.album || '', artwork: [{ src: cover, sizes: '512x512' }] })
  const on = (name, act) => { try { session.setActionHandler(name, act) } catch { /* not known here */ } }
  on('play', () => { if (!snap.playback.playing) sendCmd({ cmd: 'toggle-play' }) })
  on('pause', () => { if (snap.playback.playing) sendCmd({ cmd: 'toggle-play' }) })
  on('previoustrack', () => sendCmd({ cmd: 'prev-track' }))
  on('nexttrack', () => sendCmd({ cmd: 'next-track' }))
  on('seekto', e => sendCmd({ cmd: 'seek', position_sec: Math.round(e.seekTime) }))
}
// The first entry is the system default. As in the Windows bar, one physical output needs no selector.
const showSoundPlace = () => desk.on || !!snap.playback.browser || snap.audio_devices.length > 2
const soundPlace = () => {
  const p = snap.playback, now = !p.browser ? 'host' : here.on ? 'here' : 'other'
  if (!showSoundPlace()) return ''
  const items = [['here', here.blocked && now === 'here' ? '点一下开始播放' : '在这台设备播放'], ['other', '仅遥控（此处静音）']]
  if (p.host_sound || now === 'host') items.unshift(['host', onPhone() ? '手机出声' : '电脑出声'])
  return iconSelect(line('<path d="M5 16.500H4A1.500 1.500 0 0 1 2.500 15V6A1.500 1.500 0 0 1 4 4.500h16A1.500 1.500 0 0 1 21.500 6v9a1.500 1.500 0 0 1-1.500 1.500h-1"/><path d="m12 14 5 6H7z"/>'), `<select class="tb-select" title="声音从哪台设备放出来" onchange="placeSound(this.value)">${items.map(([id, name]) => `<option value="${id}" ${id === now ? 'selected' : ''}>${name}</option>`).join('')}</select>`, now !== 'host')
}
async function placeSound(place) {
  document.activeElement?.blur()
  if (place !== 'host') {
    here.on = place === 'here'
    localStorage.setItem('lx-sound-here', here.on ? 'on' : 'off')
  }
  const engine = place === 'host' ? 'audio.rust-native' : 'audio.web-stream'
  if ((place === 'host') === !!snap.playback.browser) await sendCmd({ cmd: 'activate-plugin', plugin_id: engine })
  playHere()
  render()
}

// Phones.
const narrow = matchMedia('(max-width: 760px)')
let phoneWords = false
const openNav = on => document.getElementById('shellRoot').classList.toggle('nav-open', on)
const TAB_ICONS = {
  home: '<path d="M4 11 12 4l8 7v8.500a1 1 0 0 1-1 1h-4.500v-6h-5v6H5a1 1 0 0 1-1-1z"/>',
  discover: '<circle cx="12" cy="12" r="8.500"/><path d="m15.500 8.500-2 5-5 2 2-5z"/>',
  library: '<path d="M9 18V5l11-2v13"/><circle cx="6.500" cy="18" r="2.500"/><circle cx="17.500" cy="16" r="2.500"/>',
  search: '<circle cx="11" cy="11" r="6.500"/><path d="m16 16 4.500 4.500"/>',
  more: '<path d="M4 7h16M4 12h16M4 17h16"/>',
}
/** The player has its own ground under every theme, dark or in the colour of the user: the clock and the signs of
    the phone have to stand out from that one. */
let barsNow
function phoneBars() {
  const own = lyricSeen(snap.layout), bars = page !== 'lyrics' ? 'theme' : own && isLight(own) ? 'light' : 'dark'
  if (!inApp || !onPhone() || bars === barsNow) return
  barsNow = bars
  fetch('/api/window?do=bars-' + bars, { method: 'POST' }).catch(() => {})
}
/** Whoever reads along does not touch the screen. The app keeps it on, elsewhere the browser does where it can. Null: nothing
 * was said yet. The app may still remember what the page before this one wanted, so it is always told once. */
let brightNow = null, brightSaid = Promise.resolve(), brightLock = null, brightTurn = 0
function keepBright() {
  const on = page === 'lyrics' && !!snap?.options.lyric_awake && snap.playback.playing && !document.hidden
  if (on === brightNow) return
  if (inApp && onPhone()) {
    brightNow = on
    // One after the other, so that the last one counts.
    brightSaid = brightSaid.then(() => phoneDoes(on ? 'bright-on' : 'bright-off')).catch(() => {})
    return
  }
  brightNow = on
  if (!navigator.wakeLock) return
  const turn = ++brightTurn
  brightLock?.release().catch(() => {}); brightLock = null
  // A lock that comes when it is not wanted any more goes back at once. The browser itself takes it back with a hidden page.
  // It also takes it back when the battery is low: then the next change asks again.
  if (on) navigator.wakeLock.request('screen').then(lock => {
    if (turn !== brightTurn) return lock.release()
    brightLock = lock
    lock.onrelease = () => { if (brightLock === lock) brightLock = brightNow = null }
  }).catch(() => {})
}
document.addEventListener('visibilitychange', () => { if (snap) keepBright() })
/** Tabs, and whether the player fills the screen. */
function phoneParts() {
  restMotion(); fullDraw(); queueMicrotask(paintRanges)
  document.getElementById('shellRoot').classList.toggle('playing-page', page === 'lyrics')
  phoneBars()
  const tabs = document.getElementById('tabs')
  const now = { songlist: 'discover', charts: 'discover', shelf: 'library', lyrics: prevPage === 'shelf' ? 'library' : prevPage }[page] || page
  if (tabs.dataset.now === now) return
  tabs.dataset.now = now
  const items = [['home', '主页'], ['discover', '发现'], ['library', '我的曲库'], ['search', '搜索'], ['more', '更多']]
  tabs.innerHTML = items.map(([id, name]) => `<button class="${id === now ? 'on' : ''}" onclick="${id === 'more' ? 'openNav(true)' : `goTo('${id}')`}"><svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${TAB_ICONS[id]}</svg>${name}</button>`).join('')
}
/** The search box is part of the search page there. */
function phoneSearch() {
  const box = document.querySelector('.search-wrap')
  const place = compact() && page === 'search' ? document.getElementById('phoneTop') : document.querySelector('.sidebar')
  if (box.parentElement === place && place.firstElementChild === box) return
  const focused = document.activeElement === document.getElementById('globalSearch')
  place.prepend(box)
  if (focused) document.getElementById('globalSearch').focus()
}
narrow.addEventListener('change', () => { if (snap) { openNav(false); phoneSearch(); render() } })
const NOW_ICONS = {
  prev: '<svg width="34" height="34" viewBox="0 0 24 24" fill="currentColor"><path d="M11.500 6.200v11.600L3.500 12zM20.500 6.200v11.600L12.500 12z"/></svg>',
  next: '<svg width="34" height="34" viewBox="0 0 24 24" fill="currentColor"><path d="M3.500 6.200v11.600l8-5.800zM12.500 6.200v11.600l8-5.800z"/></svg>',
  play: '<svg width="46" height="46" viewBox="0 0 24 24" fill="currentColor"><path d="M7.500 4.800v14.400L19.500 12z"/></svg>',
  pause: '<svg width="46" height="46" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="5" width="4.200" height="14" rx="1.200"/><rect x="13.800" y="5" width="4.200" height="14" rx="1.200"/></svg>',
  words: '<svg width="25" height="25" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.800" stroke-linecap="round" stroke-linejoin="round"><path d="M5 4.500h14a1.500 1.500 0 0 1 1.500 1.500v9.500A1.500 1.500 0 0 1 19 17h-6l-4 3.500V17H5a1.500 1.500 0 0 1-1.500-1.500V6A1.500 1.500 0 0 1 5 4.500zM8 9h8M8 12.500h5"/></svg>',
  heart: '<svg width="25" height="25" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.800" stroke-linejoin="round"><path d="M12 20S4 15.200 4 9.500A4.400 4.400 0 0 1 12 7a4.400 4.400 0 0 1 8 2.500C20 15.200 12 20 12 20z"/></svg>',
}
/** What is left of the song, or how long it is. A press changes that. */
const timeLeft = () => { const name = snap.options.lyric_length ? '显示剩余时间' : '显示歌曲总时长'; return `<span role="button" tabindex="0" title="${name}" aria-label="${name}" onkeydown="if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); event.stopPropagation(); this.click() }" data-cmd="${html(JSON.stringify(options({ lyric_length: !snap.options.lyric_length })))}"></span>` }
/** Under the cover where there is room: what one wants while looking at it. The whole screen has a bar of its own. */
const deckKeys = p => {
  const t = p.current_track, key = (name, icon, act, cls = '') => `<button class="${cls}" title="${name}" aria-label="${name}" ${t ? `onclick="${act}"` : 'disabled'}>${icon}</button>`
  return `<div class="now deck"><input type="range" min="0" max="1000" value="0" aria-label="播放进度" onchange="nowSeek(this.value/1000*snap.playback.duration_sec*1000);this.blur()">
    <div class="now-time"><span></span><em>${p.loading ? '正在加载…' : html(p.quality || '')}</em>${timeLeft()}</div>
    <div class="now-keys">${key(t?.liked ? '取消喜欢' : '喜欢', t?.liked ? NOW_ICONS.heart.replace('fill="none"', 'fill="currentColor"') : NOW_ICONS.heart, 'likeNow()', t?.liked ? 'on' : 'dim')}${key('上一首', NOW_ICONS.prev, "sendCmd({cmd:'prev-track'})")}${key(p.playing ? '暂停' : '播放', p.playing ? NOW_ICONS.pause : NOW_ICONS.play, 'togglePlayWebAware()', 'main')}${key('下一首', NOW_ICONS.next, "sendCmd({cmd:'next-track'})")}${key('添加到歌单', ICONS.add, 'collect()', 'dim')}</div></div>`
}
const modeKey = (size = 16) => { const p = snap.playback, name = snap.playback_modes[p.active_mode_idx] || '播放模式'; return `title="${html(name)}，点一下换下一种，右键列出全部" aria-label="播放模式：${html(name)}" onclick="nextMode()" oncontextmenu="event.preventDefault();fullModes()">${(MODE_ICONS[p.active_mode_idx] || MODE_ICONS[1])(size)}` }
const nowKeys = p => {
  const t = p.current_track, id = t && html(JSON.stringify(t.id))
  return `<div class="now"><input type="range" min="0" max="1000" value="0" aria-label="播放进度" onchange="nowSeek(this.value/1000*snap.playback.duration_sec*1000);this.blur()">
    <div class="now-time"><span></span><em>${p.loading ? '正在加载…' : html(p.quality || '')}</em>${timeLeft()}</div>
    <div class="now-keys"><button class="${phoneWords ? 'on' : 'dim'}" aria-label="歌词" onclick="phoneWords=!phoneWords;lyricShown=-1;render()">${NOW_ICONS.words}</button><button aria-label="上一首" onclick="sendCmd({cmd:'prev-track'})">${NOW_ICONS.prev}</button>
      <button aria-label="${p.playing ? '暂停' : '播放'}" onclick="togglePlayWebAware()">${p.playing ? NOW_ICONS.pause : NOW_ICONS.play}</button><button aria-label="下一首" onclick="sendCmd({cmd:'next-track'})">${NOW_ICONS.next}</button>
      <button class="${t?.liked ? 'on' : 'dim'}" aria-label="${t?.liked ? '取消喜欢' : '喜欢'}" ${t ? 'onclick="likeNow()"' : ''}>${t?.liked ? NOW_ICONS.heart.replace('fill="none"', 'fill="currentColor"') : NOW_ICONS.heart}</button></div>
    <div class="now-more"><button class="tb-icon ${[2, 3].includes(p.active_mode_idx) ? 'on' : ''}" ${modeKey(24)}</button>${choose(p.preferred_quality || '320k', LEVELS, { cmd: 'set-preferred-quality' }, 'quality').replace('<select', '<select aria-label="音质"')}${soundPlace()}<button class="now-list" aria-label="添加到歌单" ${t ? 'onclick="collect()"' : 'disabled'}>${ICONS.add}</button><button class="now-list" aria-label="播放列表" onclick="showQueue(true)">${LIST_ICON.replace('width="16" height="16"', 'width="24" height="24"')}</button></div></div>`
}
// Where the bar was put, until the player tells that it is there.
let nowHeld = null
function nowSeek(ms) {
  ms = Math.round(ms); nowHeld = { ms, till: performance.now() + 900 }
  sendCmd({ cmd: 'seek-ms', position_ms: ms }); nowFrame()
}
/** Moves with the song without drawing the page again. */
function nowFrame() {
  const bar = document.querySelector('.now input')
  if (!bar) return
  const p = snap.playback, end = p.duration_sec * 1000, heard = Math.min(end || Infinity, Math.max(0, lyricTime() - (p.lyric_offset_ms || 0)))
  if (nowHeld && performance.now() > nowHeld.till) nowHeld = null
  const at = nowHeld?.ms ?? heard
  const held = document.activeElement === bar || fingerOn === bar, value = held ? +bar.value : end ? Math.round(at / end * 1000) : 0
  const shown = held && end ? value / 1000 * end : at, clock = ms => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, '0')}`
  const left = clock(shown), right = !end ? '' : snap.options.lyric_length ? clock(end) : '-' + clock(end - shown), now = [value, left, right].join()
  // Called for every picture: what looks the same is left alone.
  if (bar.now === now) return
  bar.now = now
  if (!held) bar.value = value
  bar.style.setProperty('--at', value / 10 + '%')
  const texts = document.querySelectorAll('.now-time span')
  if (texts[0].textContent !== left) texts[0].textContent = left
  if (texts[1].textContent !== right) texts[1].textContent = right
}
