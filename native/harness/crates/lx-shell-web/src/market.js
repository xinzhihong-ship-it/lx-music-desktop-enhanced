// The market of plugins, and plugins from files and addresses. What a package may do is shown before it is
// installed, to the page that asked for it.
const marketCmd = (op, args = {}) => sendCmd({ cmd: 'market', action: { op, ...args } })
const megabytes = n => n < 1024 * 100 ? `${Math.max(1, Math.round(n / 1024))} KB` : `${(n / 1048576).toFixed(1)} MB`
// `marketShow`: all plugins, those that have a new version, those that are here, or those that are not.
let marketMine = false, marketAsked = false, marketLines = false, marketShow = 'all'
let marketOrder = 'default'
const marketOrders = [['default', '默认排序'], ['downloads_7d', '近 7 天热门'], ['downloads', '累计下载'], ['updated', '最近更新'], ['name', '名称']]
const marketCompare = (a, b) => {
  if (marketOrder === 'name') return a.name.localeCompare(b.name, 'zh-CN')
  if (marketOrder === 'updated') return (b.updated || '').localeCompare(a.updated || '')
  if (marketOrder === 'downloads' || marketOrder === 'downloads_7d') {
    const delta = (b[marketOrder] ?? -1) - (a[marketOrder] ?? -1)
    return delta || (b.updated || '').localeCompare(a.updated || '') || a.id.localeCompare(b.id)
  }
  return b.update - a.update || !!a.installed - !!b.installed
}
const marketCount = (p, local) => {
  const counts = []
  if (p.downloads_7d != null) counts.push('近 7 天 ' + p.downloads_7d.toLocaleString() + ' 次')
  if (p.downloads != null) counts.push('累计 ' + p.downloads.toLocaleString() + ' 次')
  return counts.length ? (local ? '本机下载 · ' : '市场下载 · ') + counts.join(' · ') : ''
}
function openMarket() {
  marketLines = false
  setGroup('market')
  if (pluginOn('integration.plugin-market')) marketCmd('refresh', { quiet: true })
}
const marketInstall = async id => { marketMine = true; const r = await marketCmd('install', { id }); if (!r.ok) marketMine = false }
// One that wants more than before is asked about on this page.
const marketUpdate = async () => { marketMine = true; const r = await marketCmd('update-all'); if (!r.ok) marketMine = false }
const marketGone = p => sure(`删除「${p.name}」？文件会移到插件目录的 .removed 文件夹。`).then(yes => yes && sendCmd({ cmd: 'remove-user-plugin', plugin_id: p.id }))
const PLUGIN_NEWS = [['auto', '自动更新'], ['tell', '先问我'], ['off', '不检查']], SOURCE_NEWS = [['auto', '自动更新'], ['tell', '只提醒'], ['off', '不检查']]
const marketFind = id => snap.market.items.find(p => p.id === id)

