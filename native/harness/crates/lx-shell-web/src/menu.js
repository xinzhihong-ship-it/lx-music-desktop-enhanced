// Menus, dropdowns and short questions in the look of the player instead of that of the browser.

// Pictures of the entries, by how they begin. The window of Windows draws the same ones.
const MENU_ICONS = MENU_TABLE.trim().split('\n').map(l => l.split('\t')).map(([names, body]) => [names.split(','), body])
const SONGS_ICON = MENU_ICONS[0][1]
const RISKY = /^(删除|清空|从歌单移除|从本地音乐移除|从播放列表移除)/

// Where the mouse went down last, or the button that was pressed with a key: menus open there.
let pressed = { x: innerWidth / 2, y: innerHeight / 3 }
const pressedAt = e => {
  // Older WebViews report a long press as a MouseEvent without pointerType.
  const touch = e.pointerType === 'touch' || !e.pointerType && e.type === 'contextmenu' && pressed.touch
  const on = e.type === 'contextmenu' ? null : e.target.closest?.('button, select, .part, .nav-more, .nav-item, .btn')
  const r = on?.getBoundingClientRect()
  pressed = r?.width ? { left: r.left, right: r.right, top: r.top, bottom: r.bottom } : { x: e.clientX, y: e.clientY }
  pressed.touch = touch
}
document.addEventListener('pointerdown', pressedAt, true)
document.addEventListener('contextmenu', e => {
  // In the car only explicit controls open menus, including those on rows and in the sidebar.
  if (snap && carWanted()) { e.preventDefault(); e.stopImmediatePropagation(); return }
  pressedAt(e)
}, true)
document.addEventListener('keydown', e => { if (['Enter', ' '].includes(e.key) && !e.target.closest?.('.menu, input, textarea')) pressedAt(e) }, true)

const small = () => innerWidth <= 760
// What the bars of the system cover at each side.
const edges = () => { const s = getComputedStyle(document.documentElement); return ['top', 'right', 'bottom', 'left'].map(n => parseFloat(s.getPropertyValue('--safe-' + n)) || 0) }
let menuOpen = null
/**
 * A menu where the mouse is. Entries are [name, action or entries below it, checked, own icon]; null
 * draws a rule. `head`: { cover, i, title, note } of the song or list it is about.
 * `whole`: a title that is a message takes as many lines as it needs.
 */
