// Newer pages of the web shell. Every value from the snapshot goes through `html`.
// Buttons carry their command in `data-cmd`; one listener sends it.
const svg = body => `<svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="var(--accent)" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`
const NAV_ICONS = {
  home: svg('<path d="M3 11.5 12 4l9 7.5M5.5 10v9.5h13V10"/>'),
  songlist: svg('<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.5"/>'),
  charts: svg('<path d="M5 20v-7M12 20V4M19 20v-11"/>'),
  library: svg('<path d="M9 18V6l11-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/>'),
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
const tile = (cover, i, name, note, cmd, after = 'library', third = '') => `<div class="p-tile" data-cmd="${html(JSON.stringify(cmd))}" data-page-after="${after}">
  <div class="p-cover" style="${coverStyle(cover, i)}">${cmd.cmd === 'open-songlist' ? playOver(cmd) : ''}</div><strong>${html(name)}</strong><small>${html(note)}</small>${third ? `<small>${html(third)}</small>` : ''}</div>`
const heading = (title, note, right = '') =>
  `<div class="page-h1"><span>${html(title)} <span class="p-note">${html(note)}</span></span><span class="p-actions">${right}</span></div>`
const disabled = (name, id) =>
  `<div class="set-card"><div class="set-row"><span>${html(name)}已停用</span>${button('启用插件', { cmd: 'toggle-plugin', plugin_id: id }, { cls: 'btn-accent' })}</div></div>`

// Covers of songs and playlists; `i` picks the colours shown without one.
const coverStyle = (url, i) => {
  const picture = /^https?:\/\//.test(url || '') ? `center/cover url("${html(encodeURI(url.replace(/^http:/, 'https:')))}"), ` : ''
  return `background:${picture}${GRADS[i % GRADS.length]}`.replaceAll('"', '&quot;')
}

// The first page: what was played last, one chart of every platform, and the list on screen.
const DISCS = ['#ef6578', '#6cbcff', '#ffa955', '#b599ff']
const chartCard = (c, i) => {
  const cmd = { cmd: 'open-chart', source: c.source, name: c.name, chart_id: c.id }
  return `<div class="chart-card" style="background:${GRADS[i % GRADS.length]};--disc:${DISCS[i % 4]}" data-cmd="${html(JSON.stringify(cmd))}" data-page-after="library"><small>${html(PLATFORM_NAMES[c.source] || '')}</small><strong>${html(c.name)}</strong>${playOver(cmd)}</div>`
}
const section = (name, more = '') => `<div class="sec-row"><div class="sec-h2">${html(name)}</div>${more}</div>`
// The library: the lists every player has, then kept ones and own ones.
const LIST_ICONS = {
  'native:favorites': `<path fill="currentColor" stroke="none" d="${HEART.match(/d="([^"]+)/)[1]}"/>`,
  'native:history': '<circle cx="12" cy="12" r="8.500"/><path d="M12 7v5.200l3.400 2"/>',
  'native:default': '<path d="M4.500 14v-2a7.500 7.500 0 0 1 15 0v2"/><rect x="3.500" y="13.500" width="4" height="6" rx="1.500"/><rect x="16.500" y="13.500" width="4" height="6" rx="1.500"/>',
  'native:queue': '<path d="M4 6.500h16M4 12h9M4 17.500h9M18 12v8M14 16h8"/>',
}
const LIST_COLORS = { 'native:favorites': 'linear-gradient(135deg,#ff5f7a,#f0325a)', 'native:history': 'linear-gradient(135deg,#4a8bff,#2a5fe0)', 'native:default': 'linear-gradient(135deg,#9a6bff,#6a3fe0)', 'native:queue': 'linear-gradient(135deg,#ffab4a,#f0762a)' }
const listIcon = (l, size) => LIST_ICONS[l.id] && `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${LIST_ICONS[l.id]}</svg>`
const NOTE = '<svg class="blank" width="40" height="40" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 17.500V6l10-2v11.500"/><circle cx="6.500" cy="17.500" r="2.500"/><circle cx="16.500" cy="15.500" r="2.500"/></svg>'
const openList = l => ({ cmd: 'open-playlist', playlist_id: l.id })
const playList = l => l.count ? `<button class="play-over" title="播放全部" aria-label="播放全部" data-cmd="${html(JSON.stringify(listsCmd('play', { list_id: l.id })))}"><svg width="17" height="17" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg></button>` : ''
const listMenuAt = l => l.id.startsWith('native:') ? ` oncontextmenu="event.preventDefault();listMenu(${html(JSON.stringify(l.id))})"` : ''
const shelfHtml = s => {
  const base = s.playlists.filter(l => !l.removable), kept = s.playlists.filter(l => l.removable && l.platform), own = s.playlists.filter(l => l.removable && !l.platform)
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
const goTo = id => setPage(id === 'library' ? 'shelf' : id)
const homeHtml = s => {
  const bare = !s.sources.scripts.length && s.charts.length
  return `<div class="page-h1"><span>主页</span><button class="btn" style="font-weight:400" onclick="addMusic()">添加音乐</button></div>`
    + (bare ? `<div class="set-card" style="margin-bottom:20px"><div class="set-row"><span>还没有音源<small class="p-note" style="display:block">导入自定义音源（.js）后，就能播放各平台的歌曲</small></span><button class="btn btn-accent" onclick="openOnlineModal()">导入音源</button></div></div>` : '')
    + `<div class="zone home-zone" data-zone="home">${s.layout.slots.home.map(id => [id, HOME[id](s) || (desk.on ? section(PART_NAMES[id]) + '<p class="p-note">有内容时显示在这里</p>' : '')])
      .filter(x => x[1]).map(([id, body]) => `<section class="part home-part" data-part="${id}">${body}</section>`).join('')}</div>`
}
const HOME = {
  recent: s => s.recent.length ? section('最近播放', `<button class="link-btn" data-cmd="${html(JSON.stringify({ cmd: 'open-playlist', playlist_id: 'native:history' }))}" data-page-after="library">查看全部 ›</button>`)
    + `<div class="p-tiles one-row">${s.recent.map((t, i) => tile(t.cover, i + 1, t.title, t.artist, listsCmd('play', { list_id: 'native:history', track_id: t.id }), '')).join('')}</div>` : '',
  charts: s => {
    const first = s.charts.filter((c, i) => s.charts.findIndex(o => o.source === c.source) === i)
    return first.length ? section('排行榜', `<button class="link-btn" onclick="setPage('charts')">全部 ${s.charts.length} 个 ›</button>`) + `<div class="chart-grid one-row">${first.map(chartCard).join('')}</div>` : ''
  },
  songs: s => section(s.active_playlist_title, `<span class="p-actions">${playAll(s.tracks.length)}</span>`) + trackRowsHtml(desk.on ? s.tracks.slice(0, 5) : s.tracks),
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
  if (m.id === MPV && snap.mpv.note) return [snap.mpv.note, snap.mpv.failed]
  if (rec.active && m.group === 'audio-engine' && snap.playback.engine_note) return [snap.playback.engine_note, true]
  if (own && !m.config?.script_file) return ['没有脚本，启用后不起作用', true]
  if (own && !script) return ['脚本插件 · 未启用', false]
  if (own) return script.state === 'failed' ? ['已停止：' + script.error, true] : [script.log.at(-1) || '正在运行', false]
  return [`${{ 'native-builtin': '内置原生', 'declarative-file': '配置文件', 'sandboxed-script': '沙箱脚本' }[m.runtime] || '独立进程'} · v${m.version}`, false]
}
const MPV = 'audio.mpv-adapter'
const mpvCmd = (op, more = {}) => sendCmd({ cmd: 'mpv', action: { op, ...more } })
const askMpv = () => question(`<strong>没有找到 MPV，要现在安装吗？</strong><p class="p-note">${html(snap.mpv.offer)}</p>${ends('下载安装')}`, () => true)
// The card with what is being downloaded, on every page.
let jobsSmall = false, jobsRun = false
function drawJobs(jobs = []) {
  const box = document.getElementById('jobs'), all = jobs.filter(j => j.id !== 'songs' || page !== 'downloads'), small = jobsSmall && all[0]?.state === 'running'
  jobsRun = jobs.some(j => j.state !== 'failed')
  const shape = JSON.stringify([small, ...all.map(j => [j.id, j.state])])
  if (box.dataset.shape !== shape) {
    box.dataset.shape = shape
    const fold = title => `<button class="icon-mini" title="${title}" onclick="jobsSmall=!jobsSmall;drawJobs(snap.jobs)">▾</button>`
    const ends = j => j.state === 'failed' ? `<button class="btn" onclick="mpvCmd('stop')">关闭</button><button class="btn btn-accent" onclick="mpvCmd('install',{then_use:true})">重试</button>`
      : j.id === 'mpv' ? `<button class="btn" onclick="mpvCmd('stop')">取消</button>` : `<button class="btn" onclick="setPage('downloads')">查看</button>`
    box.innerHTML = small ? '<button class="job-small" title="显示下载进度" onclick="jobsSmall=false;drawJobs(snap.jobs)"></button>' : all.map((j, i) => `<div class="job ${j.state}" role="status">
      <div class="job-head"><strong></strong>${j.state === 'running' ? '<b></b>' + (i ? '' : fold('收起')) : ''}</div>
      ${j.state === 'running' ? '<div class="job-bar"><i></i></div>' : ''}${j.state === 'done' ? '' : `<div class="job-foot"><span></span>${ends(j)}</div>`}</div>`).join('')
  }
  const put = (e, text) => { if (e && e.dataset.now !== text) { e.dataset.now = text; e.innerHTML = html(text) } }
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
/** Changes the engine. Without an MPV it is offered first, and the engine changes when it is there. */
async function useEngine(id, box) {
  const old = snap.plugins.find(p => p.manifest.group === 'audio-engine' && p.active)?.manifest.id
  if (id !== MPV || snap.mpv.found) return sendCmd({ cmd: 'activate-plugin', plugin_id: id })
  if (box) { box.value = old; box.blur() }
  if (snap.mpv.installing) return toast(snap.mpv.note)
  // It may be there by now.
  await load()
  if (snap.mpv.found) return sendCmd({ cmd: 'activate-plugin', plugin_id: id })
  if (!snap.mpv.megabytes) return showText('没有找到 MPV', snap.mpv.offer)
  if (await askMpv()) await mpvCmd('install', { then_use: true })
}
const mpvRow = m => m.found ? '' : m.installing ? row('MPV', `<progress max="100" value="${m.percent}"></progress><button class="btn" onclick="mpvCmd('stop')">取消</button>`, m.note)
  : row('MPV', m.megabytes ? `<button class="btn" onclick="useEngine(MPV)">${m.failed ? '重试' : '下载安装…'}</button>` : '', m.note || (m.megabytes ? '另一个播放引擎，能独占输出设备和指定采样率。这台电脑还没有安装' : m.offer))
const pluginAct = (id, name) => sendCmd({ cmd: 'script', action: { op: 'act', id, name } }).then(() => setTimeout(load, 300))
const pluginCard = (s, rec, exclusive) => {
  const m = rec.manifest, id = html(JSON.stringify(m.id)), script = s.scripts.find(x => x.id === m.id)
  const fits = !m.platforms?.length || m.platforms.includes(s.system), on = fits && (rec.active || rec.enabled)
  const label = !fits ? '仅 ' + m.platforms.map(x => ({ windows: 'Windows', macos: 'macOS', linux: 'Linux' })[x]).filter(Boolean).join('、') : exclusive ? (rec.active ? '使用中' : '使用') : on ? '已启用' : '启用'
  const official = rec.built_in, badge = rec.is_overridden ? '已修改' : official ? '' : '自定义', [note, bad] = pluginState(rec, script)
  return `<div class="p-card ${exclusive && on ? 'on' : ''}"><div class="p-head"><strong>${html(m.name)}</strong>${badge ? `<span class="p-badge">${badge}</span>` : ''}</div>
    <p>${html(m.description)}</p><small${bad ? ' class="bad"' : ''}>${html(note)}</small>
    <div class="p-do"><button class="btn ${on ? 'btn-accent' : ''}" ${fits ? '' : 'disabled'} onclick="${m.group === 'audio-engine' ? `useEngine(${id})` : `sendCmd({cmd:'${exclusive ? 'activate' : 'toggle'}-plugin',plugin_id:${id}})`}">${label}</button><button class="btn" onclick="editPluginById(${id})">${m.config?.script_file ? '编辑脚本' : '编辑'}</button>${script?.actions.length ? `<button class="btn" onclick="pluginAct(${id},${html(JSON.stringify(script.actions[0]))})">${html(script.actions[0])}</button>` : ''}${rec.is_overridden || !official ? `<button class="icon-mini" title="更多" onclick="pluginMenu(${id})">${ICONS.more}</button>` : ''}</div></div>`
}
function pluginMenu(id) {
  const rec = snap.plugins.find(p => p.manifest.id === id), script = snap.scripts.find(x => x.id === id), items = []
  if (!rec) return
  if (script) items.push(...script.actions.map(name => [name, () => pluginAct(id, name)]), null, ['查看日志', () => showText('最近的输出', script.log.slice(-20).join('\n') || '还没有输出。脚本里用 console.log 输出内容。')])
  if (rec.manifest.config?.script_file) items.push(['编辑清单', () => editPluginById(id, true)])
  if (rec.is_overridden) items.push(['恢复默认', () => sendCmd({ cmd: 'reset-plugin-override', plugin_id: id })])
  else items.push(['删除插件', async () => { if (await sure(`删除「${rec.manifest.name}」？文件会移到插件目录的 .removed 文件夹。`)) sendCmd({ cmd: 'remove-user-plugin', plugin_id: id }) }])
  menu(rec.manifest.name, items)
}
// What is looked for among all plugins, and the guide for people who write some.
let hubText = '', hubGuide = ''
const findPlugin = text => {
  keepInner(false)
  hubText = text; hubGuide = ''
  document.querySelector('.hub-main').innerHTML = hubHtml(snap, snap.sidebar_groups.find(g => g.id === pluginGroup) || snap.sidebar_groups[0])
  document.querySelectorAll('.hub-nav .nav-item').forEach(n => n.classList.toggle('active', !text && n.getAttribute('onclick') === `setGroup('${pluginGroup}')`))
  document.getElementById('stage').lastPage = null
  keepInner(true)
}
async function openGuide() {
  hubGuide = await (await fetch('/api/plugin-guide')).text()
  page = 'plugins'; hubText = ''; render()
  document.querySelector('.hub-main').scrollTop = 0
}
const guidePage = () => `<div class="guide" data-raw>${guideHtml(hubGuide)}</div>`
// Headings, lists, tables, code and emphasis are all this guide uses.
const guideHtml = text => {
  const inline = t => html(t).replace(/`([^`]+)`/g, '<code>$1</code>').replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
  const out = [], lines = text.split(/\r?\n/)
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i], head = l.match(/^(#{1,3}) (.*)/)
    const block = test => { const all = []; while (i < lines.length && test(lines[i])) all.push(lines[i++]); i--; return all }
    if (l.startsWith('```')) { i++; const code = block(x => !x.startsWith('```')); i++; out.push(`<pre><button class="btn" onclick="navigator.clipboard?.writeText(this.nextElementSibling.textContent).then(()=>toast('已复制'),()=>toast('浏览器不允许复制'))">复制</button><code>${html(code.join('\n'))}</code></pre>`) }
    else if (head) out.push(`<h${head[1].length}>${inline(head[2])}</h${head[1].length}>`)
    else if (l.startsWith('|')) { const rows = block(x => x.startsWith('|')).filter(r => !/^\|[-| :]+\|$/.test(r)).map(r => r.slice(1, -1).split('|').map(c => inline(c.trim()))); out.push(`<table>${rows.map((r, n) => `<tr>${r.map(c => n ? `<td>${c}</td>` : `<th>${c}</th>`).join('')}</tr>`).join('')}</table>`) }
    else if (/^(- |\d+\. )/.test(l)) { const kind = l.startsWith('-') ? 'ul' : 'ol'; out.push(`<${kind}>${block(x => /^(- |\d+\. )/.test(x)).map(x => `<li>${inline(x.replace(/^(- |\d+\. )/, ''))}</li>`).join('')}</${kind}>`) }
    else if (l.trim()) out.push(`<p>${inline(l)}</p>`)
  }
  return out.join('')
}
const hubHtml = (s, group) => {
  const words = hubText.trim().toLowerCase()
  if (words) {
    const kinds = Object.fromEntries(s.sidebar_groups.map(g => [g.id, g]))
    const found = s.plugins.filter(p => [p.manifest.name, p.manifest.description, p.manifest.id, kinds[p.manifest.group]?.label].join(' ').toLowerCase().includes(words))
    return `<div class="page-h1"><span>查找插件</span></div><p class="p-note" style="margin:-4px 0 16px">${found.length ? `找到 ${found.length} 个插件` : '没有找到这样的插件'}</p><div class="p-grid">${found.map(rec => pluginCard(s, rec, kinds[rec.manifest.group]?.exclusive)).join('')}</div>`
  }
  const note = { source: '各平台可以逐个开关，音源脚本在「管理音源」里排序和测试', theme: '同一时间使用其中一个。编辑后保存，立即生效', language: '同一时间使用其中一个。编辑后保存，立即生效；没有译文的内容保持原样', layout: '同一时间使用其中一个。编辑后保存，立即生效', 'audio-engine': '同一时间使用其中一个' }[group.id] || '可以用 JavaScript 开发自己的插件。编辑后保存，立即生效'
  const members = s.plugins.filter(p => p.manifest.group === group.id).sort((a, b) => a.built_in - b.built_in)
  const make = group.id === 'source' ? `<button class="btn btn-accent" onclick="setPage('sources')">管理音源</button>` : group.id === 'audio-engine' ? '' : '<button class="btn btn-accent" onclick="openCreate()">新建插件</button><button class="btn" onclick="openGuide()">开发文档</button>'
  return `<div class="page-h1"><span>${html(group.label)}</span><span class="p-actions">${make}${button('刷新', { cmd: 'reload-user-plugins' })}</span></div><p class="p-note" style="margin:-4px 0 16px">${note}</p>
    <div class="p-grid">${members.map(rec => pluginCard(s, rec, group.exclusive)).join('')}</div>`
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
    button(surround.on ? '关闭' : '开启', sound('surround', { on: !surround.on }), { cls: surround.on ? 'btn-accent' : '' }),
    slideRow('环绕一圈', 'turn', surround.turn, 1, 36, sound('surround')) + slideRow('声音距离', 'distance', surround.distance, 1, 30, sound('surround')))}
  ${!pitch.enabled ? disabled('升降调', 'dsp.pitch') : card('升降调', pitch.percent === 100 ? '' : button('重置', sound('pitch', { percent: 100 })),
    slideRow('音调', 'percent', pitch.percent, 50, 150, sound('pitch')) +
    `<div class="set-row"><span class="p-note">倍速播放时保持原调</span>${button(pitch.keep ? '已开启' : '已关闭', sound('pitch', { keep: !pitch.keep }), { cls: pitch.keep ? 'btn-accent' : '' })}</div>`)}</div>`
}
const soundBar = x => {
  const pick = (items, active, op, label) => `<label class="p-note">${label} <select class="tb-select" onchange="sendCmd(sound('${op}',{id:this.value}))">${items.map(i => `<option value="${html(i.id)}" ${i.id === active ? 'selected' : ''}>${html(i.name)}</option>`).join('')}</select></label>`
  const eq = x.equalizer, own = eq.curve ? [] : [{ id: '', name: '自定义' }]
  return (eq.enabled ? pick([...own, ...eq.curves], eq.curve, 'curve', '均衡器') : '') +
    (x.rooms.enabled ? pick([{ id: '', name: '关闭' }, ...x.rooms.list], x.rooms.active, 'room', '混响') : '')
}

const ACCOUNT_PLATFORMS = [['wy', '网易云音乐'], ['tx', 'QQ 音乐'], ['kg', '酷狗音乐'], ['bili', '哔哩哔哩']]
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
const syncConnect = () => sendCmd({ cmd: 'sync', action: { op: 'connect', host: document.getElementById('sync-host').value.trim(), code: document.getElementById('sync-code').value.trim() } })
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
  const url = /^https?:/.test(track.cover) ? track.cover.replace(/^http:/, 'https:') : '/api/cover?song=' + encodeURIComponent(track.id)
  return `center/cover url("${new URL(url, location.href).href.replaceAll('"', '%22')}"), ${GRADS[i % GRADS.length]}`
}
let lyricPause = 0
let lyricShown = -1
const lyricTime = () => {
  const p = snap.playback
  const since = p.playing && !p.loading ? Math.min(3000, performance.now() - snapAt) * p.speed_percent / 100 : 0
  return Math.max(0, p.position_ms + since + (p.lyric_offset_ms || 0))
}
function lyricFrame() {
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
    const top = line ? line.offsetTop - box.offsetTop - box.clientHeight * 0.3 : 0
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
setInterval(() => { if (page === 'lyrics' && document.visibilityState === 'visible') lyricFrame() }, 60)
const VIEWS = [['scroll', '滚动'], ['flow', '流动'], ['steps', '阶梯'], ['tilt', '倾诉']]
const views = () => snap.sing.enabled ? [...VIEWS, ['sing', 'K 歌']] : VIEWS
const viewNow = () => snap.options.lyric_view === 'sing' && !snap.sing.enabled ? 'scroll' : snap.options.lyric_view
const semitones = () => Math.round(12 * Math.log2(snap.sound.pitch.percent / 100))
const singKeys = s => {
  const n = semitones(), turn = v => sound('pitch', { percent: Math.round(100 * 2 ** (v / 12)) })
  const tune = !s.sound.pitch.enabled ? '' : `<span class="sing-tune"><em>变调</em>${button('−', turn(n - 1), { off: n <= -12 })}<button class="btn" title="恢复原调" data-cmd="${html(JSON.stringify(sound('pitch', { percent: 100 })))}">${n > 0 ? '+' : ''}${n}</button>${button('+', turn(n + 1), { off: n >= 7 })}</span>`
  const mic = `<button class="btn ${Voice.on() ? 'on' : ''}" title="把你唱的音高画在下方，不会录音" onclick="${Voice.on() ? 'Voice.stop();render()' : 'Voice.start().then(render)'}">麦克风音高</button>${Voice.on() ? '<button class="btn" title="选择麦克风" aria-label="选择麦克风" onclick="Voice.pick()">▾</button>' : ''}`
  const state = s.sing.busy ? '正在听音高…' : s.sing.error || (s.sing.heard ? '音高由程序听出，仅供参考' : s.sing.lines.length ? '歌曲缓冲完后显示音高' : '')
  return `<div class="sing-keys">${tune}${mic}${s.playback.current_track ? '<button class="btn" onclick="findBacking()">找伴奏</button>' : ''}<small>${html(state)}</small></div>`
}
const fullLyrics = () => document.fullscreenElement ? document.exitFullscreen() : document.getElementById('stage').requestFullscreen()
function findBacking() {
  const name = snap.playback.current_track.title.replace(/[（(【\[].*$/, '').trim() + ' 伴奏'
  document.getElementById('globalSearch').value = name
  searchLists = false; lastQuery = name
  sendCmd({ cmd: 'search-online', query: name, source: searchSrc, search_lists: false })
  setPage('search')
}
const lightAccent = () => {
  const [r, g, b] = snap.theme.accent.match(/[0-9a-f]{2}/gi).map(v => parseInt(v, 16)), level = 170 / Math.max(12, r * 0.3 + g * 0.59 + b * 0.11)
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
    const { wait } = Sing.draw(canvas, snap.sing.lines, lines, { at, scale: Math.min(1.4, o.lyric_size / 100), accent: lightAccent(), still: !o.animations, voice: Voice.on() ? Voice.trace : null, note: score === null ? '' : say(`音准 ${score}%`) })
    if (p.playing) playTimer = wait ? setTimeout(playFrame, wait) : requestAnimationFrame(playFrame)
    return
  }
  const s = Stage.draw(canvas, lines, { style: o.lyric_view, at, scale: o.lyric_size / 100, accent: lightAccent(), sparks: o.lyric_sparks })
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
  spectrum.now.forEach((v, i) => {
    const tall = Math.max(wide, v * h)
    c.fillStyle = `rgba(255,255,255,${0.22 + v * 0.55})`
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
document.addEventListener('wheel', e => { if (e.target.closest?.('.lyr-lines')) { lyricPause = Date.now() + 4000; lyricShown = -1 } }, { passive: true })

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
  const input = Object.assign(document.createElement('input'), { type: 'file', accept: '.lrc,.txt' })
  input.onchange = () => lyricsFrom(input.files[0])
  input.click()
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
const keyTag = d => {
  const now = d.enabled ? d.segments[keyNow(d)] : null, text = now ? now.name : d.busy ? '识别调性…' : d.open || d.error ? '调性' : ''
  return text && snap.playback.current_track ? button(text, keyAct(d.open ? 'close' : 'open'), { cls: 'lyr-key' + (d.open ? ' on' : '') }) : ''
}
/** What the playing song has in the bar: its key and the heart. */
const lcdMore = t => {
  if (!t) return ''
  const d = snap.song_key, now = d.segments[keyNow(d)], kept = isKept(snap.playback)
  return (d.enabled ? `<button class="lcd-key ${now ? '' : 'none'}" title="歌曲调性" onclick="showKey()">${now ? html(now.name.slice(0, -3)) : d.busy ? '识别中' : '调性'}</button>` : '')
    + `<button class="icon-mini ${kept ? 'liked' : ''}" title="收藏到…" aria-label="收藏到…" aria-haspopup="menu" onclick="collect()"><svg width="17" height="17" viewBox="0 0 24 24" fill="${kept ? 'currentColor' : 'none'}" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round">${HEART}</svg></button>`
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
  const from = document.querySelector('.lcd-key'), box = keyPop.box
  if (!box) return
  if (!from || !from.offsetWidth || !snap.playback.current_track) return showKey(false)
  // A slider that is being moved stays as it is.
  if (box.querySelector('input:active')) return
  const body = keyPanel(snap.song_key, '<button class="btn" onclick="showKey(false)">完成</button>')
  if (box.body !== body) { const top = box.scrollTop; box.body = body; box.innerHTML = body; box.scrollTop = top }
  const r = from.getBoundingClientRect(), gap = 10, below = innerHeight - r.bottom - 2 * gap, above = r.top - 2 * gap, up = below < Math.min(box.scrollHeight, 420) && above > below
  box.style.maxHeight = (up ? above : below) + 'px'
  box.style.left = Math.max(gap, Math.min((r.left + r.right - box.offsetWidth) / 2, innerWidth - box.offsetWidth - gap)) + 'px'
  box.style.top = up ? 'auto' : r.bottom + gap + 'px'
  box.style.bottom = up ? innerHeight - r.top + gap + 'px' : 'auto'
}
document.addEventListener('pointerdown', e => { if (keyPop.on && !keyPop.box.contains(e.target) && !e.target.closest?.('.lcd-key')) showKey(false) }, true)
document.addEventListener('keydown', e => { if (keyPop.on && e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); showKey(false) } }, true)
addEventListener('resize', () => showKey(false))

/** Kept by the user, not only among the songs that were tried. */
const isKept = p => !!p.current_track?.liked || p.kept_in.some(id => id !== 'native:default')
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
  menu('收藏到', items, { head: { art: playingArt(t, 0), title: t.title, note: '收藏到' } })
}
const PLATFORM_ICON = '<circle cx="12" cy="8" r="4"/><path d="M4 20.500c1-4.200 4-6 8-6s7 1.800 8 6"/>'
const NOTE_NAMES = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'F#', 'G', 'Ab', 'A', 'Bb', 'B']
const keyPanel = (d, shut = button('完成', keyAct('close'))) => {
  const ms = snap.playback.position_ms, time = v => `${Math.floor(v / 60000)}:${String(Math.floor(v / 1000) % 60).padStart(2, '0')}`
  const now = d.segments[keyNow(d)], own = d.segments[d.selected], minor = !!own?.minor
  const origin = { user: '自己设置', library: '来自内置曲库' }[d.origin] || `自动识别 · 可信度 ${now?.sure}%`
  const about = now ? `${now.camelot} · ${origin}${d.shift ? ` · 变调 ${d.shift > 0 ? '+' : ''}${d.shift}` : ''}` : d.busy ? '整首歌听完只要几秒' : d.error || '也可以直接在下面选择'
  const pick = (label, on, op, args) => button(label, keyAct(op, args), { cls: on ? 'on' : '' })
  return `<div class="talk find"><div class="find-top"><strong>歌曲调性</strong>${shut}</div>
    <div class="key-now"><b>${html(now ? now.name : d.busy ? '正在识别…' : d.error ? '没有结果' : '等待歌曲缓冲完')}</b><small>${html(about)}</small></div>
    <div class="key-mode" role="group" aria-label="歌曲调性">${[['整首统一', true], ['分段设置', false]].map(([n, on]) => `<button class="${on === d.whole ? 'on' : ''}" aria-pressed="${on === d.whole}" data-cmd="${html(JSON.stringify(keyAct('whole', { on })))}">${n}</button>`).join('')}</div>
    ${d.whole ? '<p class="key-hint">整首歌用同一个调，Auto-Tune 中途不会换调</p>' : ''}
    ${d.whole ? '' : `<div class="find-tabs">${d.segments.map((x, i) => pick(`${time(x.at_ms)}  ${x.name.slice(0, -3)}`, i === d.selected, 'select', { index: i })).join('')}${button('+ 从现在分段', keyAct('split'))}</div>`}
    ${d.segments.length > 1 ? `<div class="find-tabs">${button('删除这一段', keyAct('remove', { index: d.selected }))}${d.selected ? button('提前 1 秒', keyAct('move', { at_ms: Math.max(0, own.at_ms - 1000) })) + button('延后 1 秒', keyAct('move', { at_ms: own.at_ms + 1000 })) : ''}</div>` : ''}
    <div class="key-notes">${NOTE_NAMES.map((n, i) => pick(n, own?.note === i, 'note', { note: i, minor })).join('')}</div>
    <div class="key-notes two">${['大调', '小调'].map((n, i) => pick(n, own && minor === !!i, 'note', { note: own?.note ?? 0, minor: !!i })).join('')}</div>
    <div class="find-tabs">${button('重新识别', keyAct('listen'))}${d.origin === 'user' ? button('恢复自动结果', keyAct('restore')) : ''}</div>
    <div class="find-top key-sync"><div><b>同步给 Auto-Tune</b><small>${!d.hand_over ? '播放时把调性告诉机架里的 Auto-Tune' : d.retune_to ? `修音速度 ${d.retune}（0 最硬）· MIDI 控制器 14 · ${html(d.retune_to)}` : '没有 MIDI 输出，修音速度要在 Auto-Tune 里调'}</small></div>${toggle(d.hand_over, keyAct('set'), 'action.hand_over')}</div>
    ${d.hand_over && d.retune_to ? range(d.retune, 0, 100, '', keyAct('set'), 'action.retune') : ''}</div>`
}
let talkNew = false
const talkCount = n => n < 1e4 ? n : n < 1e8 ? (n / 1e4).toFixed(1).replace('.0', '') + '万' : (n / 1e8).toFixed(1).replace('.0', '') + '亿'
const talkTime = t => !t ? '' : Date.now() - t < 30 * 864e5 ? ago(t) : new Date(t).toLocaleDateString('zh-CN')
const talkHead = (c, more = '') => `<div class="talk-head"><b>${html(c.user || '匿名用户')}</b><span>${html([talkTime(c.time), c.place].filter(Boolean).join(' · '))}</span>${more}</div>`
const commentPanel = d => {
  if (!d.available) return `<div class="lyr-none">${d.platform ? html(d.platform) + '没有提供歌曲评论' : '本地歌曲没有评论'}</div>`
  const part = talkNew ? d.new : d.hot
  const act = (op, args = {}) => ({ cmd: 'comments', action: { op, ...args } })
  const tab = (is, name, p) => `<button class="${talkNew === is ? 'on' : ''}" onclick="talkNew=${is};render()">${name} ${p.total ? talkCount(p.total) : ''}</button>`
  const item = (c, i) => `<div class="talk-item"><div class="talk-face" style="${coverStyle(c.avatar, i)}"></div><div>
    ${talkHead(c, c.likes ? `<i>${talkCount(c.likes)} 赞</i>` : '')}<p>${html(c.text)}</p>
    ${c.pictures.length ? `<div class="talk-pics">${c.pictures.map(u => `<a href="${html(u)}" target="_blank" rel="noreferrer noopener" style="${coverStyle(u, i)}"></a>`).join('')}</div>` : ''}
    ${c.replies.length ? `<div class="talk-reply">${c.replies.map(r => `${talkHead(r)}<p>${html(r.text)}</p>`).join('')}</div>` : ''}</div></div>`
  const foot = part.loading ? '<span class="talk-head">正在加载…</span>' : part.error ? button('加载失败，重试', act('more', { hot: !talkNew }))
    : part.more ? button('加载更多', act('more', { hot: !talkNew })) : `<span class="talk-head">${part.list.length ? '没有更多评论了' : '还没有评论'}</span>`
  return `<div class="talk"><div class="talk-tabs">${tab(false, '热门', d.hot)}${tab(true, '最新', d.new)}</div>${part.list.map(item).join('')}${foot}</div>`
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
  clearTimeout(tipTimer)
  tipTimer = setTimeout(async () => {
    const text = searchBox().value.trim()
    tipText = text
    tipPick = -1
    await sendCmd({ cmd: 'search', action: { op: 'tips', source: searchSrc, text } })
    // The answer comes from the platform a moment later.
    for (let i = 0; i < 10 && text && tipText === text; i++) {
      drawTips()
      if (snap.search.tips_for === text && snap.search.tips.length && i > 1) break
      await new Promise(done => setTimeout(done, 200))
      await load()
    }
    if (!text) closeTips()
  }, 220)
}
function searchKey(event) {
  if (event.isComposing) return
  const list = document.getElementById('searchTips').hidden ? [] : snap.search.tips
  const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
  if (event.key === 'Enter') triggerOnlineSearch(list[tipPick] ?? searchBox().value)
  else if (event.key === 'Escape') closeTips()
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
  if (page === 'search' && lastQuery && v?.more && !v.loading_more && !v.error && Date.now() - moreAsked > 800 && box.scrollHeight - box.scrollTop - box.clientHeight < 500) {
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
const row = (name, control, note = '') => `<div class="s-row${name.startsWith('　') ? ' sub' : ''}"><div><span>${html(name)}</span>${note ? `<small>${html(note)}</small>` : ''}</div><div class="p-actions">${control}</div></div>`
const group = (title, rows) => `<div class="s-head">${html(title)}</div><div class="s-card">${rows.filter(Boolean).join('')}</div>`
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
// Those for the window of the program do nothing here.
const HERE = { 'toggle-play': () => togglePlayWebAware(), 'focus-search': () => document.getElementById('globalSearch').select(), 'new-list': () => quickCreatePlaylist(), 'add-files': () => addLocal() }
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
  if ((key === 'space' || key === 'enter') && e.target.closest?.('button, a')) return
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
const ownList = () => /^(native|doubles):/.test(snap.active_playlist_id)
const platformList = () => snap.accounts.accounts.some(a => a.playlists.some(p => p.editable && snap.active_playlist_id === `account:${a.id}:${p.id}`))
let picked = { list: '', ids: new Set(), anchor: '', on: false }
const picking = () => picked.on || picked.ids.size > 0
const unpick = () => { picked = { list: '', ids: new Set(), anchor: '', on: false }; render() }
function pickSongs(ids) { picked = { list: snap.active_playlist_id, ids: new Set(ids), anchor: ids[0] || '', on: true }; render() }
function trackClick(event, id) {
  if (!picking() && !event.ctrlKey && !event.metaKey && !event.shiftKey) return playTrackWebAware(id)
  if (picked.list !== snap.active_playlist_id) picked = { list: snap.active_playlist_id, ids: new Set(), anchor: '', on: picked.on }
  const at = x => snap.tracks.findIndex(t => t.id === x)
  if (event.shiftKey && at(picked.anchor) >= 0) {
    const [a, b] = [at(picked.anchor), at(id)].sort((x, y) => x - y)
    snap.tracks.slice(a, b + 1).forEach(t => picked.ids.add(t.id))
  } else {
    picked.anchor = id
    if (!picked.ids.delete(id)) picked.ids.add(id)
  }
  getSelection()?.removeAllRanges()
  render()
}
const chosen = () => snap.tracks.filter(t => picked.ids.has(t.id)).map(t => t.id)
async function withPicked(run) { await run(chosen()); unpick() }
function pickBar() {
  if (picked.list !== snap.active_playlist_id && picking()) picked = { list: '', ids: new Set(), anchor: '', on: false }
  if (!picking()) return ''
  const n = chosen().length
  const b = (name, act, cls = '') => `<button class="btn ${cls}" onclick="${act}">${name}</button>`
  return `<div class="pick-bar"><span>${n ? `已选 ${n} 首` : '点击歌曲来选择'}</span>${b('全选', 'pickSongs(chosen().length===snap.tracks.length?[]:snap.tracks.map(t=>t.id))', 'quiet')}` + (n
    ? b('下一首播放', "withPicked(ids=>sendCmd(listsCmd('queue',{track_ids:ids})))") + b('添加到…', 'menu(\'添加到歌单\',targets(chosen(),false))')
      + (ownList() || platformList() ? b('移除', 'removeTracks(chosen())') : '') + b('更多…', 'songMenu(chosen())') : '') + b('完成', 'unpick()', 'btn-accent') + '</div>'
}
function targets(ids, move) {
  const add = args => sendCmd(listsCmd('add', { track_ids: ids, move, ...args })).then(unpick)
  const here = snap.active_playlist_id.replace('doubles:', 'native:')
  return [['新建歌单…', async () => { const name = await ask('歌单名称'); if (name?.trim()) add({ new_list: name.trim() }) }], null,
    ...snap.playlists.filter(l => l.id.startsWith('native:') && !['native:history', 'native:queue', here].includes(l.id)).map(l => [l.name, () => add({ list_id: l.id }), undefined, SONGS_ICON])]
}
async function removeTracks(ids) {
  const text = platformList() ? `从平台歌单移除 ${ids.length} 首歌曲？其他设备上也会一起移除。` : ids.length > 1 ? `从歌单移除 ${ids.length} 首歌曲？音乐文件会保留。` : ''
  if (!text || await sure(text)) sendCmd(listsCmd('remove', { track_ids: ids })).then(unpick)
}
function songMenu(ids) {
  const songs = snap.tracks.filter(t => ids.includes(t.id)), t = songs[0]
  if (!t) return
  const one = songs.length === 1, local = songs.every(x => x.platform === 'local'), items = []
  const many = (op, args = {}) => () => sendCmd(listsCmd(op, { track_ids: ids, ...args })).then(unpick)
  if (one) items.push(['播放', () => playTrackWebAware(t.id)])
  if (pluginOn('library.native-sqlite')) {
    items.push(['下一首播放', many('queue')])
    if (one) items.push([t.liked ? '取消喜欢' : '喜欢', () => sendCmd({ cmd: 'toggle-like', track_id: t.id })])
    items.push(null, ['添加到歌单', targets(ids, false)])
    if (ownList()) items.push(['移动到歌单', targets(ids, true)])
  }
  const onPlatform = snap.accounts.accounts.filter(a => songs.every(x => x.platform === a.source)).flatMap(a => a.playlists.filter(p => p.editable)
    .map(p => [`${p.name} · ${a.nickname}`, () => sendCmd({ cmd: 'account', action: { op: 'add', id: a.id, playlist: p.id, tracks: ids } }).then(unpick), undefined, SONGS_ICON]))
  if (onPlatform.length) items.push(['加入平台歌单', onPlatform])
  if (ownList() || platformList()) items.push(['从歌单移除', () => removeTracks(ids)])
  if (/^native:(?!history)/.test(snap.active_playlist_id)) items.push(['调整位置…', async () => { const n = parseInt(await ask('移到第几位', snap.tracks.indexOf(t) + 1, 'type="number" min="1"')); if (n > 0) many('place', { position: n })() }])
  items.push(null)
  if (local && one && pluginOn('dsp.wav-converter')) items.push(['转换格式…', () => convertTrack(t.id)])
  if (!local && pluginOn('integration.downloader')) items.push(['下载…', () => downloadTracks(ids)])
  if (one) {
    if (t.page) items.push(['在网页中打开', () => open(t.page, '_blank', 'noopener')])
    items.push(['搜索这首歌', () => triggerOnlineSearch(`${t.title} ${t.artist}`)], ['同歌手作品', () => related(t.id, true)], ['相似歌曲', () => related(t.id, false)], null, ['选择多首', () => pickSongs([t.id])])
  }
  if (pluginOn('library.dislike-list')) items.push(['不喜欢，以后跳过', one ? () => sendCmd({ cmd: 'toggle-dislike', track_id: t.id }) : many('dislike')])
  menu(`${songs.length} 首歌曲`, items, one ? { head: { cover: t.cover, i: snap.tracks.indexOf(t), title: t.title, note: t.artist } } : {})
}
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
  const input = document.createElement('input')
  input.type = 'file'; input.accept = '.lxmc,.json'
  input.onchange = async() => {
    const d = await (await fetch('/api/import-list?have=' + have(), { method: 'POST', body: input.files[0] })).json()
    if (d.snapshot) { ++revision; take(d.snapshot); render() }
    toast(d.ok ? d.message : '提示: ' + d.error)
  }
  input.click()
}
function listItems(l) {
  if (!l.id.startsWith('native:')) return []
  const raw = l.id.slice(7), items = [], act = (op, args = {}) => () => sendCmd(listsCmd(op, { list_id: l.id, ...args }))
  if (l.platform) {
    items.push([`从${PLATFORM_NAMES[l.platform] || '平台'}更新`, act('update')], ['启动时自动更新', act('follow', { on: !l.follow }), l.follow])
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
  } else if (['history', 'queue'].includes(raw) && l.count) items.push([`清空${l.name}`, async () => { if (await sure(`清空「${l.name}」的 ${l.count} 首歌曲？`)) act('clear')() }])
  return items
}
const listMenu = id => { const l = snap.playlists.find(p => p.id === id); if (!l) return; const items = listItems(l); menu(l.name, items.some(Boolean) ? items : [['还没有歌曲']]) }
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
  if (snap.playback.current_track) items.push(['与正在播放的相似', () => related(snap.playback.current_track.id, false)])
  menu(snap.active_playlist_title || '歌单', items)
}
const since = at => { const s = Date.now() / 1000 - at; return s < 120 ? '刚刚更新' : s < 3600 ? `${s / 60 | 0} 分钟前更新` : s < 86400 ? `${s / 3600 | 0} 小时前更新` : `${s / 86400 | 0} 天前更新` }
const listNote = () => { const l = snap.playlists.find(p => p.id === snap.active_playlist_id); return [`${snap.tracks.length} 首`, ...(l?.platform ? [PLATFORM_NAMES[l.platform], l.updating ? '正在更新…' : l.updated ? since(l.updated) : ''] : [])].filter(Boolean).join(' · ') }

const LEVELS = [['128k', '128K 标准'], ['320k', '320K 高品'], ['flac', 'FLAC 无损'], ['hires', 'Hi-Res 24bit'], ['atmos', '臻品音质'], ['atmos_plus', '臻品音质 2.0'], ['master', '臻品母带']]
const transfer = (op, args = {}) => ({ cmd: 'download', action: { op, ...args } })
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
const seg = (items, now, name) => `<div class="seg">${items.map(([id, label]) => `<button class="${id === now ? 'on' : ''}" onclick="${name}='${id}';render()">${html(label)}</button>`).join('')}</div>`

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
  const color = (name, key, value, auto = true) => row(name, `<input type="color" value="${value}" ${send(...set(key))}>` + (auto && e[key] ? button('自动', appearance('edit', { theme: { [key]: null } })) : ''))
  return out + group('编辑主题', [
    row('名称', entry(now.name, '主题名称', appearance('rename'), 'action.name')),
    row('深色', toggle(now.dark, ...set('dark'))),
    color('主题色', 'accent', e.accent || th.accent, false),
    row('界面染色', range(e.tint ?? 0, 0, 100, '%', ...set('tint')), '背景带多少主题色'),
    color('背景颜色', 'bg_canvas', th.bg_canvas), color('侧栏颜色', 'bg_sidebar', th.bg_sidebar), color('文字颜色', 'text_primary', th.text_primary),
    row('背景图片', pathField(entry('', '输入图片路径，回车使用', appearance('picture'), 'action.path'), '选择背景图片', 'picture') + (now.picture ? button('移除', appearance('picture', { path: '' })) : '')),
    now.picture && row('图片遮盖', range(th.dim, 0, 100, '%', ...set('dim')), '越高文字越清楚'),
    row('删除这个主题', button('删除', appearance('remove', { id: now.id }), { ask: `删除「${now.name}」？文件会保留在插件目录的 .removed 文件夹。` })),
  ])
}
// Shows what the link brings, as `link_page` does for the window.
async function openLink(input) {
  const link = input.value.trim()
  if (!link) return
  const goes = /^lxmusic:\/\/music\/search[/?]/.test(link) ? 'search' : /^lxmusic:\/\/songlist\//.test(link) ? 'library' : ''
  if ((await sendCmd({ cmd: 'open-link', link })).ok && goes) setPage(goes)
}
const optionFlag = s => (name, key, note) => row(name, toggle(s.options[key], options(), 'action.settings.' + key), note)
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
const hasOverlay = () => hasWindow() || snap.platform.startsWith('macOS App')
/** This page is shown in the window of the app, or in a browser. Each offers the other one. */
const inApp = navigator.userAgent.includes('LXMusicApp')
let windowThere = false
const switchIcon = d => `<svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`
const showSwitch = () => {
  const at = document.getElementById('sideSwitch')
  at.hidden = !inApp && !windowThere
  at.innerHTML = `<span class="nav-left">${inApp ? switchIcon('<circle cx="12" cy="12" r="8.5"/><path d="M3.500 12h17M12 3.500c5 5 5 12 0 17M12 3.500c-5 5-5 12 0 17"/>') + '<span>打开网页</span>' : switchIcon('<rect x="3.500" y="5" width="17" height="14" rx="2.500"/><path d="M3.500 9.500h17"/>') + '<span>打开应用</span>'}</span>`
}
const switchSide = async () => {
  if (inApp) return void open(location.origin, '_blank')
  const done = await fetch('/api/window', { method: 'POST' }).then(r => r.json()).catch(() => ({}))
  toast(done.ok ? '已打开应用窗口' : '没有打开应用窗口')
}
fetch('/api/window').then(r => r.json()).then(r => { windowThere = r.ok; showSwitch() }).catch(showSwitch)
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
const SETTINGS = {
  play(s) {
    const p = s.playback, scripts = s.sources.scripts, o = s.options, flag = optionFlag(s)
    const number = (key, items) => choose(o[key], items, options(), 'action.settings.' + key).replace('data-send', 'data-number data-send')
    const engines = s.plugins.filter(x => x.manifest.group === 'audio-engine')
    return group('声音', [
      row('播放引擎', `<select class="tb-select" onchange="useEngine(this.value,this)">${engines.map(x => `<option value="${html(x.manifest.id)}" ${x.active ? 'selected' : ''}>${html(x.manifest.name)}</option>`).join('')}</select>`),
      mpvRow(s.mpv),
      engines.find(x => x.active)?.manifest.id !== 'audio.web-stream' && row('输出设备', choose(p.active_device, (s.audio_devices.length ? s.audio_devices : ['默认输出设备']).map(d => [d, d]), { cmd: 'set-audio-device' }, 'device')),
      row('优先音质', choose(p.preferred_quality || '320k', LEVELS, { cmd: 'set-preferred-quality' }, 'quality'), '歌曲没有这个音质时，按下面「无法播放时」的顺序处理'),
      row('音源', choose(p.active_lx_source || 'auto', [['auto', `按顺序使用全部音源（${scripts.filter(x => x.enabled).length} 个）`], ...scripts.map(x => [x.id, `优先「${x.name}」`]), ['public', '只用公开的免费歌曲']], { cmd: 'set-active-lx-source' }, 'source_id')
        + '<button class="btn" onclick="setPage(\'sources\')">管理</button>', '音源负责提供歌曲的播放地址'),
      row('音效', '<button class="btn" onclick="setPage(\'effects\')">打开</button>'),
    ]) + (engines.find(x => x.active)?.manifest.id === 'audio.mpv-adapter' ? group('MPV', [
      flag('原样输出', 'mpv_pure', '不使用音效和音量均衡'), flag('独占输出设备', 'mpv_exclusive', '播放时其他程序没有声音'),
      row('采样率', number('mpv_rate', [[0, '跟随歌曲'], [44100, '44.1 kHz'], [48000, '48 kHz'], [88200, '88.2 kHz'], [96000, '96 kHz'], [176400, '176.4 kHz'], [192000, '192 kHz']])),
      row('启动参数', entry(o.mpv_args.join(' '), '--audio-buffer=0.5', options(), 'action.settings.mpv_args').replace('data-send', 'data-words data-send'), '用空格分开，只接受声音输出和缓冲相关的参数'),
      inApp ? row('程序位置', (o.mpv_path ? button('自动查找', options({ mpv_path: '' })) : '') + '<button class="btn" onclick="findMpv()">选择…</button>', o.mpv_path || p.engine_note || '自动找到的 MPV')
        : row('程序位置', `<span class="p-note">${html(o.mpv_path || '自动查找')}</span>`, '为了安全，只能在运行 LX Music 的电脑的应用窗口里选择'),
    ]) : '') + group('播放', [
      row('播放模式', choose(p.active_mode_idx, s.playback_modes.map((m, i) => [i, m]), { cmd: 'set-playback-mode' }, 'index').replace('data-send', 'data-number data-send')),
      row('播放速度', `<select class="tb-select" onchange="setSpeedWebAware(+this.value)">${[...new Set([50, 75, 100, 110, 125, 150, 175, 200, p.speed_percent])].sort((a, b) => a - b).map(v => `<option value="${v}" ${v === p.speed_percent ? 'selected' : ''}>${(v / 100).toFixed(2)}x</option>`).join('')}</select>`),
      row('启动后自动播放', toggle(p.startup_auto_play, { cmd: 'set-startup-auto-play' }, 'enabled')),
      flag('记住播放进度', 'keep_position', '下次启动时从上次的位置继续'), flag('提前加载下一首', 'prepare_next', '切到下一首时不用等待'), snap.system !== 'linux' && flag('播放时阻止电脑睡眠', 'keep_awake', '屏幕仍然可以关闭'),
      flag('输出设备断开时暂停', 'stop_on_unplug', '关闭时改用系统默认设备继续播放'), flag('定时停止前播完当前歌曲', 'finish_song', '时间到了也先把这首歌放完'),
      flag('手动选歌后重新随机', 'fresh_shuffle', '随机播放会放完整个歌单再重复，开启后每次选歌都重新开始'),
    ]) + group('无法播放时', [
      row('重试次数', number('retries', [[0, '不重试'], [1, '1 次'], [2, '2 次'], [3, '3 次'], [5, '5 次']]), '播放失败时，同一首歌再试几次'),
      row('每首歌询问的音源', number('scripts', [[1, '1 个'], [2, '2 个'], [3, '3 个'], [0, '全部']]), '一个音源没有找到时，最多问几个'),
      ...['先尝试', '然后', '最后'].slice(0, Math.min(3, o.steps.length + 1)).map((name, i) => row(name, `<select class="tb-select" onchange="setStep(${i},this.value)">${[...STEPS, ['', '无']].map(([id, label]) => `<option value="${id}" ${id === (o.steps[i] || '') ? 'selected' : ''}>${label}</option>`).join('')}</select>`, i ? '' : '换平台：播放其他平台上的同一首歌')),
      o.steps.length > 0 && flag('严格音质', 'strict_quality', '实际音质低于音源所说的音质时，按上面的顺序继续尝试'),
      row('仍然失败时自动切歌', toggle(p.auto_skip_on_error, { cmd: 'set-auto-skip-on-error' }, 'enabled')),
    ]) + group('歌单与搜索', [
      flag('显示歌曲的平台', 'show_platform', '在歌曲列表里标出来自哪个平台'), row('搜索记录', number('history', [[0, '不保存'], [12, '12 条'], [30, '30 条'], [50, '50 条']])), flag('显示热门搜索', 'hot_search'), flag('打开搜索页时定位到搜索框', 'focus_search'), flag('离开搜索页时清空搜索框', 'clear_search'),
      pluginOn('library.dislike-list') && row('不喜欢的歌曲', '<button class="btn" onclick="editDislikes()">编辑…</button>', s.disliked_count ? `${s.disliked_count} 条规则` : '没有规则'),
      row('新添加的歌曲', button('放在顶部', listsCmd('add-first', { on: true }), { cls: s.lists.add_first ? 'btn-accent' : '' }) + button('放在底部', listsCmd('add-first', { on: false }), { cls: s.lists.add_first ? '' : 'btn-accent' })),
    ])
  },
  look(s) {
    const flag = optionFlag(s)
    const spoken = s.plugins.filter(p => p.manifest.group === 'language')
    return themeSettings(s) + group('布局', [row('调整布局', '<button class="btn" onclick="toggleArrange()">开始</button>', '拖动界面上的部件，松开就保存。可以存成多套预设')]) + group('文字', [row('界面语言', choose(spoken.find(p => p.active)?.manifest.id, spoken.map(p => [p.manifest.id, p.manifest.name]), { cmd: 'activate-plugin' }, 'plugin_id')), flag('动画', 'animations', '关闭后页面直接到位，也更省电')]) + group('歌词', [row('歌词页字号', range(s.options.lyric_size, 70, 200, '%', options(), 'action.settings.lyric_size')), row('显示方式', choose(s.options.lyric_view, VIEWS, options(), 'action.settings.lyric_view'), '滚动显示整首歌词，其余三种每次演一句'), flag('火花', 'lyric_sparks', '每个字唱出时向四周散开，滚动时不显示'), row('对齐', choose(s.options.lyric_align, [['left', '靠左'], ['center', '居中'], ['right', '靠右']], options(), 'action.settings.lyric_align')), flag('逐字点亮', 'lyric_words', '关闭后整行一起点亮'), flag('显示繁体字', 'traditional'), flag('罗马音放在译文上方', 'swap_lyrics'),
      row('频谱', toggle(pluginOn('lyrics.visualizer'), { cmd: 'toggle-plugin', plugin_id: 'lyrics.visualizer' }, 'on'), '在歌词页随音乐起伏')])
      + (!hasWindow() ? '' : group('Windows 窗口', [startIn(s), flag('启动时全屏显示歌词', 'start_full'), flag('关闭窗口时收到托盘', 'close_to_tray', '继续在后台播放，从托盘图标打开或退出'), row('托盘图标', choose(s.options.tray_icon, [['app', '软件图标'], ['origin', '原版绿色'], ['white', '白色'], ['black', '黑色'], ['auto', '跟随系统深浅']], options(), 'action.settings.tray_icon')), flag('在任务栏图标上显示进度', 'taskbar_progress'), flag('在系统媒体面板中显示', 'media_card')]))
      + (s.system !== 'macos' ? '' : !hasOverlay() ? group('启动', [startIn(s)]) : group('Mac 应用', [startIn(s), flag('启动时全屏显示歌词', 'start_full', '用应用窗口启动时'),
        flag('在菜单栏显示图标', 'menu_bar', '不用打开窗口就能切歌、开关歌词'), flag('在菜单栏显示歌词', 'menu_lyric', '正在唱的一句跟在图标右边'),
        flag('在控制中心显示', 'media_card', '键盘和耳机上的播放键也要靠它'), flag('在程序坞图标上显示进度', 'taskbar_progress')]))
      + group('预设', s.presets.map(x => row(x.name, (x.id === s.active_preset ? '<span class="p-note">使用中</span>' : '') + button(x.id === s.active_preset ? '恢复' : '应用', { cmd: 'apply-preset', preset_id: x.id }), x.description)))
      + group('插件', [row('插件中心', '<button class="btn" onclick="setPage(\'plugins\')">打开</button>', s.plugins_dir)])
  },
  desktop(s) {
    const id = 'lyrics.desktop-overlay', d = s.desktop_lyric, isle = pluginOn('lyrics.island')
    const island = group('歌词岛', [row('显示歌词岛', toggle(isle, { cmd: 'toggle-plugin', plugin_id: 'lyrics.island' }, 'on'), '屏幕顶部的黑色胶囊，鼠标停留时展开成迷你播放器'),
      isle && optionFlag(s)('保持展开', 'island_open'), isle && s.options.island_place && row('位置', button('放回屏幕顶部', options({ island_place: null })))])
    if (!pluginOn(id)) return island + disabled('桌面歌词插件', id)
    const act = (op, args = {}) => ({ cmd: 'desktop-lyric', action: { op, ...args } })
    const set = key => [act('set'), 'action.settings.' + key]
    const flag = (name, key, note) => row(name, toggle(d[key], ...set(key)), note)
    const color = (name, key) => row(name, `<input type="color" value="${d[key] || s.theme.accent}" ${send(...set(key))}>` + (key === 'played' && d.played ? button('跟随主题', act('set', { settings: { played: '' } })) : ''))
    return `<p class="p-note">${hasWindow() ? '歌词窗口显示在运行 LX Music 的 Windows 电脑上。' : '歌词窗口显示在运行 LX Music 的 Mac 上。'}</p>` + island + group('桌面歌词', [
      row('显示桌面歌词', toggle(s.playback.desktop_lyrics_open, act('show'), 'action.on')),
      row('显示方式', choose(d.mode, [['single', '单行'], ['double', '双行'], ['translation', '翻译'], ...VIEWS.slice(1)], ...set('mode'))),
      row('对齐', choose(d.align, [['left', '靠左'], ['center', d.mode === 'single' ? '居中' : '左右错开'], ['right', '靠右']], ...set('align'))),
      flag('竖排', 'vertical'), flag('逐字点亮', 'words', '关闭后整行一起点亮'),
    ]) + group('样式', [
      row('字体', entry(d.font, '跟随主题', ...set('font'))),
      row('字号', range(d.size, 12, 96, '', ...set('size'))), row('行距', range(d.gap, 0, 80, '', ...set('gap'))), row('不透明度', range(d.opacity, 10, 100, '%', ...set('opacity'))),
      color('已唱颜色', 'played'), color('未唱颜色', 'color'), color('阴影颜色', 'shadow'),
    ]) + group('窗口', [
      flag('锁定歌词', 'locked', '鼠标穿透'), flag('总在其他窗口之上', 'on_top'), flag('自动刷新置顶', 'raise', '置顶后仍被某些程序遮挡时开启'), flag('不能拖出屏幕', 'inside'),
      flag('有程序全屏时隐藏', 'fullscreen_hide'), flag('暂停时变淡', 'pause_fade'), flag('锁定后鼠标移入时变淡', 'hover_fade'), hasWindow() && flag('在任务栏显示', 'taskbar', '录屏软件找不到歌词窗口时开启'),
      row('恢复默认', button('窗口位置', act('reset-window')) + button('全部设置', act('reset'), { ask: '恢复桌面歌词的全部默认设置？' })),
    ])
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
      hasOverlay() && row('全局快捷键', toggle(k.global_on, act('enable', { scope: 'global' }), 'action.on'), '在运行 LX Music 的电脑上，其他程序里也能使用'),
      hasOverlay() && row('键盘上的播放键', toggle(k.media, act('media'), 'action.on'), !hasWindow() && !s.options.media_card && '要先在「外观」里打开「在控制中心显示」'),
    ]) + [...new Set(k.list.map(h => h.group))].map(name =>
      `<div class="s-head key-head"><span>${html(name)}</span><small>窗口内</small>${hasOverlay() ? '<small>所有程序</small>' : ''}</div><div class="s-card">${k.list.filter(h => h.group === name).map(h => row(h.name, box(h, 'local', k.local_on) + (hasOverlay() ? box(h, 'global', k.global_on) : ''), h.taken ? '全局快捷键已被其他程序占用' : '')).join('')}</div>`).join('')
      + group('修改', [row('恢复默认快捷键', button('恢复默认', act('reset'), { ask: '恢复全部默认快捷键？' }))])
  },
  link(s) {
    const mcp = location.origin + '/mcp', flag = optionFlag(s)
    return group('连接方式', [
      inApp ? row('网页版', '<button class="btn" onclick="switchSide()">打开网页</button>', location.origin) : windowThere && row('应用窗口', '<button class="btn" onclick="switchSide()">打开应用</button>'),
      row('MCP', button(s.mcp_enabled ? '停用' : '开启', { cmd: 'toggle-plugin', plugin_id: 'integration.mcp-server' }, { cls: s.mcp_enabled ? '' : 'btn-accent' }), '让 AI 助手搜歌、播放和修改设置'),
      s.mcp_enabled && row('HTTP 端点', `<code>${html(mcp)}</code>`, '填进 AI 助手的 MCP 设置里'), s.mcp_enabled && row('Stdio 命令', '<code>lx-harness --mcp</code>'),
      hasOverlay() && pluginOn('integration.links') && flag('打开 lxmusic:// 链接', 'links', '在运行 LX Music 的电脑上，点击网页里的链接时搜索、打开歌单或播放'),
      pluginOn('integration.links') && row('打开链接', '<input class="p-input" placeholder="lxmusic://…" onchange="openLink(this)">'),
    ]) + group('网络', [
      pluginOn('integration.open-api') && flag('开放 API 端口', 'api_on', s.open_api.error || s.open_api.addresses.join('　') || '供直播歌词等第三方程序读取播放状态和控制播放。开启后任何网页都能使用'),
      s.options.api_on && pluginOn('integration.open-api') && flag('局域网内的设备也能使用', 'api_lan'),
      s.options.api_on && pluginOn('integration.open-api') && row('端口', entry(s.options.api_port, '23330', options(), 'action.settings.api_port').replace('data-send', 'data-number data-send')),
      flag('使用代理', 'proxy_on', '关闭时按系统设置连接。局域网内的地址不经过代理'),
      row('代理地址', entry(s.options.proxy, '127.0.0.1:7890', options(), 'action.settings.proxy'), 'HTTP 代理，格式为「主机:端口」'),
      pluginOn('source.song-index') && row('歌曲索引', entry(s.options.song_index, 'https://…/audio_database.json', { cmd: 'options', action: { op: 'index' } }, 'action.url'), '搜索和播放自己服务器或代码仓库里的歌曲。JSON 列表，格式与原版的 GitCode 音乐索引相同'),
      pluginOn('source.song-index') && s.options.song_index && row('索引的访问令牌', entry('', s.options.song_index_token ? '已保存' : '公开的地址不用填', { cmd: 'options', action: { op: 'index', url: s.options.song_index } }, 'action.token').replace('<input', '<input type="password" autocomplete="new-password"')),
    ]) + group('数据', [
      pluginOn('integration.webdav-sync') && row('导入备份', '<button class="btn" onclick="loadList()">选择文件…</button>', '歌单或设置，也可以是原版导出的文件'),
      pluginOn('integration.webdav-sync') && row('导出', '<button class="btn" onclick="saveAll()">歌单…</button><button class="btn" onclick="saveFile(\'what=settings&kind=json\')">设置</button>', '歌单可以存成 LXMC、JSON、文本或表格'),
      pluginOn('library.legacy-lxdb-ro') && row('从原版 LX Music 导入', '<button class="btn" onclick="moveIn()">导入…</button>', s.original_dir || '没有在运行 LX Music 的电脑上找到，可以填写它的文件夹'),
      row('导入本地音乐', `<span class="path-field">${entry('', '输入文件夹，回车导入', { cmd: 'import-local-paths' }, 'paths.0')}<button class="btn" onclick="addLocal()">选择…</button></span>`, '选择运行 LX Music 的电脑上的文件夹或歌曲'),
      row('设备同步与备份', '<button class="btn" onclick="setPage(\'sync\')">打开</button>'),
    ]) + foliaSettings(s) + group('关于', [
      row(`LX Music 原生版 ${s.version}`, `<a class="btn" href="${SITE}" target="_blank" rel="noopener">项目主页</a><a class="btn" href="${SITE}/releases" target="_blank" rel="noopener">下载新版本</a><a class="btn" href="${SITE}/issues" target="_blank" rel="noopener">反馈问题</a>`, '预览版 · Apache License 2.0'),
      row('声明', '', '非官方的个人分支，与 LX Music 原作者无关。播放器本身不提供音频、歌词和封面，代码由 AI 编程助手完成。'),
    ])
  },
}

