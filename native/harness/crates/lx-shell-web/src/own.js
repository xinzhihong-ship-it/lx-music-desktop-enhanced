// What the plugins of the user add to the interface and change in it. The page is drawn as always; afterwards the
// names in it are looked up and what a plugin wants is done to them. Nothing else has to know about it, so whatever
// is added to the player later can be changed as well.
const Own = (() => {
  const STEP = /\s*[›>]\s*/
  const PLACES = { side: ['侧栏', '侧边栏'], foot: ['左下角', '侧栏底部'], bar: ['播放栏'], lyrics: ['歌词', '歌词页'], home: ['主页'], song: ['歌曲菜单'], list: ['歌单菜单'] }
  const PAGE_WORDS = { home: ['主页'], songlist: ['歌单广场'], charts: ['排行榜'], library: ['歌单', '我的曲库'], shelf: ['我的曲库'], search: ['搜索'], accounts: ['平台音乐'], downloads: ['下载管理'], effects: ['音效'], recognize: ['听歌识曲'], sync: ['设备同步'], sources: ['音源'], settings: ['设置'], lyrics: ['歌词', '歌词页'], plugins: ['插件中心'] }
  const UNITS = '.nav-item, .s-row, .set-row, .s-head, .p-tile, .part[data-part], button, select, input, textarea, a, label, summary, .page-h1 > span:first-child, .sec-h2, .shelf-card, .p-note, .lcd-art, .seg, [data-cmd], [onclick]:not([onclick="event.stopPropagation()"])'
  const NOT = '[data-own], #toast, #jobs, .drawer, #createModal, #onlineSourceModal, .own-page'
  // A plugin that spoils everything can always be left out: the address with ?safe.
  const safe = new URLSearchParams(location.search).has('safe')
  const way = what => what.split(STEP).map(s => s.trim()).filter(Boolean)
  const shapes = new Map()
  const fits = (pattern, name) => {
    if (!pattern.includes('*')) return pattern === name
    if (!shapes.has(pattern)) shapes.set(pattern, new RegExp('^' + pattern.split('*').map(p => p.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('[^]*') + '$'))
    return shapes.get(pattern).test(name)
  }
  const placeOf = at => Object.keys(PLACES).find(id => id === at || PLACES[id].includes(at))

  // Names as they were written, whatever the language of the page and whoever changed them.
  const renamed = new WeakMap()
  const textOf = el => {
    let out = ''
    const walk = document.createTreeWalker(el, 5, { acceptNode: n => n.nodeType === 1 && (n.matches('small, svg, .p-note, .nav-cnt, b, output, select, input, [data-own]')) ? 2 : 1 })
    for (let n = walk.nextNode(); n; n = walk.nextNode()) if (n.nodeType === 3) out += plain(n)
    return out.trim().replace(/\s+/g, ' ')
  }
  const nameNode = el => el.matches('.home-part') ? el.querySelector('.sec-h2') : el.matches('.part, .seg') ? null : el.matches('.s-row') ? el.querySelector('span') : el.matches('.set-row') ? el.querySelector(':scope > span:not(.p-actions), :scope > strong') || el.querySelector('span, strong') : el.matches('select, input, textarea') ? el.closest('label') : el.matches('.nav-item') ? el.querySelector('.nav-left > span:last-child') || el.querySelector('span') : el.matches('.p-tile, .shelf-card') ? el.querySelector('strong') : el
  const namesOf = el => {
    const is = renamed.get(el), out = []
    if (el.matches('.part')) return [PART_NAMES[el.dataset.part]].filter(Boolean)
    const node = nameNode(el), t = node ? textOf(node) : ''; if (t) out.push(t)
    for (const key of ['title', 'aria-label', 'placeholder']) { const t = plainOf(el, key); if (t) out.push(t.trim()) }
    return is ? out.map(t => t === is.now ? is.was : t) : out
  }
  const headOf = card => { let e = card; while (e && !e.matches('.s-head')) e = e.previousElementSibling; return e }
  // Everything that has a name: what can be used, and every other text the player writes. Songs, lyrics and what
  // people wrote are not of the player.
  const CONTENT = '.track-row, .lyr-lines, .talk-item, [data-raw], script, style, option, svg'
  const named = () => {
    const out = new Set(document.querySelectorAll(UNITS)), texts = document.createTreeWalker(document.body, 5, { acceptNode: n => n.nodeType === 1 && n.matches(CONTENT + ', ' + NOT) ? 2 : 1 })
    for (let n = texts.nextNode(); n; n = texts.nextNode()) {
      if (n.nodeType !== 3 || !n.data.trim()) continue
      const el = n.parentElement, unit = el.closest(UNITS)
      if (!unit || !nameNode(unit)?.contains(el)) out.add(el)
    }
    return [...out].filter(el => el !== document.body && !el.closest(NOT) && !(page === 'plugins' && el.closest('#stage')))
  }
  // What it stands in: the page, the group, the row, the bar, the menu.
  const inside = el => {
    const out = [], add = (...names) => out.push(...names.filter(Boolean))
    if (el.closest('.side-foot')) add(...PLACES.foot)
    if (el.closest('.sidebar')) add(...PLACES.side)
    if (el.closest('.topbar, #audioBar, #fullBar')) add(...PLACES.bar)
    const part = el.parentElement?.closest('.part'); if (part) add(PART_NAMES[part.dataset.part])
    const row = el.parentElement?.closest('.s-row, .set-row'); if (row) add(...namesOf(row))
    const card = el.closest('.s-card'), head = card ? headOf(card) : null; if (head) add(...namesOf(head))
    if (el.closest('#stage')) {
      add(...(PAGE_WORDS[page] || []), page)
      if (page === 'settings') { const tab = document.querySelector('#stage .seg button.on'); if (tab) add(textOf(tab)) }
      if (page === 'library') add(snap.active_playlist_title)
      const title = document.querySelector('#stage .page-h1 > span'); if (title) add(textOf(title))
    }
    if (el.closest('#queuePanel')) add('播放列表')
    const box = el.closest('dialog'); if (box) { const t = box.querySelector('strong, .menu-title'); add('对话框', t && textOf(t)) }
    return out
  }
  const givesCommand = (el, cmd) => {
    if (el.dataset.cmd) try { if (JSON.parse(el.dataset.cmd).cmd === cmd) return true } catch {}
    if (el.dataset.send) try { if (JSON.parse(el.dataset.send).cmd === cmd) return true } catch {}
    const code = (el.getAttribute('onclick') || '') + (el.getAttribute('onchange') || '')
    return code.includes(`cmd:'${cmd}'`)
  }
  const means = (what, el, names) => {
    if (what.startsWith('command:')) return givesCommand(el, what.slice(8).trim())
    const steps = way(what), last = steps.pop()
    if (!last || !names.some(n => fits(last, n))) return false
    if (!steps.length) return true
    const around = inside(el)
    return steps.every(s => around.some(a => fits(s, a)))
  }

  // Everything that was done, so that it can be taken back when the plugins change their minds.
  let undo = [], most = 4000, version = '', done = new WeakMap()
  const later = (el, run) => { run.el = el; undo.push(run) }
  const does = (el, key) => { const all = done.get(el) || new Set(); if (all.has(key)) return true; all.add(key); done.set(el, all); return false }
  const back = () => {
    for (const run of undo.reverse()) run()
    undo = []; done = new WeakMap()
    document.querySelectorAll('[data-own-entry]').forEach(e => e.remove())
    const stage = document.getElementById('stage'); stage.lastPage = null
    for (const p of Object.values(pieces)) p.shown = null
  }
  const gone = el => { if (!('ownGone' in el.dataset)) { el.dataset.ownGone = ''; later(el, () => delete el.dataset.ownGone) } }
  const setText = (el, name) => {
    const node = nameNode(el), all = []
    if (!node) return false
    const walk = document.createTreeWalker(node, 5, { acceptNode: n => n.nodeType === 1 && n.matches('small, svg, .p-note, .nav-cnt, b, output, select, input') ? 2 : 1 })
    for (let n = walk.nextNode(); n; n = walk.nextNode()) if (n.nodeType === 3 && n.data.trim()) all.push(n)
    if (!all.length) return false
    const before = all.map(n => plain(n))
    all.forEach((n, i) => { n.data = i ? '' : name })
    later(el, () => all.forEach((n, i) => { n.data = before[i] }))
    return true
  }
  const shownAs = (el, name) => { const node = nameNode(el), t = node && textOf(node); return (t || el.title || el.ariaLabel || el.placeholder) === name }
  const rename = (el, name) => {
    const was = namesOf(el)[0]
    if (was === undefined || was === name) return
    if (!setText(el, name) || el.title) {
      for (const key of ['title', 'aria-label', 'placeholder']) {
        const old = el.getAttribute(key)
        if (key !== 'title' && old === null) continue
        el.setAttribute(key, name); later(el, () => old === null ? el.removeAttribute(key) : el.setAttribute(key, old))
      }
    }
    renamed.set(el, { now: name, was })
    later(el, () => renamed.delete(el))
  }
  const setNote = (el, note) => {
    const box = el.matches('.s-row, .set-row') && el.firstElementChild
    if (!box) { el.title = note; return }
    let small = box.querySelector('small')
    if (!small) { small = box.appendChild(document.createElement('small')); later(el, () => small.remove()) } else { const old = small.textContent; later(el, () => { small.textContent = old }) }
    small.textContent = note
  }
  // A group is its heading and what follows it.
  const whole = el => el.matches('.s-head') && el.nextElementSibling?.matches('.s-card') ? [el, el.nextElementSibling] : [el]
  const move = (el, other, before) => {
    const all = whole(el), there = whole(other), at = before ? there[0] : there.at(-1)
    if (before ? at.previousElementSibling === all.at(-1) : at.nextElementSibling === all[0]) return
    if (all.some(e => e.contains(at))) return
    const mark = document.createComment('')
    all[0].before(mark)
    before ? at.before(...all) : at.after(...all)
    later(mark, () => { if (mark.isConnected) mark.replaceWith(...all) })
  }

  // ---- What a plugin shows ----
  const icon = (name, cover) => {
    if (cover) return `<span class="own-cover" style="${coverStyle(cover, 0)}"></span>`
    if (!name) return ''
    if (NAV_ICONS[name]) return NAV_ICONS[name].replace('var(--accent)', 'currentColor')
    if (/^[MmLlHhVvCcSsQqTtAaZz\d\s,.-]{6,}$/.test(name)) return line(`<path d="${name}"/>`)
    const known = MENU_ICONS.find(([names]) => names.includes(name))
    return known ? line(known[1]) : `<span class="own-sign">${html([...name].slice(0, 2).join(''))}</span>`
  }
  const act = a => a && (a.run || a.page || a.url) ? ` data-own-act="${html(JSON.stringify(a))}"` : ''
  const control = c => {
    const off = c.off ? ' disabled' : ''
    if (c.kind === 'button') return `<button class="btn"${off}${act(c.act)}>${c.icon ? icon(c.icon) + ' ' : ''}${html(c.label)}</button>`
    if (c.kind === 'switch') return `<input type="checkbox" class="switch" ${c.value ? 'checked' : ''}${off}${act(c.act)}>`
    if (c.kind === 'choice') return `<select class="tb-select"${off}${act(c.act)}>${c.options.some(([v]) => v === String(c.value ?? '')) ? '' : '<option value="" selected>未选择</option>'}${c.options.map(([v, name]) => `<option value="${html(v)}" ${v === String(c.value ?? '') ? 'selected' : ''}>${html(name)}</option>`).join('')}</select>`
    if (c.kind === 'slider') return `<input type="range" min="${+c.low}" max="${+c.high}" step="${+c.step || 1}" value="${+c.value}" data-unit="${html(c.unit)}"${off}${act(c.act)}><output>${html(c.value)}${html(c.unit)}</output>`
    if (c.kind === 'color') return `<input type="color" value="${/^#[\da-f]{6}$/i.test(c.value) ? c.value : '#808080'}"${off}${act(c.act)}>`
    return `<input class="p-input" ${c.number ? 'type="number" step="any"' : ''} value="${html(c.value ?? '')}" placeholder="${html(c.hint)}"${off}${act(c.act)}>${c.unit ? `<span class="p-note">${html(c.unit)}</span>` : ''}`
  }
  const rowHtml = b => `<div class="s-row ${act(b.act) ? 'own-link' : ''}"${act(b.act)}><div class="own-name">${icon(b.icon, b.cover)}<div><span>${html(b.name)}</span>${b.note ? `<small>${html(b.note)}</small>` : ''}</div></div><div class="p-actions">${b.controls.map(control).join('')}${act(b.act) ? '<span class="own-go">›</span>' : ''}</div></div>`
  const songHtml = (s, i, at) => `<div class="track-row" data-own-song="${at}:${i}"><div class="art t-thumb" style="${coverStyle(s.cover, i)}"></div><div style="min-width:0"><div class="t-name"><span>${html(s.name)}</span></div><div class="t-sub">${html(s.singer || '')}</div></div><div class="t-alb">${html(s.album || '')}</div><div class="t-state"></div><div class="t-tools"></div><div class="t-time">${s.duration ? fmtSec(Math.round(s.duration)) : '–'}</div></div>`
  let shownSongs = []
  const frames = new Map()
  const block = b => {
    if (b.kind === 'title') return `<div class="own-title">${html(b.name)}${b.note ? ` <span class="p-note">${html(b.note)}</span>` : ''}</div>`
    if (b.kind === 'text') return `<p class="own-text">${html(b.name)}</p>`
    if (b.kind === 'rule') return '<hr class="own-rule">'
    if (b.kind === 'group') return `<div class="s-head">${html(b.name)}${b.note ? ` <span class="p-note">${html(b.note)}</span>` : ''}</div>${blocks(b.items).join('')}`
    if (b.kind === 'buttons') return `<div class="p-actions own-buttons">${b.controls.map(control).join('')}</div>`
    if (b.kind === 'progress') return `<div class="own-progress"><div><span>${html(b.name)}</span><span class="p-note">${html(b.note)}</span></div><i><b style="width:${Math.max(0, Math.min(1, b.value)) * 100}%"></b></i></div>`
    if (b.kind === 'image') return /^(https?:\/\/|data:image\/)/.test(b.cover) ? `<img class="own-image" alt="${html(b.name)}" src="${html(b.cover)}"${act(b.act)}>` : ''
    if (b.kind === 'tiles') return `<div class="p-tiles">${b.items.map((t, i) => `<div class="p-tile"${act(t.act)}><div class="p-cover" style="${coverStyle(t.cover, i)}">${!t.cover && t.icon ? `<span class="blank">${icon(t.icon)}</span>` : ''}</div><strong>${html(t.name)}</strong><small>${html(t.note)}</small></div>`).join('')}</div>`
    if (b.kind === 'songs') { const at = shownSongs.push({ title: b.name, songs: b.songs }) - 1; return `<div class="own-songs">${b.songs.length ? `<div class="p-actions own-buttons"><button class="btn btn-accent" data-own-song="${at}:0">播放全部</button><button class="btn" data-own-song="${at}:list">在曲库中打开</button></div>` : ''}${b.songs.map((s, i) => songHtml(s, i, at)).join('')}</div>` }
    if (b.kind === 'html') { const key = String(b.name); return `<div class="own-frame" data-own-frame="${html(key.length + ':' + key.slice(0, 40))}" style="height:${Math.max(40, +b.value || 320)}px"></div>` }
    return rowHtml(b)
  }
  // Rows that follow each other share a card.
  const blocks = list => {
    const out = []
    let rows = []
    const close = () => { if (rows.length) out.push(`<div class="s-card">${rows.join('')}</div>`); rows = [] }
    for (const b of list) if (b.kind === 'row') rows.push(rowHtml(b)); else { close(); out.push(block(b)) }
    close()
    return out
  }
  // Pages in HTML of the plugin: closed off from the player and the network, they only talk to their plugin.
  const frame = (box, b) => {
    const colors = ['--bg-canvas', '--bg-surface', '--text-primary', '--text-secondary', '--accent', '--hairline'].map(n => `${n}:${document.documentElement.style.getPropertyValue(n)}`).join(';')
    const view = document.createElement('iframe')
    view.setAttribute('sandbox', 'allow-scripts'); view.title = b.note || b.name.slice(0, 30)
    view.srcdoc = `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:"><style>:root{${colors};color-scheme:${document.documentElement.style.getPropertyValue('color-scheme') || 'dark'}}body{margin:0;font:14px ${document.documentElement.style.getPropertyValue('--font') || 'sans-serif'};color:var(--text-primary);background:transparent}</style><script>window.lx={send:v=>parent.postMessage({lx:v},'*'),on:f=>addEventListener('message',e=>f(e.data))}</` + `script>` + b.name
    view.act = b.act
    view.onload = () => { view.ready = true; if (view.data && view.data !== 'null') view.contentWindow.postMessage(JSON.parse(view.data), '*') }
    box.replaceChildren(view)
  }
  addEventListener('message', e => {
    const view = [...document.querySelectorAll('.own-frame iframe')].find(v => v.contentWindow === e.source)
    if (view && e.data && 'lx' in e.data) perform(view.act, e.data.lx)
  })

  // ---- The pages ----
  let args = {}, looked = 0, lastGo = null, touched = 0
  const trail = []
  const idOf = p => p.startsWith('own:') ? p.slice(4) : ''
  const found = () => (snap.ui?.pages || []).find(p => p.id === idOf(page) && JSON.stringify(p.args) === JSON.stringify(args))
  const look = () => { looked = Date.now(); return sendCmd({ cmd: 'ui', action: { op: 'look', page: idOf(page), args } }) }
  const show = (id, more = {}, turn = false) => {
    if (id.startsWith('lx:')) return setPage(id.slice(3))
    if (turn) void 0
    else if (page.startsWith('own:') && !(snap.ui.entries || []).some(e => e.act.page === id)) trail.push([page, args])
    else trail.length = 0
    args = more || {}
    const box = document.getElementById('stage')
    box.lastPage = null; setPage('own:' + id); box.scrollTop = 0; look()
  }
  const goBack = () => { const [p, a] = trail.pop() || ['home', {}]; if (!p.startsWith('own:')) return setPage(p); args = a; document.getElementById('stage').lastPage = null; setPage(p); look() }
  const draw = stage => {
    const p = found(), entry = (snap.ui.entries || []).find(e => e.act?.page === idOf(page))
    if (Date.now() - looked > 4000) look()
    if (stage.className !== 'stage own-page') stage.className = 'stage own-page'
    shownSongs = []
    const title = p?.name || entry?.name || ''
    const parts = [`<div class="page-h1"><span>${trail.length ? '<button class="btn" data-own-back>‹ 返回</button> ' : ''}${html(title)} <span class="p-note">${html(p?.note || '')}</span></span></div>`]
    if (p?.tabs.length > 1) parts.push(`<div class="seg own-tabs">${p.tabs.map(([id, name]) => `<button class="${id === p.id || id === p.tabs[0][0] && !p.parent ? 'on' : ''}" data-own-tab="${html(id)}">${html(name)}</button>`).join('')}</div>`)
    if (p?.error) parts.push(`<div class="set-card"><div class="set-row"><span>${html(p.error)}</span></div></div>`)
    if (!p || p.loading && !p.blocks.length && !p.error) parts.push('<p class="p-note">正在加载…</p>')
    parts.push(...blocks(p?.blocks || []))
    // Those in groups too, in the order they are drawn.
    const list = [], collect = all => { for (const b of all) b.kind === 'html' ? list.push(b) : b.kind === 'group' && collect(b.items) }
    collect(p?.blocks || [])
    // Only what is not the same is written anew: a page of the plugin inside goes on where it was.
    let box = stage.firstElementChild
    if (!box?.classList.contains('own-body') || box.dataset.page !== page) { stage.innerHTML = `<div class="own-body" data-page="${html(page)}"></div>`; box = stage.firstElementChild; box.has = [] }
    parts.forEach((body, i) => {
      if (box.has[i] === body && box.children[i]) return
      const el = document.createElement('div'); el.innerHTML = body
      box.children[i] ? box.children[i].replaceWith(el) : box.append(el)
    })
    while (box.children.length > parts.length) box.lastElementChild.remove()
    box.has = parts
    box.querySelectorAll('.own-frame').forEach((at, i) => {
      const b = list[i]
      if (!b) return
      if (at.shown !== b.name) { at.shown = b.name; frame(at, b) }
      const view = at.firstElementChild, data = JSON.stringify(b.data ?? null)
      view.act = b.act
      if (view.data !== data) { view.data = data; if (view.ready) view.contentWindow.postMessage(b.data, '*') }
    })
  }

  // ---- Doing something ----
  let about = {}
  const perform = async (a, value) => {
    if (!a) return
    touched = Date.now()
    if (a.url) { if (/^https?:\/\//.test(a.url)) open(a.url, '_blank', 'noopener'); return }
    if (a.page) return show(a.page, a.args)
    if (!a.run) return
    await sendCmd({ cmd: 'ui', action: { op: 'press', run: a.run, value: value ?? null, ...about } })
    // The plugin answers a moment later.
    for (const wait of [150, 500, 1200]) setTimeout(load, wait)
  }
  document.addEventListener('pointerdown', () => { touched = Date.now() }, true)
  document.addEventListener('click', e => {
    const el = e.target.closest?.('[data-own-act], [data-own-song], [data-own-back], [data-own-tab]')
    if (!el || desk.on) return
    if (el.matches('input, select') || e.target.closest('input, select') && !el.matches('button')) return
    if ('ownBack' in el.dataset) return goBack()
    if (el.dataset.ownTab) return show(el.dataset.ownTab, args, true)
    if (el.dataset.ownSong) {
      const [at, i] = el.dataset.ownSong.split(':'), list = shownSongs[at]
      if (!list) return
      return void sendCmd({ cmd: 'ui', action: { op: 'songs', title: list.title || document.querySelector('.own-page .page-h1 > span')?.firstChild?.textContent?.trim() || '歌曲', songs: list.songs, index: i === 'list' ? null : +i } }).then(r => { if (r.ok && i === 'list') setPage('library') })
    }
    openNav(false)
    perform(JSON.parse(el.dataset.ownAct))
  })
  document.addEventListener('change', e => {
    const el = e.target
    if (!el.dataset?.ownAct && !el.dataset?.ownFor) return
    const value = el.type === 'checkbox' ? el.checked : el.type === 'range' || el.type === 'number' ? +el.value : el.value
    el.blur()
    if (el.dataset.ownAct) return perform(JSON.parse(el.dataset.ownAct), value)
    const first = el.closest('[data-own]')?.instead
    if (!first) return
    if (first.type === 'checkbox') first.checked = value; else {
      if (first.matches('select') && ![...first.options].some(o => o.value === String(value))) first.add(new Option(value, value))
      first.value = value
    }
    first.dispatchEvent(new Event('input', { bubbles: true })); first.dispatchEvent(new Event('change', { bubbles: true }))
  })
  document.addEventListener('input', e => { const el = e.target; if (el.type === 'range' && el.closest('[data-own], .own-page') && el.nextElementSibling?.matches('output')) el.nextElementSibling.textContent = el.value + (el.dataset.unit || '') })

  // Another control where one of the player was. Without something of its own to do it sets the one it covers.
  const replace = (el, c) => {
    const area = el.matches('.s-row, .set-row') ? el.querySelector(':scope > .p-actions') || el : null
    const covered = area ? [...area.children].filter(e => area !== el || e !== el.firstElementChild) : [el]
    const first = covered.flatMap(e => e.matches('input, select, button') ? [e] : [...e.querySelectorAll('input, select, button')])[0]
    const own = c.act.run || c.act.page || c.act.url
    const now = !first ? '' : first.type === 'checkbox' ? first.checked : first.value
    const shown = { ...c, value: c.value === null || c.value === undefined || !own && c.kind !== 'input' ? c.value ?? now : c.kind === 'input' && !own ? c.value || now : c.value }
    const box = document.createElement('span')
    box.dataset.own = ''; box.className = 'own-controls'; box.innerHTML = control(shown); box.instead = first
    if (!own) box.querySelectorAll('input, select').forEach(e => { e.dataset.ownFor = 1 })
    if (!own && c.kind === 'button') box.firstElementChild.onclick = () => first?.click()
    covered.forEach(gone)
    area ? area.append(box) : el.after(box)
    later(box, () => box.remove())
  }
  const apply = (c, el, all) => {
    const key = c.plugin + '\n' + c.what
    // The way to the plugins stays: there everything can be put right again.
    if (el.dataset.page === 'plugins' && c.hide) return
    const next = c.before || c.after
    if (next) { const other = all.find(u => u.el !== el && u.names.some(n => fits(next, n)) && u.el.parentElement === el.parentElement) || all.find(u => u.el !== el && u.names.some(n => fits(next, n)) && u.el.offsetParent !== null); if (other) move(el, other.el, !!c.before) }
    // The player may have written its own name again.
    if (does(el, key)) { if (c.name !== null && namesOf(el)[0] === renamed.get(el)?.was && !shownAs(el, c.name)) { renamed.delete(el); rename(el, c.name) } return }
    if (c.hide) return whole(el).forEach(gone)
    if (c.name !== null) rename(el, c.name)
    if (c.note !== null) setNote(el, c.note)
    if (c.controls.length) replace(el, c.controls[0])
    else if (c.act.run || c.act.page || c.act.url) {
      const press = e => { e.stopImmediatePropagation(); e.preventDefault(); openNav(false); perform(c.act) }
      el.addEventListener('click', press, true); later(el, () => el.removeEventListener('click', press, true))
    }
  }

  // ---- New entries ----
  const active = e => e.act.page && (idOf(page) === e.act.page || found()?.parent === e.act.page)
  const entryHtml = (e, place) => {
    if (place === 'side' || place === 'foot') return `<div class="nav-item ${active(e) ? 'active' : ''}" title="${html(e.note)}"${act(e.act)}><span class="nav-left">${icon(e.icon || '•')}<span>${html(e.name)}</span></span>${e.controls.map(control).join('')}</div>`
    if (place === 'bar' || place === 'lyrics' || place === 'near') return e.controls.length ? `<span class="own-controls" title="${html(e.name)}">${e.controls.map(control).join('')}</span>` : `<button class="btn ${active(e) ? 'btn-accent' : ''}" title="${html(e.note || e.name)}"${act(e.act)}>${icon(e.icon)}${e.icon ? ' ' : ''}${html(e.name)}</button>`
    return blocks([e]).join('')
  }
  const lay = (e, i, units) => {
    const place = placeOf(e.at), next = e.before || e.after
    if (place === 'song' || place === 'list') return
    let near = null, body, put
    if (next) near = units.find(u => u.names.some(n => fits(next, n)) && (!place || inside(u.el).some(n => PLACES[place].includes(n))))?.el
    if (place) {
      const home = { side: () => document.getElementById('customSidebarNav'), foot: () => document.querySelector('.side-foot'), bar: () => ownBar(), lyrics: () => page === 'lyrics' && document.querySelector('#stage .lyr-top'), home: () => page === 'home' && document.getElementById('stage') }[place]()
      if (!home) return
      body = entryHtml(e, place); put = el => home.append(el)
    } else {
      const steps = way(e.at), last = steps.at(-1)
      // A heading comes before a line with the same name, and both before buttons.
      const rank = u => u.el.matches('.s-head') ? 0 : u.el.matches('.s-row, .set-row') ? 1 : 2
      const unit = units.filter(u => (u.el.matches('.s-head') || !next) && u.names.some(n => fits(last, n)) && steps.slice(0, -1).every(s => inside(u.el).some(a => fits(s, a)))).sort((a, b) => rank(a) - rank(b))[0]?.el
      if (unit?.matches('.s-head')) {
        const card = unit.nextElementSibling
        body = e.kind === 'row' ? rowHtml(e) : blocks([e]).join('')
        put = el => card.append(el)
      } else if (unit && !unit.matches('.page-h1 > span, .seg')) { body = unit.matches('.s-row, .set-row') ? rowHtml(e) : entryHtml(e, 'near'); put = el => unit.after(el) }
      else {
        // The page itself: at its end.
        const stage = document.getElementById('stage'), here = [...(PAGE_WORDS[page] || []), page, ...inside(stage.querySelector('.s-head, .page-h1 > span, .seg') || stage)]
        if (!steps.length || !steps.every(s => here.some(a => fits(s, a)))) return
        body = blocks([e]).join(''); put = el => (stage.firstElementChild?.dataset.page ? stage.firstElementChild : stage).append(el)
      }
    }
    const key = `${i}:${e.plugin}`, old = document.querySelector(`[data-own-entry="${CSS.escape(key)}"]`)
    if (old && old.has === body && old.isConnected && (!near || (e.before ? old.nextElementSibling === near : old.previousElementSibling === near))) return
    old?.remove()
    const el = document.createElement('div')
    el.dataset.own = ''; el.dataset.ownEntry = key; el.className = place === 'bar' || place === 'lyrics' || place === undefined && !body.startsWith('<div') ? 'own-in' : 'own-block'
    el.innerHTML = body; el.has = body
    if (near && near.parentElement) e.before ? near.before(el) : near.after(el); else put(el)
  }
  const ownBar = () => {
    let bar = document.getElementById('ownBar')
    if (!bar) { bar = Object.assign(document.createElement('div'), { id: 'ownBar', className: 'zone own-bar' }); document.querySelector('.topbar').append(bar) }
    return bar
  }

  let stylesNow = null
  const wear = styles => {
    let el = document.getElementById('ownStyle')
    if (styles !== stylesNow) {
      stylesNow = styles
      const css = styles.map(s => s.css).join('\n')
      if (css && !el) { el = Object.assign(document.createElement('style'), { id: 'ownStyle' }); document.head.append(el) }
      if (el) el.textContent = css
    }
    if (el) el.disabled = page === 'plugins'
  }
  // After every drawing. The plugin centre stays as it is, whatever a plugin wants.
  const pass = () => {
    const ui = snap?.ui
    if (!ui || safe || desk.on) return
    wear(ui.styles)
    if (ui.go !== lastGo) {
      const first = lastGo === null; lastGo = ui.go
      if (!first && Date.now() - touched < 20000 && ui.go_to.page) return show(ui.go_to.page, ui.go_to.args)
    }
    const now = JSON.stringify([ui.entries.map(e => [e.plugin, e.at, e.name]), ui.changes])
    if (now !== version) { const had = version; version = now; if (had) { back(); return render() } }
    if (!ui.entries.length && !ui.changes.length) return
    const units = named().map(el => ({ el, names: namesOf(el) }))
    // What the page has thrown away needs nobody to put it right.
    if (undo.length > most) { undo = undo.filter(run => !run.el || run.el.isConnected); most = Math.max(4000, undo.length * 2) }
    for (const c of ui.changes) for (const u of units) if (means(c.what, u.el, u.names)) apply(c, u.el, units)
    ui.entries.forEach((e, i) => lay(e, i, units))
  }
  // Panels and questions that open by themselves.
  new MutationObserver(all => { if (all.some(m => [...m.addedNodes].some(n => n.nodeType === 1 && !n.matches('.menu, [data-own], script, style') && (n.matches('dialog') || m.target.id === 'queuePanel')))) pass() }).observe(document.body, { childList: true })
  addEventListener('DOMContentLoaded', () => 0)

  // Menus are changed before they are drawn. `kind`: `song` or `list`; `what`: the songs or the list they are about.
  const menuItems = (items, title, kind, what = {}) => {
    const ui = snap?.ui
    if (!ui || safe) return items
    const around = ['菜单', title, ...(PLACES[kind] || []), kind].filter(Boolean)
    const wants = (list, around) => {
      let out = list.map(it => it && [...it])
      for (const c of ui.changes) {
        if (c.what.startsWith('command:')) continue
        const steps = way(c.what), last = steps.pop()
        if (!last || !steps.every(s => around.some(a => fits(s, a)))) continue
        for (const it of [...out]) {
          if (!it || it.fixed || !fits(last, it.was || it[0])) continue
          if (c.hide) { out = out.filter(x => x !== it); continue }
          if (c.act.run || c.act.page || c.act.url) it[1] = () => { about = what; perform(c.act).finally(() => { about = {} }) }
          if (c.before || c.after) { const at = out.find(x => x && x !== it && fits(c.before || c.after, x.was || x[0])); if (at) { out = out.filter(x => x !== it); out.splice(out.indexOf(at) + (c.before ? 0 : 1), 0, it) } }
          if (c.name !== null) { it.was ??= it[0]; it[0] = c.name }
        }
      }
      for (const it of out) if (it && Array.isArray(it[1])) it[1] = wants(it[1], [...around, it.was || it[0]])
      return out
    }
    const out = wants(items, around)
    ui.entries.forEach(e => {
      const place = placeOf(e.at), steps = way(e.at)
      if (kind ? place !== kind : place || !steps.length || !steps.every(s => around.some(a => fits(s, a)))) return
      const it = [e.name, () => { about = what; perform(e.act.run || e.act.page || e.act.url ? e.act : e.controls[0]?.act).finally(() => { about = {} }) }]
      const at = (e.before || e.after) && out.findIndex(x => x && fits(e.before || e.after, x.was || x[0]))
      if (at >= 0 && (e.before || e.after)) out.splice(at + (e.before ? 0 : 1), 0, it); else { if (out.length && !out.own) { out.push(null); out.own = true } out.push(it) }
    })
    return out
  }
  // Everything on the page that can be changed, for the check that nothing is left out. What has no name of its own
  // but stands in a line with one is changed through that line.
  const all = () => named().filter(el => el.getClientRects().length).flatMap(el => {
    const names = namesOf(el)
    if (!names.length && el.parentElement.closest('.s-row, .set-row, .nav-item')) return []
    if (!names.length && el.matches('.p-note') && !el.textContent.trim()) return []
    const node = nameNode(el), text = node && textOf(node)
    return [{ name: names[0] || '', shown: text || el.title || el.ariaLabel || el.placeholder || '', html: names.length ? '' : el.outerHTML.slice(0, 160) }]
  })
  return { pass, draw, menuItems, show, fits, way, all, look: () => page.startsWith('own:') && Date.now() - looked > 4000 && look() }
})()