function menu(title, items, { head, at = pressed, wide = 0, plain = false, kind = '', about, whole = false } = {}) {
  // An entry that opens the next menu has closed this one, and old browsers do not close twice.
  if (menuOpen?.open) menuOpen.close()
  items = Own.menuItems(items, title, kind, about)
  const box = document.createElement('dialog'), panes = []
  let timer = 0
  box.className = 'menu' + (small() ? ' sheet' : '')
  const cut = depth => { clearTimeout(timer); while (panes.length > depth) { const p = panes.pop(); p.pane.remove(); p.from?.classList.remove('open') } }
  const open = (list, from, name) => {
    // No rule at an end, and never two.
    list = list.filter((it, i) => it || i && list[i - 1])
    while (list.length && !list.at(-1)) list.pop()
    const marks = list.some(it => it && it[2] !== undefined), pane = document.createElement('div')
    const icon = it => it[3] || MENU_ICONS.find(([names]) => names.some(n => it[0].startsWith(n)))?.[1]
    const icons = !plain && list.filter(it => it && icon(it)).length * 2 > list.filter(Boolean).length // A picture here and there looks lost.
    pane.className = 'menu-pane'; pane.tabIndex = -1; pane.setAttribute('role', 'menu')
    const top = !from && head ? `<div class="menu-head"><div class="art" style="${head.art ? html(`background:${head.art}`) : coverStyle(head.cover, head.i || 0)}"></div><div><strong data-raw>${html(head.title)}</strong><small>${html(head.note || '')}</small></div></div>`
      : from && small() ? `<button class="menu-back" data-back>${line('<path d="M14.500 5.500 8 12l6.500 6.500"/>')}<span>${html(name)}</span></button>`
        : !from && title ? `<div class="menu-title${whole ? ' long' : ''}">${html(title)}</div>` : ''
    pane.innerHTML = top + list.map((it, i) => !it ? '<hr>'
      : `<button role="menuitem" data-at="${i}" class="${RISKY.test(it[0]) && !plain && !it[3] ? 'risky' : ''}" ${it[1] ? '' : 'disabled'}>${marks ? `<i>${it[2] ? line('<path d="m5 12.500 4.500 4.500L19 7.500"/>') : ''}</i>` : ''}${icons ? `<em>${icon(it) ? line(icon(it)) : ''}</em>` : ''}<span>${html(it[0])}</span>${Array.isArray(it[1]) ? `<b>${line('<path d="m9.500 6 6 6-6 6"/>')}</b>` : ''}</button>`).join('')
    box.append(pane)
    if (typeof sayAll === 'function' && words) sayAll(pane)
    panes.push({ pane, list, from })
    place(pane, from)
    return pane
  }
  const place = (pane, from) => {
    if (small()) return
    const gap = 8, [T, R, B, L] = edges(), W = innerWidth - R, H = innerHeight - B
    if (wide && !from) pane.style.minWidth = Math.min(wide, W - L - 2 * gap) + 'px'
    const w = pane.offsetWidth, h = pane.offsetHeight
    let x, y, most = H - T - 2 * gap
    if (from) {
      const r = from.getBoundingClientRect(), p = from.closest('.menu-pane').getBoundingClientRect()
      x = p.right - 3 + w + gap <= W ? p.right - 3 : p.left - w + 3
      y = r.top - 6
    } else if (at.left !== undefined) {
      x = at.left + w + gap <= W ? at.left : at.right - w
      const below = H - at.bottom - 6 - gap, above = at.top - T - 6 - gap
      if (h <= below || below >= above) { y = at.bottom + 6; most = below } else { most = above; y = at.top - 6 - Math.min(h, above) }
    } else { x = at.x + 2 + w + gap <= W ? at.x + 2 : at.x - w - 2; y = at.y + 2 }
    pane.style.maxHeight = most + 'px'
    const tall = Math.min(h, most)
    pane.style.left = Math.max(L + gap, Math.min(x, W - w - gap)) + 'px'
    pane.style.top = Math.max(T + gap, Math.min(y, H - tall - gap)) + 'px'
    const r = from ? from.getBoundingClientRect() : at, ox = (r.left ?? r.x) - parseFloat(pane.style.left), oy = (r.top ?? r.y) - parseFloat(pane.style.top)
    pane.style.transformOrigin = `${Math.max(0, Math.min(w, ox))}px ${Math.max(0, Math.min(tall, oy))}px`
  }
  const depthOf = row => panes.findIndex(p => p.pane === row.closest('.menu-pane'))
  const below = row => {
    const d = depthOf(row), it = panes[d]?.list[row.dataset.at]
    if (!Array.isArray(it?.[1])) return null
    if (panes[d + 1]?.from === row) return panes[d + 1].pane
    cut(d + 1); row.classList.add('open')
    return open(it[1], row, it[0])
  }
  const rows = pane => [...pane.querySelectorAll('button:not(:disabled)')]
  box.addEventListener('pointermove', e => {
    if (e.pointerType === 'touch' || small()) return
    const row = e.target.closest?.('button[data-at]')
    if (!row || row.disabled) return
    if (document.activeElement !== row) row.focus({ preventScroll: true })
    // On the way to the entries at the side the mouse may cross others for a moment.
    if (box.over === row) return
    box.over = row; clearTimeout(timer)
    const d = depthOf(row)
    if (panes[d + 1]?.from === row) return
    timer = setTimeout(() => { if (!below(row)) cut(d + 1) }, panes[d + 1] ? 220 : 90)
  })
  box.addEventListener('click', e => {
    if (e.target === box) return box.close()
    const row = e.target.closest('button')
    if (!row) return
    if ('back' in row.dataset) return cut(panes.length - 1)
    const act = panes[depthOf(row)].list[row.dataset.at][1]
    if (Array.isArray(act)) { const p = below(row); if (small()) p.focus(); return }
    box.close(); act()
  })
  box.addEventListener('contextmenu', e => { e.preventDefault(); if (e.target === box) box.close() })
  box.addEventListener('keydown', e => {
    const pane = panes.at(-1).pane, all = rows(pane), i = all.indexOf(document.activeElement)
    const go = n => { e.preventDefault(); all[(n + all.length) % all.length]?.focus() }
    e.stopPropagation()
    if (e.key === 'Escape') { e.preventDefault(); box.close() }
    else if (e.key === 'ArrowDown') go(i + 1)
    else if (e.key === 'ArrowUp') go(i < 0 ? all.length - 1 : i - 1)
    else if (e.key === 'Home') go(0)
    else if (e.key === 'End') go(all.length - 1)
    else if (e.key === 'Tab') e.preventDefault()
    else if (e.key === 'ArrowRight' && i >= 0) { const p = below(all[i]); if (p) { e.preventDefault(); rows(p)[0]?.focus() } }
    else if (e.key === 'ArrowLeft' && panes.length > 1) { e.preventDefault(); const from = panes.at(-1).from; cut(panes.length - 1); from.focus() }
  })
  const away = () => box.close()
  box.addEventListener('close', () => { clearTimeout(timer); removeEventListener('resize', away); box.remove(); if (menuOpen === box) menuOpen = null })
  addEventListener('resize', away)
  document.body.append(box)
  box.showModal()
  menuOpen = box
  const first = open(items, null, title)
  const now = plain && first.querySelector('i svg')?.closest('button')
  if (now) { now.scrollIntoView({ block: 'nearest' }); now.focus({ preventScroll: true }) } else first.focus({ preventScroll: true })
}