const SITE = 'https://github.com/xinzhihong-ship-it/lx-music-desktop-enhanced'

async function acrSettings() {
  const r = snap.recognition, kept = r.acr_secret_set
  const v = await askAll('ACRCloud 设置', '在 acrcloud.com 创建 Audio & Video Recognition 项目后获得。Secret 加密保存在运行 LX Music 的电脑上。', [['启用 ACRCloud（可识别翻唱与现场版）', r.acr_enabled, 'switch'],
    ['主机', r.acr_host, 'text', 'identify-….acrcloud.com'], ['Access Key', r.acr_key], [kept ? 'Access Secret（留空则保持不变）' : 'Access Secret', '', 'password']])
  if (!v) return
  if (v[0] && (!v[1] || !v[2] || !v[3] && !kept)) return toast('启用前请填写完整的主机、Access Key 和 Access Secret。')
  sendCmd({ cmd: 'recognize', action: { op: 'acrcloud', enabled: v[0], host: v[1], key: v[2], ...(v[3] ? { secret: v[3] } : {}) } })
}
/** The page is open on the computer that the player runs on. */
const atHome = () => ['127.0.0.1', 'localhost', '[::1]'].includes(location.hostname)
const PAGES = {
  settings(s) {
    return heading('设置', '') + `<div class="plaza-bar">${seg([['play', '播放'], ['look', '外观'], ...(hasOverlay() ? [['desktop', '桌面歌词']] : []), ['download', '下载'], ['keys', '快捷键'], ['link', '连接与备份']], settingsTab, 'settingsTab')}</div>` + SETTINGS[settingsTab](s)
  },
  downloads(s) {
    const on = id => s.plugins.find(x => x.manifest.id === id)?.enabled
    const turns = s.transfers.conversions, busy = ['queued', 'running', 'paused']
    const fits = { all: () => true, busy: t => busy.includes(t.state), done: t => t.state === 'done', failed: t => t.state === 'failed' }
    const count = (name, n) => n ? `${name} ${n}` : name
    const bar = `<div class="plaza-bar">${seg([['all', '全部'], ['busy', '进行中'], ['done', '已完成'], ['failed', '出错']].map(([id, name]) => [id, count(name, s.downloads.filter(fits[id]).length)])
      .concat([['convert', count('格式转换', turns.length)]]), downloadTab, 'downloadTab')}</div>`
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
      + button('移除', transfer('remove', { ids: [t.id] })))), '这里还没有歌曲。点歌曲右侧的下载按钮即可下载。')
  },
  search(s) {
    const v = s.search, q = lastQuery, songs = s.tracks.length, lists = s.search_songlists.length
    const count = searchLists ? lists : songs
    const note = !q ? '' : s.catalog_loading ? '正在搜索…' : count ? `${count}${v.more ? '+' : ''} ${searchLists ? '个歌单' : '首歌'}` : ''
    const save = q && !searchLists && !s.catalog_loading && songs ? playAll() + button('存为歌单', { cmd: 'save-current-to-playlist' }) : ''
    const names = { wy: '网易云', tx: 'QQ', kg: '酷狗', kw: '酷我', mg: '咪咕', bili: 'B 站', qs: '汽水', git: '索引', all: '聚合' }
    const head = heading(q ? `“${q}”` : '搜索', '', `<span class="p-note">${note}</span>${save}`) + `<div class="plaza-bar">
      <div class="seg">${s.platforms.filter(p => p.enabled).map(p => `<button class="${searchSrc === p.id ? 'on' : ''}" onclick="selectSearchPlat('${p.id}')">${names[p.id] || html(p.label)}</button>`).join('')}</div>
      <div class="seg"><button class="${searchLists ? '' : 'on'}" onclick="selectSearchType(false)">单曲</button><button class="${searchLists ? 'on' : ''}" onclick="selectSearchType(true)">歌单</button></div></div>`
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
    const more = { cmd: 'search', action: { op: 'more' } }
    const end = count && (v.more || v.loading_more || v.error) ? `<div class="plaza-end">${v.loading_more ? '正在加载更多…' : button(v.error ? '加载失败，重试' : '加载更多', more)}</div>` : ''
    if (!searchLists) return head + trackRowsHtml(s.tracks) + end
    if (!lists) return head + `<p class="p-note">${s.catalog_loading ? '正在搜索歌单…' : html(v.error || '没有找到相关歌单')}</p>`
    return head + `<div class="p-tiles">${s.search_songlists.map((l, i) => tile(l.cover, i, l.name, [names[l.source], l.track_count ? l.track_count + ' 首' : '', l.author].filter(Boolean).join(' · '), { cmd: 'open-songlist', source: l.source, name: l.name, playlist_id: l.id })).join('')}</div>` + end
  },
  songlist(s) {
    const v = s.plaza
    const seg = (items, on, key) => `<div class="seg">${items.map(i => `<button class="${i.id === on ? 'on' : ''}" data-cmd="${html(JSON.stringify({ cmd: 'plaza', action: { op: 'open', [key]: i.id } }))}">${html(i.name)}</button>`).join('')}</div>`
    const chip = t => `<button class="pill-btn ${t.id === v.tag.id ? 'on' : ''}" data-id="${html(t.id)}" onclick="pickCategory(this.dataset.id)">${html(t.name)}</button>`
    const head = heading('歌单广场', '', `<input id="extPlInput" placeholder="粘贴歌单链接" style="padding:6px 10px;border-radius:8px;border:1px solid var(--hairline);background:var(--bg-surface);color:var(--text-primary);width:210px;font-size:12px"/><button class="btn btn-accent" onclick="sendCmd({cmd:'import-online-playlist',input:document.getElementById('extPlInput').value});setPage('library')">打开</button>`)
    if (!v.sources.length) return head + disabled('音乐平台', 'source.netease-public')
    const bar = `<div class="plaza-bar">${seg(v.sources, v.source, 'source')}${v.sorts.length > 1 ? seg(v.sorts, v.sort, 'sort') : ''}<select class="tb-select" aria-label="排序" style="margin-left:auto" onchange="plazaCmd('open',{order:this.value})">${v.orders.map(o => `<option value="${o.id}" ${o.id === v.order ? 'selected' : ''}>${html(o.name)}</option>`).join('')}</select></div>`
    const toggle = `<button class="pill-btn ${plazaAll || v.tag.id ? 'on' : ''}" onclick="plazaAll=!plazaAll;render()">${html(plazaAll || !v.tag.name ? '全部分类' : v.tag.name)} ${plazaAll ? '▴' : '▾'}</button>`
    if (plazaAll) {
      return head + bar + `<div class="plaza-tags">${toggle}</div><div class="plaza-tags">${chip({ id: '', name: '全部歌单' })}</div>` + (v.groups.map(g => `<div class="plaza-group"><span>${html(g.name)}</span><div class="plaza-tags">${g.tags.map(chip).join('')}</div></div>`).join('') || '<p class="p-note">正在加载分类…</p>')
    }
    const note = l => [l.play_count && v.order !== 'songs' || !l.track_count ? l.play_count ? talkCount(l.play_count) + ' 次播放' : '' : l.track_count + ' 首', l.author].filter(Boolean).join(' · ')
    const more = { cmd: 'plaza', action: { op: v.lists.length ? 'more' : 'refresh' } }
    const end = v.loading ? '正在加载…' : v.order && v.more && !v.error ? `<p class="p-note">已排列 ${v.lists.length} 个歌单</p>` + button('加载更多并重新排列', more) : v.error ? html(v.error) + ' ' + button('重试', more) : v.more ? button('加载更多', more) : v.lists.length ? '没有更多歌单了' : '这个分类下没有歌单'
    return head + bar + `<div class="plaza-tags">${toggle}${v.hot.filter(t => t.id !== v.tag.id).map(chip).join('')}</div>`
      + `<div class="p-tiles">${v.lists.map((l, i) => tile(l.cover, i, l.name, note(l), { cmd: 'open-songlist', source: l.source, name: l.name, playlist_id: l.id }, 'library', listDay(l))).join('')}</div><div class="plaza-end">${end}</div>`
  },
  lyrics(s) {
    const p = s.playback
    const cur = p.current_track
    const i = cur ? Math.max(0, s.tracks.findIndex(t => t.id === cur.id)) : 0
    const art = playingArt(cur, i)
    const on = (label, state, cmd) => button(label, cmd, { cls: state ? 'on' : '' })
    const move = (label, delta_ms, reset) => button(label, { cmd: 'adjust-lyric-offset', delta_ms, reset }, { cls: reset && p.lyric_offset_ms ? 'on' : '' })
    const talk = s.comments
    const lines = s.lyrics_lines.map(l => `<div class="lyr-line" data-cmd="${html(JSON.stringify({ cmd: 'seek-ms', position_ms: Math.max(0, l.time_ms - p.lyric_offset_ms) }))}">${lyricWords(l)}${
      (s.options.swap_lyrics ? ['roman', 'translation'] : ['translation', 'roman']).map(k => p['show_' + k] && l[k] ? `<small>${html(l[k])}</small>` : '').join('')}</div>`).join('')
    const find = s.lyric_finder
    const view = viewNow(), panel = talk.open || find.open || s.song_key.open, singing = view === 'sing' && !panel && s.sing.lines.length > 0
    const right = singing ? `<div class="lyr-play lyr-sing"><canvas></canvas>${singKeys(s)}</div>` : talk.open ? commentPanel(talk) : find.open ? finderPanel(find) : s.song_key.open ? keyPanel(s.song_key) : lines && !['scroll', 'sing'].includes(view) ? `<div class="lyr-play" style="--lyr:${s.options.lyric_size / 100}"><canvas></canvas><div></div></div>` : lines ? `<div class="lyr-lines ${s.options.lyric_align}" style="--lyr:${s.options.lyric_size / 100}">${lines}</div>` : `<div class="lyr-none">${cur ? '这首歌暂时没有歌词' : '播放歌曲后在这里显示歌词'}${cur && find.enabled ? `<br>${button('搜索歌词', finderAct('open'))} <button class="btn" onclick="finderFile()">导入歌词文件…</button>` : ''}</div>`
    return `<div class="lyr ${phoneWords || panel ? 'words' : ''} ${singing ? 'sing' : ''}"><div class="lyr-bg" style="background:${html(art)}"></div>
      <div class="lyr-top"><button class="btn" onclick="toggleLyricsStage()">收起</button><span></span>
        ${talk.enabled ? on('评论', talk.open, { cmd: 'comments', action: { op: talk.open ? 'close' : 'open' } }) : ''}${s.video.available && s.video.ready ? on('视频', s.video.on, { cmd: 'video', action: { op: 'show', on: !s.video.on } }) : ''}${cur && find.enabled ? on('换歌词', find.open && !talk.open, finderAct(find.open ? 'close' : 'open')) : ''}${choose(view, views(), options(), 'action.settings.lyric_view')}${on('译文', p.show_translation, { cmd: 'toggle-lyric-translation' })}${on('罗马音', p.show_roman, { cmd: 'toggle-lyric-roman' })}
        ${move('-0.5', -500, false)}${move(p.lyric_offset_ms ? `${p.lyric_offset_ms / 1000} 秒` : '时间', 0, true)}${move('+0.5', 500, false)}${document.fullscreenEnabled ? '<button class="btn" onclick="fullLyrics()">全屏</button>' : ''}</div>
      <div class="lyr-body"><div class="lyr-song"><div class="lyr-art" style="background:${html(art)}" onclick="toggleLyricsStage()"></div>
        <strong>${html(cur ? cur.title : 'LX Music')}</strong><small>${html(cur ? [cur.artist, cur.album].filter(Boolean).join(' — ') : '还没有播放歌曲')}</small>${keyTag(s.song_key)}${pluginOn('lyrics.visualizer') ? '<canvas class="lyr-bars"></canvas>' : ''}</div>${right}${nowKeys(p)}</div></div>`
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
    const card = (x, i) => `<div class="set-card"><div class="set-row"><div class="p-main"><strong>${i + 1}. ${html(x.name)}${x.id === first ? '（优先）' : ''}</strong>
        <small>${html([x.version && `v${x.version.replace(/^v/i, '')}`, x.author, state(x)].filter(Boolean).join(' · '))}</small></div>
        <div class="p-actions">${button('↑', act('move', { id: x.id, delta: -1 }), { off: i === 0 })}${button('↓', act('move', { id: x.id, delta: 1 }), { off: i === d.scripts.length - 1 })}
        ${button(x.enabled ? '停用' : '启用', { cmd: 'toggle-plugin', plugin_id: x.id }, { cls: x.enabled ? '' : 'btn-accent' })}</div></div>
      ${x.platforms.length || x.local ? `<div class="p-actions">${x.platforms.map(p => `<span class="p-chip" title="${html(p.qualities.join('、'))}">${html(p.label)} <b>${html(p.qualities[0])}</b></span>`).join('')}${x.local ? '<span class="p-chip">本地歌曲 <b>歌词封面</b></span>' : ''}</div>`
        : `<span class="p-note">${html(x.description)}</span>`}
      ${x.update !== null ? `<div class="set-row"><span style="color:var(--accent)">新版本：${html(x.update || '作者发布了新版本')}</span>${/^https?:/.test(x.update_url) ? `<a class="btn" href="${html(x.update_url)}" target="_blank" rel="noreferrer noopener">打开链接</a>` : ''}</div>` : ''}
      <details><summary class="p-note">更多</summary><div class="p-actions" style="margin-top:8px">
        ${x.enabled ? button(x.id === first ? '不再优先使用' : '优先使用', { cmd: 'set-active-lx-source', source_id: x.id === first ? 'auto' : x.id }) + button('立即启动', act('start', { id: x.id })) : ''}
        ${button(x.alerts ? '不再提醒新版本' : '有新版本时提醒', act('alerts', { id: x.id, enabled: !x.alerts }))}
        <button class="btn" onclick="saveFile('what=source&id=${encodeURIComponent(x.id)}')">导出脚本…</button>
        ${x.url ? button('重新下载', { cmd: 'import-lx-source-online', url: x.url }) : ''}
        ${button('删除', { cmd: 'remove-user-plugin', plugin_id: x.id }, { ask: `删除音源「${x.name}」？脚本会移到插件目录的 .removed 文件夹。` })}</div></details></div>`
    const imports = '<button class="btn btn-accent" onclick="openOnlineModal()">从链接导入</button><button class="btn" onclick="triggerPickLxJs()">从文件导入</button>'
    const top = heading('音源', '从上往下依次询问，用第一个给出地址的', imports)
    if (!d.scripts.length) return top + '<div class="set-card p-hero"><strong>还没有自定义音源</strong><span class="p-note">导入落雪音源脚本（.js）后，可以播放各平台的完整歌曲。没有音源时只能播放免费歌曲和本地音乐。</span></div>'
    const t = d.test
    sourceWords ??= { ...t.words }
    const form = `<div class="set-card"><div class="set-row"><strong>音质测试</strong><div class="p-actions">${t.blocks.length && !t.running ? '<button class="btn" onclick="copySourceTest()">复制结果</button>' : ''}
        ${t.running ? button('停止', act('stop-test')) : '<button class="btn btn-accent" onclick="testSources([])">测试已启用的音源</button>'}</div></div>
      ${t.running ? `<span class="p-note">${html(t.now)}（${t.done} / ${t.total}）</span><progress max="${t.total}" value="${t.done}" style="width:100%"></progress>`
        : `<span class="p-note">填歌名，或「歌名 歌手」，没填的平台会跳过。会逐档请求地址并读取文件开头，核对真实音质。</span>
      <div class="p-grid">${['wy', 'tx', 'kg', 'kw', 'mg'].map(id => `<label class="p-note">${PLATFORM_NAMES[id]}<input class="p-input" style="width:100%;margin-top:4px" value="${html(sourceWords[id] || '')}" oninput="sourceWords.${id}=this.value"></label>`).join('')}</div>`}</div>`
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
      <span class="p-note">${html(!w.url ? '把歌单保存在自己的网盘或 NAS，不需要两台设备同时在线' : w.busy ? '正在同步…' : w.message || (w.last_sync ? `上次同步 ${ago(w.last_sync)}` : '尚未同步歌单'))}</span>
      ${w.url ? `<div class="p-actions">${button('立即同步', cloudAct('sync'), { cls: 'btn-accent', off: w.busy })}
        ${button('覆盖云端', cloudAct('upload'), { off: w.busy, ask: '云端的全部歌单会换成这台电脑的歌单，确定吗？' })}
        ${button('覆盖本机', cloudAct('download'), { off: w.busy, ask: '这台电脑的全部歌单会换成云端的歌单，当前歌单会先备份。确定吗？' })}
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
    const on = d.role === 'server'
    const server = `<div class="set-card"><div class="set-row"><strong>让其他设备连接这台电脑</strong>${on ? button('关闭', act('serve', { enabled: false })) : ''}</div>
      ${on && d.running ? `<div class="p-code-text">${html(d.code)}</div><span class="p-note">连接码，每台设备只需输入一次。数据以明文传输，请只在可信的网络中开启。</span>
        ${d.addresses.map(ip => `<code>http://${html(ip)}:${d.port}</code>`).join('')}<div class="p-actions">${button('更换连接码', act('refresh-code'))}</div>`
      : on ? `<span class="p-note">${html(d.message || '正在启动…')}</span>` : ''}
      ${on && d.running ? '' : `<div class="p-actions"><input id="sync-port" class="p-input" type="number" min="1" max="65535" aria-label="端口" value="${d.port}"><button class="btn btn-accent" onclick="syncServe()">开启</button></div>`}
      ${on ? d.devices.map(x => `<div class="p-row"><div class="p-main"><strong>${html(x.name)}</strong><small>${x.mobile ? '手机' : '电脑'} · ${x.connected ? '已连接' : `上次连接 ${ago(x.last)}`}</small></div>
        ${button('移除', act('remove-device', { id: x.id }), { ask: `移除「${x.name}」？再次连接需要新的连接码。` })}</div>`).join('') : ''}</div>`
    const client = `<div class="set-card"><strong>连接到另一台电脑</strong>${d.role === 'client' ? `<span class="p-note">${html(d.running && !d.message ? `已连接「${d.server}」` : d.message)}</span>` : ''}
      <div class="p-actions"><input id="sync-host" class="p-input" aria-label="地址" placeholder="http://192.168.1.10:23332" value="${html(d.host)}" style="flex:1">
      <input id="sync-code" class="p-input" inputmode="numeric" maxlength="6" autocomplete="off" aria-label="连接码" placeholder="连接码">
      <button class="btn btn-accent" onclick="syncConnect()">连接</button>${d.role === 'client' ? button('断开', act('disconnect')) : ''}</div></div>`
    const history = d.history.length ? `<div class="set-card"><strong>同步前的备份</strong>${d.history.map(k => `<div class="p-row"><div class="p-main"><strong>${html(k.reason)}</strong>
      <small>${ago(k.id)} · ${k.lists} 个歌单 · ${k.songs} 首歌曲</small></div>${button('恢复', act('restore', { id: k.id }), { ask: '恢复到这个备份？已连接的设备也会随之更改，当前内容会先备份。' })}</div>`).join('')}</div>` : ''
    return heading('设备同步', '歌单和不喜欢的歌曲在设备之间保持一致') + choice + server + client + cloud + history
  },
  accounts(s) {
    const data = s.accounts
    if (!data.enabled) return heading('平台音乐', '') + disabled('平台账号插件', 'integration.platform-accounts')
    const act = (op, args = {}) => ({ cmd: 'account', action: { op, ...args } })
    const login = data.login && data.login.stage !== 'done' ? data.login : null
    const app = login?.wechat ? '微信' : login?.label
    const state = login && {
      starting: '请稍候…', waiting: `打开手机上的${app}，扫描二维码`, scanned: '已扫码，请在手机上确认登录',
      expired: '二维码已失效，请重新获取', failed: login.message,
    }[login.stage]
    const card = login ? `<div class="set-card p-login">
      <div class="p-code">${login.image && ['waiting', 'scanned'].includes(login.stage) ? `<img alt="登录二维码" src="${html(login.image)}">` : ''}</div>
      <div><strong>${html(login.scan ? `用${app}扫码登录` : `登录${app}`)}</strong><p class="p-note">${html(state)}</p>
      <div class="p-actions">${login.scan ? button('换个二维码', act('scan', { source: login.source, wechat: login.wechat })) : ''}${button('取消', act('cancel'))}</div></div></div>` : ''
    const add = `<div class="set-card"><strong>${data.accounts.length ? '添加账号' : '登录你常用的音乐平台'}</strong>
      <div class="p-actions">${ACCOUNT_PLATFORMS.map(([id, name]) => button(name, act('scan', { source: id }), { cls: 'btn-accent' })).join('')}${button('微信登录 QQ 音乐', act('scan', { source: 'tx', wechat: true }))}</div>
      <details><summary class="p-note">粘贴 Cookie 登录</summary><div class="p-actions" style="margin-top:8px">
        <select id="cookie-source" class="p-input">${ACCOUNT_PLATFORMS.map(([id, name]) => `<option value="${id}">${name}</option>`).join('')}</select>
        <input id="cookie-text" class="p-input" type="password" autocomplete="off" placeholder="名称=值; 名称=值" style="flex:1">
        <button class="btn" onclick="pasteCookie()">登录</button></div></details></div>`
    const a = data.accounts.find(x => x.id === data.selected) || data.accounts[0]
    if (!a) return heading('平台音乐', '自己的歌单和每日推荐') + card + add
    const chips = data.accounts.map(x => button(`${x.nickname} · ${x.label}`, act('select', { id: x.id }), { cls: x.id === a.id ? 'btn-accent' : '' })).join('')
    const status = a.loading ? '正在读取歌单…' : a.error || `${a.playlists.length} 个歌单`
    return heading('平台音乐', '自己的歌单和每日推荐') + card +
      `<div class="set-card"><div class="set-row"><div class="p-actions">${chips}</div><div class="p-actions">
        ${a.daily ? button('每日推荐', act('daily', { id: a.id }), { cls: 'btn-accent', page: 'library' }) : ''}
        ${button('刷新', act('refresh', { id: a.id }))}${button('退出登录', act('logout', { id: a.id }), { ask: `退出账号「${a.nickname}」？本机保存的登录状态会删除。` })}</div></div>
        <span class="p-note">${html(status)}</span></div>
      <div class="p-tiles">${a.playlists.map((l, i) => tile(l.cover, i, l.name, `${l.count} 首`, act('open', { id: a.id, playlist: l.id }))).join('')}</div>` + add
  },
  effects(s) {
    const fx = s.effects
    const vst = (op, args = {}) => ({ cmd: 'vst3', action: { op, ...args } })
    const tabs = `<div class="plaza-bar"><div class="seg"><button class="${effectsVst ? '' : 'on'}" onclick="effectsVst=false;render()">内置音效</button><button class="${effectsVst ? 'on' : ''}" onclick="effectsVst=true;render()">VST3 效果链</button></div></div>`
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
      idle: '播放歌曲后开始', listening: `正在聆听… ${Math.round(r.progress * 12)} / 12 秒`, identifying: '正在比对曲库…', matched: '识别完成',
      uncertain: '可能是这首歌，请核对候选', 'not-found': '没有找到匹配的歌曲', failed: r.message,
    }[r.stage]
    const row = (m, kind) => `<div class="p-row">
      <div class="p-main"><strong>${html(m.title)}</strong><small>${html([m.artist, m.album, m.provider_label].filter(Boolean).join(' · '))}${m.uncertain && kind !== 'candidate' ? ' · 待确认' : ''}</small></div>
      ${button('搜索', act('search', { id: m.id }), { cls: 'btn-accent', page: 'search' })}
      ${kind === 'candidate' ? button('就是这首', act('confirm', { id: m.id })) : ''}
      ${kind === 'history' ? button('删除', act('forget', { id: m.id })) : ''}</div>`
    const section = (name, list, kind, right = '') => list.length
      ? `<div class="set-card"><div class="set-row"><strong>${name}</strong>${right}</div>${list.map(m => row(m, kind)).join('')}</div>` : ''
    return heading('听歌识曲', '声音由运行本程序的电脑采集', `<button class="btn ${r.acr_enabled ? 'btn-accent' : ''}" onclick="acrSettings()">ACRCloud 设置</button>`) +
      `<div class="set-card p-hero"><strong>${html(title)}</strong><div class="p-actions">${busy ? button('停止', act('stop'))
        : button('识别电脑声音', act('start', { mic: false }), { cls: 'btn-accent' }) + button('使用麦克风', act('start', { mic: true }))}</div></div>` +
      section('识别结果', r.result ? [r.result] : [], 'result') + section('其他候选', r.alternatives, 'candidate') +
      section('识别历史', r.history, 'history', button('清空历史', act('clear-history')))
  },
}

document.addEventListener('click', async event => {
  const target = event.target.closest('[data-cmd]')
  if (!target || target.disabled) return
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
const here = { on: localStorage.getItem('lx-sound-here') !== 'off', sound: 0, jump: 0, told: 0, blocked: false, waited: 0, titled: '' }
const speaker = document.getElementById('webAudio')
function tell(more = {}) {
  if (!here.sound) return
  here.told = performance.now()
  const report = { sound: here.sound, jump: here.jump, position: speaker.currentTime || 0, duration: Number.isFinite(speaker.duration) ? speaker.duration : 0, sounding: !speaker.paused && !speaker.seeking && speaker.readyState > 2, ...more }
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
  if (here.sound !== b.sound) {
    here.sound = b.sound
    here.jump = b.jump
    speaker.src = '/api/audio?sound=' + b.sound
    if (at > 0.3) speaker.currentTime = at
  } else if (here.jump !== b.jump) {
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
speaker.addEventListener('ended', async () => { const sound = here.sound; await tell({ ended: true, sounding: false }); chase(sound) })
speaker.addEventListener('error', async () => {
  if (!speaker.getAttribute('src')) return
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
  if (speaker.ended || speaker.error || speaker.readyState < 2 || !here.sound || !snap.playback.playing) return
  snap.playback.playing = false
  sendCmd({ cmd: 'toggle-play' })
})
for (const kind of ['pointerdown', 'keydown']) document.addEventListener(kind, () => { if (here.blocked) { here.blocked = false; playHere(); render() } }, true)
addEventListener('pagehide', () => {
  if (here.sound && !speaker.paused) navigator.sendBeacon('/api/heard', JSON.stringify({ sound: here.sound, jump: here.jump, position: speaker.currentTime, sounding: false }))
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
/** Where the sound comes from. */
const soundPlace = () => {
  const p = snap.playback, now = !p.browser ? 'host' : here.on ? 'here' : 'other'
  const items = [['here', here.blocked && now === 'here' ? '点一下开始出声' : '在这台设备出声'], ['other', '在其他打开的网页出声']]
  if (p.host_sound || now === 'host') items.unshift(['host', '在播放器所在电脑出声'])
  return `<select class="tb-select" title="声音从哪里出来" onchange="placeSound(this.value)">${items.map(([id, name]) => `<option value="${id}" ${id === now ? 'selected' : ''}>${name}</option>`).join('')}</select>`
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
  charts: '<path d="M5 20v-8M12 20V4M19 20v-11"/>',
  library: '<path d="M9 18V5l11-2v13"/><circle cx="6.500" cy="18" r="2.500"/><circle cx="17.500" cy="16" r="2.500"/>',
  search: '<circle cx="11" cy="11" r="6.500"/><path d="m16 16 4.500 4.500"/>',
  more: '<path d="M4 7h16M4 12h16M4 17h16"/>',
}
/** Tabs, and whether the player fills the screen. */
function phoneParts() {
  document.getElementById('shellRoot').classList.toggle('playing-page', page === 'lyrics')
  const tabs = document.getElementById('tabs')
  const now = { songlist: 'charts', shelf: 'library', lyrics: prevPage === 'shelf' ? 'library' : prevPage }[page] || page
  if (tabs.dataset.now === now) return
  tabs.dataset.now = now
  const items = [['home', '主页'], ['charts', '排行榜'], ['library', '资料库'], ['search', '搜索'], ['more', '更多']]
  tabs.innerHTML = items.map(([id, name]) => `<button class="${id === now ? 'on' : ''}" onclick="${id === 'more' ? 'openNav(true)' : `goTo('${id}')`}"><svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${TAB_ICONS[id]}</svg>${name}</button>`).join('')
}
/** The search box is part of the search page there. */
function phoneSearch() {
  const box = document.querySelector('.search-wrap')
  const place = narrow.matches && page === 'search' ? document.getElementById('phoneTop') : document.querySelector('.sidebar')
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
const nowKeys = p => {
  const t = p.current_track, id = t && html(JSON.stringify(t.id))
  return `<div class="now"><input type="range" min="0" max="1000" value="0" aria-label="播放进度" onchange="sendCmd({cmd:'seek',position_sec:Math.round(this.value/1000*snap.playback.duration_sec)});this.blur()">
    <div class="now-time"><span></span><span></span></div>
    <div class="now-keys"><button class="${phoneWords ? 'on' : 'dim'}" aria-label="歌词" onclick="phoneWords=!phoneWords;lyricShown=-1;render()">${NOW_ICONS.words}</button><button aria-label="上一首" onclick="sendCmd({cmd:'prev-track'})">${NOW_ICONS.prev}</button>
      <button aria-label="${p.playing ? '暂停' : '播放'}" onclick="togglePlayWebAware()">${p.playing ? NOW_ICONS.pause : NOW_ICONS.play}</button><button aria-label="下一首" onclick="sendCmd({cmd:'next-track'})">${NOW_ICONS.next}</button>
      <button class="${isKept(p) ? 'on' : 'dim'}" aria-label="收藏到…" ${t ? 'onclick="collect()"' : ''}>${isKept(p) ? NOW_ICONS.heart.replace('fill="none"', 'fill="currentColor"') : NOW_ICONS.heart}</button></div>
    <div class="now-more"><select class="tb-select" aria-label="播放模式" onchange="sendCmd({cmd:'set-playback-mode',index:+this.value});this.blur()">${snap.playback_modes.map((m, i) => `<option value="${i}" ${i === p.active_mode_idx ? 'selected' : ''}>${m}</option>`).join('')}</select>${soundPlace()}<button class="now-list" aria-label="播放列表" onclick="showQueue(true)">${LIST_ICON.replace('width="16" height="16"', 'width="24" height="24"')}</button></div></div>`
}
/** Moves with the song without drawing the page again. */
function nowFrame() {
  const bar = document.querySelector('.now input')
  if (!bar || !narrow.matches) return
  const p = snap.playback, end = p.duration_sec * 1000, at = Math.min(end || Infinity, Math.max(0, lyricTime() - (p.lyric_offset_ms || 0)))
  if (document.activeElement !== bar) bar.value = end ? at / end * 1000 : 0
  const [left, right] = document.querySelectorAll('.now-time span'), clock = ms => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, '0')}`
  const shown = end ? bar.value / 1000 * end : at
  left.textContent = clock(shown)
  right.textContent = end ? '-' + clock(end - shown) : ''
}
