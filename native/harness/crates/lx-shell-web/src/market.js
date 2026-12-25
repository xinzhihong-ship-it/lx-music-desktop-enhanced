// The market of plugins, and plugins from files and addresses. What a package may do is shown before it is
// installed, to the page that asked for it.
const marketCmd = (op, args = {}) => sendCmd({ cmd: 'market', action: { op, ...args } })
const megabytes = n => n < 1024 * 100 ? `${Math.max(1, Math.round(n / 1024))} KB` : `${(n / 1048576).toFixed(1)} MB`
let marketMine = false, marketAsked = false
function openMarket() {
  setGroup('market')
  if (pluginOn('integration.plugin-market')) marketCmd('refresh', { quiet: true })
}
const marketInstall = async id => { marketMine = true; const r = await marketCmd('install', { id }); if (!r.ok) marketMine = false }
const marketGone = p => sure(`删除「${p.name}」？文件会移到插件目录的 .removed 文件夹。`).then(yes => yes && sendCmd({ cmd: 'remove-user-plugin', plugin_id: p.id }))
const marketFind = id => snap.market.items.find(p => p.id === id)

const marketCard = (s, p) => {
  const id = html(JSON.stringify(p.id)), busy = s.market.busy === p.id
  const does = busy ? `<button class="btn" onclick="marketCmd('cancel')">取消</button>`
    : p.too_old ? '<button class="btn" disabled>播放器版本太旧</button>'
    : p.update ? `<button class="btn btn-accent" onclick="marketInstall(${id})">更新</button>`
    : p.installed ? '<button class="btn" disabled>已安装</button>'
    : `<button class="btn btn-accent" onclick="marketInstall(${id})">安装</button>`
  const facts = [busy ? '正在下载…' : p.update ? `${p.installed} → ${p.version}` : p.version, p.author, megabytes(p.size), p.updated].filter(Boolean).join(' · ')
  return `<div class="p-card" oncontextmenu="event.preventDefault();marketMenu(${id})"><div class="p-head"><strong data-raw>${html(p.name)}</strong><span class="p-badge">${html(p.kind)}</span></div>
    <p data-raw>${html(p.description)}</p><small>${html(facts)}</small>
    <div class="p-do">${does}<button class="btn" onclick="marketAbout(${id})">详情</button><button class="icon-mini" title="更多" aria-label="更多" onclick="marketMenu(${id})">${ICONS.more}</button></div></div>`
}
function marketMenu(id) {
  const p = marketFind(id), items = [['查看详情', () => marketAbout(id)]]
  if (!p) return
  if (/^https:\/\//.test(p.homepage)) items.push(['打开主页', () => open(p.homepage, '_blank', 'noopener')])
  if (p.installed) items.push(null, ['重新安装', () => marketInstall(id)], ['卸载…', () => marketGone(p)])
  menu(p.name, items)
}
const facts = rows => `<dl class="facts">${rows.filter(r => r[1]).map(([name, value, raw]) => `<dt>${html(name)}</dt><dd ${raw ? 'data-raw' : ''}>${value}</dd>`).join('')}</dl>`
const listed = all => all.map(html).join('<br>')
const marketAbout = id => {
  const p = marketFind(id)
  if (p) question(`<strong data-raw>${html(p.name)}</strong><p class="p-note" data-raw>${html(p.description)}</p>${facts([
    ['版本', html(p.version), true], ['作者', html(p.author), true], ['许可证', html(p.license), true], ['更新日期', html(p.updated), true], ['更新内容', html(p.news), true],
    ['访问的网站', p.hosts.length ? listed(p.hosts) : '不联网', p.hosts.length > 0], ['运行程序', listed(p.programs), true], ['需要播放器', html(p.player), true],
  ])}<div class="pick-end"><button class="btn btn-accent" value="go">好</button></div>`, () => true)
}

const marketPage = s => {
  const m = s.market, on = pluginOn('integration.plugin-market'), words = hubText.trim().toLowerCase()
  const items = m.items.filter(p => [p.name, p.description, p.author, p.id, p.kind].join(' ').toLowerCase().includes(words)).sort((a, b) => b.update - a.update)
  const actions = `<button class="btn btn-accent" onclick="marketImport()">导入…</button>${on ? `<button class="btn" onclick="marketCmd('refresh')">刷新</button><button class="btn" title="更多" onclick="marketMore()">更多</button>` : ''}`
  const waits = m.waiting && !marketMine ? `<div class="set-card"><div class="set-row"><span data-raw>${html(m.waiting.plugins.map(p => p.name).join('、'))}</span><button class="btn btn-accent" onclick="marketMine=true;marketAsk()">查看并安装…</button></div></div>` : ''
  const link = m.busy && !marketFind(m.busy) ? `<div class="set-card"><div class="set-row"><span>正在下载插件…</span><button class="btn" onclick="marketCmd('cancel')">取消</button></div></div>` : ''
  let body = ''
  if (!on) body = disabled('插件市场', 'integration.plugin-market')
  else if (items.length) body = `<div class="p-grid">${items.map(p => marketCard(s, p)).join('')}</div>`
  else if (m.state === 'failed') body = `<div class="set-card"><div class="set-row"><span>${m.address ? '连不上这个插件市场' : '插件市场还没有开放，或者暂时连不上'}</span><button class="btn" onclick="marketCmd('refresh')">重试</button></div><p class="p-note" style="margin:0 0 10px">${html(m.error)}</p></div>`
  else if (m.state === 'ready') body = `<p class="p-note">${words ? '没有找到这样的插件' : '这个市场里还没有插件'}</p>`
  else body = '<p class="p-note">正在读取插件市场…</p>'
  return `<div class="page-h1"><span>${html(m.name)}</span><span class="p-actions">${actions}</span></div>
    <p class="p-note" style="margin:-4px 0 16px">安装前会写明插件访问哪些网站、要不要运行程序。插件运行在播放器的沙盒里，接触不到文件和系统</p>${waits}${link}${body}`
}
function marketMore() {
  const m = snap.market
  menu('插件市场', [
    ['提交我的插件…', () => marketSubmit()],
    ['更换市场地址…', async () => { const url = await ask('市场地址，一个 index.json 的网址。留空用默认的市场', m.address, 'placeholder="https://…/index.json"'); if (url !== null && url.trim() !== m.address) { const r = await marketCmd('address', { url }); if (r.ok) toast(r.message) } }],
    ...(m.address ? [['换回默认的市场', () => marketCmd('address', { url: '' })]] : []),
  ])
}

// Files are sent by the page, so it works from a phone as well.
function marketImport() {
  menu('导入插件', [
    ['从文件…', () => {
      const input = document.createElement('input')
      input.type = 'file'
      if (!onPhone()) input.accept = '.lxplugin,.zip,.json'
      input.onchange = () => input.files[0] && marketFile(input.files[0])
      input.click()
    }],
    ['从网址…', async () => {
      const url = (await ask('插件包的网址', '', 'inputmode="url" placeholder="https://…/plugin.lxplugin"'))?.trim()
      if (!url) return
      marketMine = true
      const r = await marketCmd('import', { url })
      if (!r.ok) marketMine = false; else toast('正在下载插件…')
    }],
  ])
}
async function marketFile(file) {
  marketMine = true
  const d = await (await fetch(`/api/upload-plugin?name=${encodeURIComponent(file.name)}&have=${have()}`, { method: 'POST', body: file })).json().catch(() => ({ ok: false, error: '文件太大或无法读取' }))
  if (!d.ok) { marketMine = false; toast(d.error) }
  if (d.snapshot) { ++revision; take(d.snapshot); render() }
}

/** Asks about the package that waits. Called with every drawing. */
function marketAsk() {
  const w = snap.market.waiting
  if (!w || !marketMine || marketAsked) return
  marketAsked = true
  const one = w.plugins.length === 1 && w.plugins[0], news = w.plugins.every(p => p.replaces)
  const about = p => `${one ? '' : `<h4 data-raw>${html(p.name)} ${html(p.version)}</h4>`}${p.description ? `<p class="p-note" data-raw>${html(p.description)}</p>` : ''}${facts([
    ['来自', w.checked ? '' : html(w.from), true], ['版本', html(p.replaces ? `${p.replaces} → ${p.version}` : p.version), true], ['作者', html(p.author), true], ['分类', html(p.kind)],
    ['访问的网站', p.hosts.length ? p.hosts.map(h => html(h) + (p.new_hosts.includes(h) ? ' <em>新增</em>' : '')).join('<br>') : '不联网'],
    ['额外的权限', listed(p.commands), true],
    ['运行程序', p.programs.length ? `<span class="warn">${listed(p.programs)}</span>` : ''],
  ])}${p.programs.length ? '<p class="p-note">程序能读写你的文件，也能上网。装好后还要你再允许一次才会运行。</p>' : ''}`
  const head = one ? `${news ? '更新' : '安装'}「${html(one.name)}」？` : `安装这 ${w.plugins.length} 个插件？`
  const from = w.checked ? '内容与市场登记的一致。' : '这个插件不是从市场来的，没有人审核过。只安装你信任的来源。'
  question(`<strong>${head}</strong><div class="arrived">${w.plugins.map(about).join('')}</div><p class="p-note">${from}${w.plugins.some(p => p.chosen_later && !p.replaces) ? ' 装好后在插件中心选用。' : ''}</p>${ends(news ? '更新' : '安装')}`, () => true).then(async yes => {
    const r = await marketCmd(yes ? 'confirm' : 'cancel')
    marketMine = marketAsked = false
    if (yes && r.ok) toast(r.message)
  })
}

// A plugin as one file, to give to others or to hand in.
const savePlugin = id => { const a = document.createElement('a'); a.href = '/api/plugin-package?id=' + encodeURIComponent(id); a.download = ''; a.click() }
const canPack = p => !p.built_in && groupOf(p.manifest) !== 'source'
async function marketSubmit(id) {
  const own = snap.plugins.filter(canPack), where = snap.market.submit
  if (!id && !own.length) return showText('还没有可以提交的插件', '先在插件中心新建一个插件，或者导入一个。')
  if (!id) return menu('提交哪个插件', own.map(p => [p.manifest.name, () => marketSubmit(p.manifest.id)]))
  const p = snap.plugins.find(p => p.manifest.id === id)
  const yes = await question(`<strong>把「${html(p.manifest.name)}」提交到插件市场</strong><ol class="steps"><li>点「下载插件包」，得到一个 .lxplugin 文件</li><li>${where ? '在打开的 GitHub 页面登录，把文件拖进去，填一句说明，点 Propose changes' : '这个市场没有开放提交，可以把文件直接发给别人，用「导入」安装'}</li>${where ? '<li>自动检查通过、有人看过之后就会上架</li>' : ''}</ol><p class="p-note">插件包里是脚本和清单，不含你的设置和账号。脚本里如果写了密钥，请先删掉。</p>${ends('下载插件包')}`, () => true)
  if (!yes) return
  savePlugin(id)
  if (/^https:\/\//.test(where)) open(where, '_blank', 'noopener')
}