// Dropdowns open the same menu. A finger gets the wheel of the phone, which is made for it.
const dropdown = box => {
  const items = [...box.options].filter(o => !o.hidden).map(o => [o.textContent, o.disabled ? null : () => {
    // The same quality once more asks again for a song that was not to be had like that.
    if (o.selected && box.dataset.path !== 'quality' && box.id !== 'qualSelect') return
    box.value = o.value
    box.dispatchEvent(new Event('input', { bubbles: true })); box.dispatchEvent(new Event('change', { bubbles: true }))
  }, o.selected])
  const r = box.getBoundingClientRect()
  menu('', items, { at: { left: r.left, right: r.right, top: r.top, bottom: r.bottom }, wide: r.width, plain: true })
}
document.addEventListener('mousedown', e => {
  const box = e.target.closest?.('select')
  if (!box || box.disabled || e.button || pressed.touch || small()) return
  e.preventDefault()
  if (!desk.on) dropdown(box)
}, true)
// The same for a finger, instead of the list of the system. One that moves is scrolling.
let tapped = null
document.addEventListener('touchstart', e => {
  pressed.touch = true
  const box = e.touches.length === 1 && e.target.closest?.('select'), t = e.touches[0]
  tapped = box && !box.disabled ? { box, x: t.clientX, y: t.clientY } : null
}, { capture: true, passive: true })
document.addEventListener('touchmove', e => { const t = e.touches[0]; if (tapped && Math.hypot(t.clientX - tapped.x, t.clientY - tapped.y) > 10) tapped = null }, { capture: true, passive: true })
document.addEventListener('touchcancel', () => { tapped = null }, true)
document.addEventListener('touchend', e => {
  const box = tapped?.box; tapped = null
  if (!box?.isConnected || !e.cancelable) return
  e.preventDefault()
  if (!desk.on) dropdown(box)
}, { capture: true, passive: false })
document.addEventListener('keydown', e => {
  if (e.target.matches?.('select') && [' ', 'Enter', 'ArrowDown', 'ArrowUp'].includes(e.key) && !small()) { e.preventDefault(); e.stopPropagation(); dropdown(e.target) }
}, true)

// Short questions and texts. `ask` gives the text or null, `sure` yes or no.
const question = (inside, value) => new Promise(done => {
  const box = document.createElement('dialog')
  box.className = 'pick ask'
  box.innerHTML = `<form method="dialog">${inside}</form>`
  box.addEventListener('click', e => { if (e.target === box) box.close('') })
  box.onclose = () => { const said = box.returnValue === 'go' ? value(box) : null; box.remove(); done(said) }
  document.body.append(box); box.showModal()
  box.querySelector('input')?.select()
})
const ends = (yes, risky) => `<div class="pick-end"><button class="btn" value="" type="button" onclick="this.closest('dialog').close('')">取消</button><button class="btn btn-accent ${risky ? 'risky' : ''}" value="go">${yes}</button></div>`
const ask = (title, value = '', kind = '') => question(`<strong>${html(title)}</strong><input class="p-input" autocomplete="off" ${kind} value="${html(value)}">${ends('确定')}`, box => box.querySelector('input').value)
/** Several fields at once: name, value, kind (`password`, `switch` or text), hint. Gives the values, or null. */
const askAll = (title, note, fields, yes = '保存') => question(`<strong>${html(title)}</strong><p class="p-note">${html(note)}</p>${fields.map(([name, value, kind = 'text', hint = ''], i) => kind === 'switch'
  ? `<label class="pick-row"><span>${html(name)}</span><input type="checkbox" class="switch" name="f${i}" ${value ? 'checked' : ''}></label>`
  : `<label class="p-note pick-field">${html(name)}<input class="p-input" name="f${i}" type="${kind}" autocomplete="${kind === 'password' ? 'new-password' : 'off'}" value="${html(value)}" placeholder="${html(hint)}"></label>`).join('')}${ends(yes)}`,
  box => fields.map((_, i) => { const e = box.querySelector(`[name=f${i}]`); return e.type === 'checkbox' ? e.checked : e.value.trim() }))