const useLabel = (s, rec) => rec.asks.length && rec.enabled ? '允许…' : s.sidebar_groups.find(g => g.id === groupOf(rec.manifest))?.exclusive ? (rec.active ? '使用中' : '使用') : rec.enabled ? '已启用' : '启用'
const marketCard = (s, p, rank) => {
  const id = html(JSON.stringify(p.id)), busy = s.market.busy === p.id, rec = p.installed && s.plugins.find(x => x.manifest.id === p.id)
  const does = busy ? `<button class="btn" onclick="marketCmd('cancel')">取消</button>`
    : p.too_old ? '<button class="btn" disabled>播放器版本太旧</button>'
    : p.update ? `<button class="btn btn-accent" onclick="marketInstall(${id})">更新</button>`
    : rec ? `<button class="btn ${rec.active || rec.enabled ? 'btn-accent' : ''}" onclick="usePlugin(${id})">${useLabel(s, rec)}</button>`
    : `<button class="btn btn-accent" onclick="marketInstall(${id})">安装</button>`
  const facts = [busy ? '正在下载…' : p.update ? `${p.installed} → ${p.version}` : p.version, megabytes(p.size), p.updated].filter(Boolean).join(' · ')
  const at = p.installed ? placesOf(p.id) : []
  const count = marketCount(p, s.market.local_stats)
  return `<div class="p-card" oncontextmenu="event.preventDefault();marketMenu(${id})"><div class="p-head">${rank ? `<span class="market-rank">#${rank}</span>` : ''}<strong data-raw>${html(p.name)}</strong>${at.length ? '' : `<span class="p-badge">${html(p.kind)}</span>`}${p.update ? '<span class="p-badge new">可更新</span>' : p.installed ? INSTALLED : '<span class="p-badge not">未安装</span>'}</div>
    ${count ? `<small data-raw>${html(count)}</small>` : ''}
    ${marketShow === 'new' && p.news ? `<p><span>更新内容</span>：<span data-raw>${html(p.news)}</span></p>` : `<p data-raw>${html(p.description)}</p>`}${p.author ? `<small>作者：<span data-raw>${html(p.author)}</span></small>` : ''}<small>${html(facts)}</small>${p.programs.length && ['android', 'ios'].includes(s.system) ? '<small class="bad">要运行程序，手机和车机上用不了</small>' : ''}
    ${at.length ? `<div class="p-in"><span>所在分类</span>${at.map(g => `<button class="p-badge" title="打开这个分类" ${g.own ? 'data-raw' : ''} onclick="setGroup(${html(JSON.stringify(g.id))})">${html(g.label)}</button>`).join('')}<button class="p-move" onclick="moveMenu(${id})">移动到…</button></div>` : ''}
    <div class="p-do">${does}<button class="btn" onclick="marketAbout(${id})">详情</button><button class="icon-mini" title="更多" aria-label="更多" onclick="marketMenu(${id})">${ICONS.more}</button></div></div>`
}
function marketMenu(id) {
  const p = marketFind(id), items = [['查看详情', () => marketAbout(id)]]
  if (!p) return
  if (/^https:\/\//.test(p.homepage)) items.push(['打开主页', () => open(p.homepage, '_blank', 'noopener')])
  if (p.installed && snap.plugins.some(x => x.manifest.id === id)) items.push(placeItem(id))
  if (p.installed) items.push(null, ['重新安装', () => marketInstall(id)], ['卸载…', () => marketGone(p)])
  menu(p.name, items)
}
const facts = rows => `<dl class="facts">${rows.filter(r => r[1]).map(([name, value, raw]) => `<dt>${html(name)}</dt><dd ${raw ? 'data-raw' : ''}>${value}</dd>`).join('')}</dl>`
const listed = all => all.map(html).join('<br>')
// `*` stands for all of them.
const site = h => h === '*' ? '任何网站' : html(h)
const marketAbout = id => {
  const p = marketFind(id)
  if (p) question(`<strong data-raw>${html(p.name)}</strong><p class="p-note" data-raw>${html(p.description)}</p>${facts([
    ['版本', html(p.version), true], ['作者', html(p.author), true], ['许可证', html(p.license), true], ['更新日期', html(p.updated), true], ['更新内容', html(p.news), true],
    ['访问的网站', p.hosts.length ? p.hosts.map(site).join('<br>') : '不联网', p.hosts.length > 0 && !p.hosts.includes('*')], ['运行程序', listed(p.programs), true], ['需要播放器', html(p.player), true],
  ])}<div class="pick-end"><button class="btn btn-accent" value="go">好</button></div>`, () => true)
}

// An official plugin that was uninstalled. It is part of the player, so it is back without a download.
const awayCard = (p, kind) => {
  const m = p.manifest
  return `<div class="p-card"><div class="p-head"><strong>${html(m.name)}</strong>${kind ? `<span class="p-badge">${html(kind)}</span>` : ''}<span class="p-badge not">未安装</span></div>
    <p>${html(m.description)}</p>${m.author ? `<small>作者：<span data-raw>${html(m.author)}</span></small>` : ''}
    <div class="p-do"><button class="btn btn-accent" onclick="marketCmd('install',{id:${html(JSON.stringify(m.id))}}).then(r=>r.ok&&toast(r.message))">安装</button></div></div>`
}
const marketPage = s => {
  if (marketLines && pluginOn('integration.plugin-market')) return linesPage(s.market)
  const m = s.market, on = pluginOn('integration.plugin-market'), words = hubText.trim().toLowerCase()
  const has = all => all.join(' ').toLowerCase().includes(words), kinds = Object.fromEntries(s.sidebar_groups.map(g => [g.id, g])), offered = new Set(m.items.map(p => p.id))
  // What the market offers, and everything else that is here: what came with the player, and what the user made or brought.
  const items = m.items.filter(p => has([p.name, p.description, p.author, p.id, p.kind])).sort(marketCompare)
  const community = items.filter(p => marketShow === 'new' ? p.update : marketShow === 'all' || !p.installed === (marketShow === 'not'))
  const news = items.filter(p => p.update).length
  const ranked = marketOrder === 'downloads' || marketOrder === 'downloads_7d'
  const others = s.plugins.filter(r => !offered.has(r.manifest.id) && has([r.manifest.name, r.manifest.description, r.manifest.author, r.manifest.id, kinds[groupOf(r.manifest)]?.label])).sort((a, b) => a.built_in - b.built_in)
  const away = s.uninstalled.filter(r => has([r.manifest.name, r.manifest.description, r.manifest.author, r.manifest.id, kinds[groupOf(r.manifest)]?.label]))
  if (marketOrder === 'name') for (const list of [others, away]) list.sort((a, b) => marketCompare(a.manifest, b.manifest))
  const here = items.filter(p => p.installed).length + others.length, not = items.length - here + others.length + away.length
  const local = built => ['not', 'new'].includes(marketShow) ? [] : others.filter(r => r.built_in === built).map(r => pluginCard(s, r, kinds[groupOf(r.manifest)]?.exclusive, INSTALLED))
  const shown = [
    [marketShow === 'new' ? '有新版本' : '社区插件', marketShow === 'new' ? '可以单独更新，也可以全部更新' : '由用户制作和提交，审核后上架', community.map((p, i) => marketCard(s, p, ranked && p[marketOrder] > 0 ? i + 1 : 0))],
    ['我的插件', '自己新建或导入的，只在这台设备上', local(false)],
    ['官方插件', '随播放器提供，跟着播放器一起更新，可以卸载和装回', [...['here', 'new'].includes(marketShow) ? [] : away.map(r => awayCard(r, kinds[groupOf(r.manifest)]?.label)), ...local(true)]],
  ].filter(part => part[2].length)
  const stats = !ranked ? '' : (m.local_stats ? '本机统计 · 仅计通过校验的社区插件下载，含更新' : '市场统计 · 仅统计社区插件') + (community.some(p => p[marketOrder] > 0) ? '' : ' · 暂无可排名的下载记录')
  const tabs = `<div class="market-tools"><div class="seg market-seg" aria-label="安装情况">${[['all', '全部', here + not], ...news || marketShow === 'new' ? [['new', '可更新', news]] : [], ['here', '已安装', here], ['not', '未安装', not]].map(([id, label, n]) => `<button class="${id === marketShow ? 'on' : ''}" onclick="marketShow='${id}';render()"><span>${label}</span> <small data-raw>${n}</small></button>`).join('')}</div>
    <select class="btn" aria-label="插件排序" onchange="marketOrder=this.value;render()">${marketOrders.map(([key, text]) => `<option value="${key}" ${marketOrder === key ? 'selected' : ''}>${text}</option>`).join('')}</select></div>${stats ? `<p class="p-note">${stats}</p>` : ''}`
  const actions = `<button class="btn btn-accent" onclick="marketImport()">导入…</button>${on ? `<button class="btn" ${m.state === 'loading' ? 'disabled' : ''} onclick="marketCmd('check')">${m.state === 'loading' ? '正在检查…' : '检查更新'}</button><button class="btn" title="下载插件走哪条线路" onclick="openLines()">线路${m.by ? `：<span ${m.lines.some(l => l.name === m.by && !l.own) ? '' : 'data-raw'}>${html(m.by)}</span>` : ''}</button><button class="btn" title="更多" onclick="marketMore()">更多</button>` : ''}`
  const waits = m.waiting && !marketMine ? `<div class="set-card"><div class="set-row"><span data-raw>${html(m.waiting.plugins.map(p => p.name).join('、'))}</span><button class="btn btn-accent" onclick="marketMine=true;marketAsk()">查看并安装…</button></div></div>` : ''
  const link = m.busy && !marketFind(m.busy) ? `<div class="set-card"><div class="set-row"><span>正在下载插件…</span><button class="btn" onclick="marketCmd('cancel')">取消</button></div></div>` : ''
  const fresh = m.updating ? `<div class="set-card"><div class="set-row"><span>正在更新插件，还剩 ${m.updating} 个</span><button class="btn" onclick="marketCmd('cancel')">取消</button></div></div>`
    : m.updates && m.state === 'ready' ? `<div class="set-card"><div class="set-row"><span>${m.updates} 个插件有新版本</span><span class="p-actions">${marketShow === 'new' ? '' : `<button class="btn" onclick="marketShow='new';render()">查看</button>`}<button class="btn btn-accent" onclick="marketUpdate()">全部更新</button></span></div></div>` : ''
  let body = ''
  if (!on) body = disabled('插件市场', 'integration.plugin-market')
  else if (m.state === 'failed') body = `<div class="set-card"><div class="set-row"><span>${m.address ? '连不上这个插件市场' : '插件市场还没有开放，或者暂时连不上'}</span><span class="p-actions"><button class="btn" onclick="openLines()">换线路…</button><button class="btn btn-accent" onclick="marketCmd('refresh')">重试</button></span></div><p class="p-note" style="margin:0 0 10px">${html(m.error)}</p></div>`
  else if (m.state === 'ready') body = shown.length ? '' : `<p class="p-note">${words ? '没有找到这样的插件' : marketShow === 'new' ? '插件都是最新的' : '市场里的插件都已经安装了'}</p>`
  else body = '<p class="p-note">正在读取插件市场…</p>'
  return `<div class="page-h1"><span>${html(m.name)}</span><span class="p-actions">${actions}</span></div>
    <p class="p-note" style="margin:-4px 0 16px">安装前会写明插件访问哪些网站、要不要运行程序。脚本运行在播放器的沙盒里，接触不到文件和系统；要运行程序的，由你决定允不允许</p>${waits}${link}${on ? fresh : ''}${on ? tabs : ''}${body}${on && shown.length ? shown.map(([name, note, cards]) => `<div class="market-part"><strong>${name}</strong><small data-raw>${cards.length}</small><span>${note}</span></div><div class="p-grid">${cards.join('')}</div>`).join('') : ''}`
}
// The ways to files on GitHub. Which of them work differs from network to network, so the user has the last word.
function openLines() {
  setGroup('market')
  marketLines = true; render()
  if (snap.market.lines.every(l => !l.state)) marketCmd('test-lines')
}
const lineState = l => l.state === 'testing' ? '正在测试…' : l.state === 'ok' ? `${l.ms} 毫秒` : l.state === 'failed' ? '连不上' : ''
const linesPage = m => {
  const cmd = (op, args) => html(JSON.stringify({ cmd: 'market', action: { op, ...args } }))
  const one = l => `<div class="s-row line-row ${l.on ? '' : 'off'}"><div><span ${l.own ? 'data-raw' : ''}>${html(l.name)}</span><small data-raw title="${html(l.error)}">${html(l.address)}</small></div>
    <div class="p-actions"><small class="${l.state}">${lineState(l)}</small>${l.own ? `<button class="btn" onclick="lineGone(${html(JSON.stringify(l.address))})">删除</button>` : ''}<button class="btn ${l.first ? 'btn-accent' : ''}" aria-pressed="${l.first}" title="总是先试这一条" data-cmd="${cmd('first-line', { address: l.first ? '' : l.address })}">优先</button>
      <input type="checkbox" class="switch" aria-label="使用这条线路" ${l.on ? 'checked' : ''} onchange="lineOn(this,${html(JSON.stringify(l.address))})"></div></div>`
  const own = m.lines.filter(l => l.own), testing = m.lines.some(l => l.state === 'testing')
  return `<div class="page-h1"><span>下载线路</span><span class="p-actions"><button class="btn btn-accent" onclick="lineNew()">添加线路…</button><button class="btn" ${testing ? 'disabled' : ''} onclick="marketCmd('test-lines')">${testing ? '正在测速…' : '测速'}</button><button class="btn" data-back onclick="marketLines=false;render()">完成</button></span></div>
    <p class="p-note" style="margin:-4px 0 16px">插件市场放在 GitHub 上。连不上时自动换下面的镜像站，哪条先通就用哪条${m.by ? `<br><span>现在走「${html(m.by)}」</span>` : ''}</p>
    ${own.length ? `<div class="s-head">我添加的</div><div class="s-card">${own.map(one).join('')}</div>` : ''}<div class="s-head">内置</div><div class="s-card">${m.lines.filter(l => !l.own).map(one).join('')}</div>
    <p class="p-note" style="margin-top:14px">镜像站由别人运营，随时可能失效。插件列表也从线路上读取，所以只添加你信任的镜像站。</p>`
}
const lineGone = address => sure('删除这条线路？').then(yes => yes && marketCmd('remove-line', { address }))
const lineOn = (box, address) => marketCmd('switch-line', { address, on: box.checked }).then(r => { if (!r.ok) box.checked = !box.checked })
async function lineNew() {
  const said = await askAll('添加线路', '粘贴 GitHub 镜像站的网址就行，例如 https://ghproxy.net 或 https://cdn.jsdmirror.com/gh。也可以用 {url}，或者 {repo}、{ref} 和 {path} 写出地址的样子。', [['镜像站的网址', '', 'text', 'https://…']], '添加')
  if (!said?.[0]) return
  const r = await marketCmd('add-line', { address: said[0] })
  if (r.ok) toast(r.message)
}
function marketMore() {
  const m = snap.market
  menu('插件市场', [
    ['提交我的插件…', () => marketSubmit()],
    ['下载线路…', () => openLines()],
    ['插件有新版本时…', () => menu('插件有新版本时', PLUGIN_NEWS.map(([id, label]) => [label + (snap.options.plugin_update === id ? '　✓' : ''), () => sendCmd({ cmd: 'options', action: { op: 'set', settings: { plugin_update: id } } })]))],
    ['更换市场地址…', async () => { const url = await ask('市场地址，一个 index.json 的网址。留空用默认的市场', m.address, 'placeholder="https://…/index.json"'); if (url !== null && url.trim() !== m.address) { const r = await marketCmd('address', { url }); if (r.ok) toast(r.message) } }],
    ...(m.address ? [['换回默认的市场', () => marketCmd('address', { url: '' })]] : []),
  ])
}

/** The category of the user that what comes from a file is put into, and the plugins there were before. */
let fileInto = null
function pluginFile(group = '') {
  chooseFile(onPhone() ? '' : '.lxplugin,.zip,.json,.js', file => {
    fileInto = snap.sidebar_groups.some(g => g.own && g.id === group) ? { group, before: new Set(snap.plugins.map(p => p.manifest.id)), named: [] } : null
    marketFile(file)
  })
}
async function putInto() {
  const to = fileInto
  fileInto = null
  if (!to) return
  const news = snap.plugins.map(p => p.manifest.id).filter(id => !to.before.has(id) || to.named.includes(id))
  for (const plugin_id of news) await categoryCmd('put', { id: to.group, plugin_id, on: true })
}
// Files are sent by the page, so it works from a phone as well.
function marketImport() {
  menu('导入插件', [
    ['从文件…', () => pluginFile()],
    ['从网址…', async () => {
      const url = (await ask('插件包或音源脚本的网址', '', 'inputmode="url" placeholder="https://…/plugin.lxplugin"'))?.trim()
      if (!url) return
      marketMine = true
      const r = await marketCmd('import', { url })
      if (!r.ok) marketMine = false; else toast('正在下载插件…')
    }],
  ])
}
async function marketFile(file) {
  marketMine = true
  const d = await fetch(`/api/upload-plugin?name=${encodeURIComponent(file.name)}&have=${have()}`, { method: 'POST', body: file }).then(r => r.json()).catch(() => ({ ok: false, error: '文件太大或无法读取' }))
  // A source that is only a script is there at once.
  if (!d.ok || !d.snapshot?.market.waiting) { marketMine = false; toast(d.ok ? d.message : d.error) }
  if (d.snapshot) { ++revision; take(d.snapshot); render() }
  if (!d.ok) fileInto = null
  else if (!d.snapshot?.market.waiting) putInto()
}

/** Asks about the package that waits. Called with every drawing. */
function marketAsk() {
  const w = snap.market.waiting
  if (!w || !marketMine || marketAsked) return
  marketAsked = true
  if (fileInto) fileInto.named = w.plugins.map(p => p.id)
  const one = w.plugins.length === 1 && w.plugins[0], news = w.plugins.every(p => p.replaces)
  const about = p => `${one ? '' : `<h4 data-raw>${html(p.name)} ${html(p.version)}</h4>`}${p.description ? `<p class="p-note" data-raw>${html(p.description)}</p>` : ''}${facts([
    ['来自', w.checked ? '' : html(w.from), true], ['版本', html(p.replaces ? `${p.replaces} → ${p.version}` : p.version), true], ['作者', html(p.author), true], ['分类', html(p.kind)],
    ['访问的网站', p.hosts.length ? p.hosts.map(h => site(h) + (p.new_hosts.includes(h) ? ' <em>新增</em>' : '')).join('<br>') : '不联网'],
    ['额外的权限', listed(p.commands), true],
    ['运行程序', p.programs.length ? `<span class="warn">${listed(p.programs)}</span>` : ''],
  ])}${p.programs.length ? '<p class="p-note">程序能读写你的文件，也能上网。装好后还要你再允许一次才会运行。</p>' : ''}`
  const head = one ? `${news ? '更新' : '安装'}「${html(one.name)}」？` : `安装这 ${w.plugins.length} 个插件？`
  const from = w.checked ? '内容与市场登记的一致。' : '这个插件不是从市场来的，没有人审核过。只安装你信任的来源。'
  question(`<strong>${head}</strong><div class="arrived">${w.plugins.map(about).join('')}${facts([['大小', html(megabytes(w.size)), true]])}${w.notes.map(n => `<p class="p-note warn">${html(n)}</p>`).join('')}</div><p class="p-note">${from}${w.plugins.some(p => p.chosen_later && !p.replaces) ? ' 装好后在插件中心选用。' : ''}</p>${ends(news ? '更新' : '安装')}`, () => true).then(async yes => {
    const r = await marketCmd(yes ? 'confirm' : 'cancel')
    marketAsked = false
    marketMine = snap.market.updating > 0
    if (yes && r.ok) { toast(r.message); putInto() } else fileInto = null
  })
}

// A plugin as one file, to give to others or to hand in.
const savePlugin = id => { const a = document.createElement('a'); a.href = '/api/plugin-package?id=' + encodeURIComponent(id); a.download = ''; a.click() }
const canPack = p => !p.built_in
/** What others see before they install it. False if the user left. */
async function pluginInfo(id, yes = '保存') {
  const at = await sendCmd({ cmd: 'fork-plugin-for-edit', plugin_id: id })
  if (!at.ok) return false
  const f = await (await fetch('/api/plugin-file?path=' + encodeURIComponent(at.message))).json()
  if (!f.ok) { toast(f.error); return false }
  const m = JSON.parse(f.content)
  const said = await askAll('插件资料', '别人安装前会看到这些', [['名称', m.name], ['作者', m.author === 'User' ? '' : m.author, 'text', '你的名字或网名'], ['说明', /^用户新建插件/.test(m.description) ? '' : m.description, 'text', '它做什么，一两句话'], ['版本', m.version, 'text', '更新时要改大，例如 1.0.1']], yes)
  if (!said) return false
  const [name, author, description, version] = said
  if (!name || !/\d/.test(version)) { toast('请填写名称和版本，版本里要有数字'); return false }
  const r = await sendCmd({ cmd: 'save-user-plugin', relative_path: at.message, content: JSON.stringify({ ...m, name, author, description, version }, null, 2) + '\n' })
  if (r.ok && yes === '保存') toast('已保存，立即生效')
  return r.ok
}
const checkOf = async id => { const r = await (await fetch('/api/plugin-check?id=' + encodeURIComponent(id))).json(); if (!r.ok) toast(r.error); return r.ok && r.check }
const checkHtml = c => { const part = (name, all, cls) => all.length ? `<h4>${name}</h4><ul class="checked ${cls}">${all.map(t => `<li>${html(t)}</li>`).join('')}</ul>` : ''
  return `${part('要先改好', c.problems, 'bad')}${part('建议', c.advice, '')}${c.problems.length || c.advice.length ? '' : '<p>没有发现问题</p>'}<p class="p-note">${c.files} 个文件，共 ${megabytes(c.size)}</p>` }
async function checkPlugin(id) {
  const c = await checkOf(id), name = snap.plugins.find(p => p.manifest.id === id)?.manifest.name
  if (c) question(`<strong>检查「${html(name)}」</strong><div class="arrived">${checkHtml(c)}</div><div class="pick-end"><button class="btn btn-accent" value="go">好</button></div>`, () => true)
}
async function marketSubmit(id) {
  const own = snap.plugins.filter(canPack), where = snap.market.submit
  if (!id && !own.length) return showText('还没有可以提交的插件', '先在插件中心新建一个插件，或者导入一个插件、音源。')
  if (!id) return menu('提交哪个插件', own.map(p => [p.manifest.name, () => marketSubmit(p.manifest.id)]))
  let p = snap.plugins.find(p => p.manifest.id === id)
  // Nobody installs something without a name and a word about it.
  if (groupOf(p.manifest) !== 'source' && (!p.manifest.author || p.manifest.author === 'User' || !p.manifest.description || /^用户新建插件/.test(p.manifest.description)) && !await pluginInfo(id, '下一步')) return
  const c = await checkOf(id)
  if (!c) return
  p = snap.plugins.find(p => p.manifest.id === id) || p
  const yes = await question(`<strong>把「${html(p.manifest.name)}」提交到插件市场</strong><ol class="steps"><li>点「下载插件包」，得到一个 .lxplugin 文件</li><li>${where ? '在打开的 GitHub 页面登录，把文件拖进去，填一句说明，点 Propose changes' : '这个市场没有开放提交，可以把文件直接发给别人，用「导入」安装'}</li>${where ? '<li>自动检查通过、有人看过之后就会上架</li>' : ''}</ol>${c.problems.length || c.advice.length ? `<div class="arrived">${checkHtml(c)}</div>` : ''}<p class="p-note">插件、音源、主题，什么都可以提交。插件包里是脚本和清单，不含你的设置和账号。上架后所有人都能看到脚本，里面如果有只属于你的密钥，先删掉再交。</p>${ends('下载插件包')}`, () => true)
  if (!yes) return
  savePlugin(id)
  if (/^https:\/\//.test(where)) open(where, '_blank', 'noopener')
}