const sure = text => {
  // The question stands out, what follows from it is smaller.
  const [, head, note] = text.match(/^([^？]*？)?([^]*)$/), risky = /^(删除|清空|从)/.test(text)
  return question(`<strong>${html(head || note)}</strong>${head && note ? `<p class="p-note ask-note" tabindex="0">${html(note)}</p>` : ''}${ends(risky ? text.match(/^删除|^清空/)?.[0] || '移除' : '确定', risky)}`, () => true).then(Boolean)
}
/** Lets the user choose a file. The field stays in the page for that time: one outside of it goes away when the browser
    tidies its memory while the chooser is open, and what was chosen is lost without a word. */
let fileField = null
function chooseFile(accept, then) {
  fileField?.remove()
  const input = fileField = document.createElement('input')
  input.type = 'file'; input.accept = accept; input.style.display = 'none'
  input.onchange = () => { const file = input.files[0]; input.remove(); if (file) then(file) }
  document.body.append(input); input.click()
}
const showText = (title, text) => question(`<strong>${html(title)}</strong><pre class="ask-text" data-raw>${html(text)}</pre><div class="pick-end"><button class="btn btn-accent" value="go">好</button></div>`, () => true)

// Folders and files of the computer the player runs on: clicked through, or typed.
const FOLDER_ICON = line('<path d="M3.500 7A2 2 0 0 1 5.500 5h4l2 2.500h7a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>')
/** `want`: '' for a folder, 'music' for a folder or songs in it, 'picture' for one picture. Gives a list of paths, or null. */
function choosePath(title, start = '', want = '', yes = '选择此文件夹') {
  return new Promise(done => {
    const box = document.createElement('dialog'), on = new Set()
    let now = null, busy = 0
    box.className = 'pick finder'
    box.innerHTML = `<strong>${html(title)}</strong><div class="find-bar"><button class="btn" data-up title="上一级" aria-label="上一级">${line('<path d="M12 19V6M6 11.500 12 5.500l6 6"/>')}</button><input class="p-input" data-raw spellcheck="false" autocomplete="off" aria-label="路径" placeholder="输入路径后回车"></div>
      <div class="find-main"><div class="find-side"></div><div class="find-list" tabindex="-1"></div></div>
      <div class="pick-end"><button class="btn" data-new>新建文件夹</button><span style="flex:1"></span><button class="btn" data-no>取消</button><button class="btn btn-accent" data-yes>${html(yes)}</button></div>`
    const part = s => box.querySelector(s), field = part('input'), list = part('.find-list'), go = part('[data-yes]')
    const join = name => now.path.endsWith(now.slash) ? now.path + name : now.path + now.slash + name
    const one = ['picture', 'mpv', 'song'].includes(want)
    const ready = () => { go.textContent = on.size && want === 'music' ? `导入选中的 ${on.size} 首` : on.size && want === 'song' ? '就是这个文件' : yes; go.disabled = !now || one && want !== 'song' && !on.size; if (typeof sayAll === 'function' && words) sayAll(go) }
    async function show(path, strict = false) {
      const mine = ++busy
      const d = await fetch(`/api/folders?want=${want}&strict=${strict ? 1 : ''}&path=${encodeURIComponent(path)}`).then(r => r.json()).catch(() => ({ error: '无法连接播放器' }))
      if (mine !== busy || !box.isConnected) return
      if (d.places) part('.find-side').innerHTML = d.places.map(p => `<button data-go="${html(p.path)}" class="${p.path === d.path ? 'on' : ''}">${html(p.name)}</button>`).join('')
      on.clear()
      if (d.error) { list.innerHTML = `<p class="p-note">${html(d.error)}</p>`; now = null; if (d.path) field.value = d.path }
      else {
        now = d; field.value = d.path
        list.innerHTML = d.folders.map(n => `<button data-in="${html(n)}">${FOLDER_ICON}<span data-raw>${html(n)}</span></button>`).join('')
          + d.files.map(n => `<button data-file="${html(n)}">${line(['music', 'song'].includes(want) ? '<path d="M9 17.500V6l10-2v11.500"/><circle cx="6.500" cy="17.500" r="2.500"/><circle cx="16.500" cy="15.500" r="2.500"/>' : '<rect x="4" y="5" width="16" height="14" rx="2.500"/><path d="m5 17 4.500-5 3.500 3.500 2.500-2.500L19 17"/>')}<span data-raw>${html(n)}</span></button>`).join('')
          + (d.more ? '<p class="p-note">内容太多，只显示一部分。可以直接输入路径。</p>' : '') || `<p class="p-note">${want ? '这里没有文件夹和可用的文件' : '这里没有别的文件夹'}</p>`
        list.scrollTop = 0
      }
      part('[data-up]').disabled = !now?.parent; part('[data-new]').disabled = !now
      if (typeof sayAll === 'function' && words) sayAll(box)
      ready()
    }
    const finish = paths => { box.onclose = null; box.close(); box.remove(); done(paths) }
    box.onclose = () => { box.remove(); done(null) }
    box.addEventListener('click', async e => {
      if (e.target === box) return box.close()
      const b = e.target.closest('button')
      if (!b) return
      if (b.dataset.go !== undefined) show(b.dataset.go, true)
      else if (b.dataset.in !== undefined) show(join(b.dataset.in), true)
      else if (b.dataset.file !== undefined) {
        const path = join(b.dataset.file)
        if (one) { on.clear(); list.querySelectorAll('.on').forEach(x => x.classList.remove('on')) }
        on.has(path) ? on.delete(path) : on.add(path)
        b.classList.toggle('on', on.has(path)); ready()
      } else if ('up' in b.dataset) show(now.parent, true)
      else if ('no' in b.dataset) box.close()
      else if ('new' in b.dataset) {
        const name = await ask('新建文件夹', '')
        if (!name?.trim()) return
        const d = await fetch('/api/folders', { method: 'POST', body: JSON.stringify({ path: now.path, name }) }).then(r => r.json()).catch(() => ({ error: '无法连接播放器' }))
        d.error ? toast(d.error) : show(d.path, true)
      } else if ('yes' in b.dataset) {
        // What was typed counts, also without Enter.
        const typed = field.value.trim()
        if (on.size) finish([...on])
        else if (now && typed === now.path) finish([now.path])
        else show(typed, true)
      }
    })
    box.addEventListener('dblclick', e => { if (one && e.target.closest('[data-file]') && on.size) finish([...on]) })
    field.addEventListener('input', () => { go.disabled = !field.value.trim() })
    field.addEventListener('keydown', e => { if (e.key === 'Enter') { e.preventDefault(); show(field.value, true) } })
    document.body.append(box); box.showModal(); list.focus()
    show(start)
  })
}
/** A field for a path with a button that opens the folders. The field takes what is typed as before. */
const pathField = (input, title, want = '', start = '') => `<span class="path-field">${input}<button class="btn" type="button" onclick="pathInto(this,'${title}','${want}',${html(JSON.stringify(start))})">选择…</button></span>`
async function pathInto(button, title, want, start) {
  if (!await phoneMay('all-files')) return
  const input = button.parentElement.querySelector('input'), paths = await choosePath(title, input.value || start, want, want === 'picture' ? '使用这张图片' : want === 'mpv' ? '使用这个程序' : undefined)
  if (!paths) return
  input.value = paths[0]
  input.dispatchEvent(new Event('change', { bubbles: true }))
}
async function addLocal(list) {
  if (!await phoneMay('files')) return
  const paths = await choosePath(list ? '添加本地歌曲' : '导入本地音乐', '', 'music', list ? '添加此文件夹' : '导入此文件夹')
  if (paths) sendCmd(list ? listsCmd('add-files', { list_id: list, paths }) : { cmd: 'import-local-paths', paths }).then(r => r?.ok && r.message && toast(r.message))
}
