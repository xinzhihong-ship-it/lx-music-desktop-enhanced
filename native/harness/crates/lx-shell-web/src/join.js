// Joining two devices: the code to scan on one, the camera or a picture on the other.
const syncAct = (op, args = {}) => ({ cmd: 'sync', action: { op, ...args } })
const JOIN = 'lxmusic://sync/join?'
/** A code as one shape, sharp at every size. Light around it, so that cameras find it on a dark page too. */
const codePicture = rows => {
  const all = rows.split(' '), side = all.length + 4
  let path = ''
  all.forEach((row, y) => row.replace(/1+/g, (run, x) => { path += `M${x + 2} ${y + 2}h${run.length}v1h-${run.length}z` }))
  return `<svg class="join-code" role="img" aria-label="${html(say('同步二维码'))}" viewBox="0 0 ${side} ${side}" shape-rendering="crispEdges"><path fill="#fff" d="M0 0h${side}v${side}H0z"/><path fill="#000" d="${path}"/></svg>`
}
const FAR = { starting: '正在准备，几秒后就能在其他网络里扫码', on: '两台设备会尽量直连，连不通时经过中转，内容全程加密', offline: '连不上中转服务器，现在只有同一个网络里的设备能连接' }
// A page that was scrolled down goes up once, or the question would stand above the screen.
let askedBy
function syncAsked(d) {
  if (askedBy !== (askedBy = d.asked?.device) && d.asked) setTimeout(() => { document.getElementById('stage').scrollTop = 0 })
  return askedCard(d)
}
const askedCard = d => d.asked ? `<div class="set-card"><strong>和「${html(d.asked.device)}」同步吗？</strong>
  <span class="p-note">${d.asked.replaces ? '现在的同步连接会断开，改为连接它。不认识这台设备就不要连接。' : '点「连接」以后可以选从哪台同步到哪台。不认识这台设备就不要连接。'}</span>
  <div class="p-actions"><button class="btn btn-accent" onclick="joinAsked()">连接…</button>${button('不连接', syncAct('join', { accept: false }))}</div></div>` : ''
const syncServer = d => {
  const on = d.role === 'server', live = on && d.running
  const far = `<div class="set-row"><div class="sync-what"><span>不同网络也能连接</span><small>${html(d.remote && on ? FAR[d.far] || d.far : '比如家里的电脑和外面的手机。两台设备自己找到对方，不用登录账号')}</small></div>
    <span class="p-actions"><input type="checkbox" class="switch" aria-label="不同网络也能连接" ${d.remote ? 'checked' : ''} onchange="sendCmd(syncAct('remote',{enabled:this.checked}))"></span></div>`
  const body = live ? `<div class="join-row">${d.qr ? codePicture(d.qr) : ''}<div class="join-text"><strong>用另一台设备扫一扫</strong>
      <span class="p-note">在它的「设备同步」里点「扫描二维码」，手机也可以用系统相机扫。只在你自己的设备上使用，二维码几分钟换一次。</span>
      <div class="p-actions"><button class="btn" onclick="copyInvite()">复制链接</button>${button('换一个', syncAct('refresh-code'))}</div></div></div>${far}
      <details><summary class="p-note">其他连接方式</summary><span class="p-note">用地址和连接码连接，原版播放器也可以</span><div class="p-code-text">${html(d.code)}</div>
        ${d.addresses.map(ip => `<code>http://${html(ip)}:${d.port}</code>`).join('')}<span class="p-note">每台设备只需输入一次。在同一个网络里，歌单以明文传输，请只在可信的网络中开启。</span>
        <div class="p-actions"><button class="btn" onclick="relayChange()">中转服务器…</button></div></details>`
    : on ? `<span class="p-note">${html(d.message || '正在启动…')}</span>`
    : `<span class="p-note">这台设备显示二维码，另一台扫一下就连上，不在同一个网络也可以</span><div class="p-actions">${button('显示二维码', syncAct('serve', { enabled: true, remote: true }), { cls: 'btn-accent' })}</div>`
  return `<div class="set-card"><div class="set-row"><strong>让其他设备连接本机</strong>${on ? button('关闭', syncAct('serve', { enabled: false })) : ''}</div>${body}
    ${live ? '' : `<details><summary class="p-note">只在同一个网络里连接</summary><div class="p-actions" style="margin-top:8px"><input id="sync-port" class="p-input" type="number" min="1" max="65535" aria-label="端口" value="${d.port}"><button class="btn" onclick="syncServe()">开启</button></div></details>`}</div>`
}
const DEVICE_KINDS = { computer: '电脑', phone: '手机', tablet: '平板', car: '车机', mobile: '手机或车机' }
/** Every device this one knows, and the two ways between them. */
const syncDevices = d => `<div class="set-card"><strong>设备</strong>
  <div class="p-row sync-device"><div class="p-main"><strong data-raw>${html(d.name)}</strong><small>这台设备</small></div><span class="p-actions"><button class="btn" onclick="syncName()">改名</button></span></div>
  ${d.role === 'off' ? '' : d.devices.map(x => { const note = x.connected ? x.copies ? '已连接' : '已连接 · 只能同步歌单' : `上次连接 ${ago(x.last)}`
    const go = (way, label, ask) => button(label, syncAct('copy', { id: x.id, way }), { ask })
    return `<div class="p-row sync-device"><div class="p-main"><strong data-raw>${html(x.name)}</strong><small><span>${DEVICE_KINDS[x.kind] || '电脑'}</span> · <span>${note}</span></small></div><span class="p-actions">
      ${x.copies ? go('take', '同步到本机', `把「${x.name}」的内容同步到这台设备？设置、音源会换成它的，原来的设置会先备份。歌单一直是两边相同的。`) + go('give', '本机同步到它', `把这台设备的内容同步到「${x.name}」？它的设置、音源会换成这台设备的，原来的设置会先备份。歌单一直是两边相同的。`) : ''}
      ${d.role === 'server' ? button('移除', syncAct('remove-device', { id: x.id }), { ask: `移除「${x.name}」？再次连接需要新的连接码。` }) : ''}</span></div>` }).join('')}
  ${d.role !== 'off' && d.devices.length ? '' : '<span class="p-note">连接以后，对方会出现在这里，随时可以选从哪台同步到哪台</span>'}</div>`
async function syncName() {
  const name = await ask('这台设备的名称', snap.sync.name, 'maxlength="40"')
  if (name !== null) sendCmd(syncAct('name', { name: name.trim() }))
}
/** Which way everything goes when two devices meet, or null. An address does not tell the name of the other one. */
const askWay = name => new Promise(done => {
  const box = document.createElement('dialog'), other = name ? `「${name}」` : '对方'
  const ways = [['take', `${other} → 这台设备`, '这台设备的歌单、设置和音源改成和它一样'], ['give', `这台设备 → ${other}`, '它的歌单、设置和音源改成和这台设备一样'], ['both', '两边合并', '歌单合在一起，音源互相补上，设置各用各的']]
  box.className = 'pick ask join-way'
  box.innerHTML = `<strong>${html(name ? `和「${name}」怎么同步？` : '怎么同步？')}</strong><div class="join-ways">${ways.map(([way, label, note]) => `<button class="btn" data-way="${way}"><strong>${html(label)}</strong><small>${note}</small></button>`).join('')}</div>
    <p class="p-note">只同步「同步内容」里打开的，替换前会先备份。</p><div class="pick-end"><button class="btn" data-shut>取消</button></div>`
  box.onclick = e => { const way = e.target.closest('[data-way]')?.dataset.way; if (way || e.target === box || e.target.closest('[data-shut]')) box.close(way || '') }
  box.onclose = () => { box.remove(); done(box.returnValue || null) }
  document.body.append(box); box.showModal()
})
const nameIn = link => new URLSearchParams(link.split('?')[1]).get('n') || ''
const joinTo = async (host, code = '') => { const way = await askWay(host.startsWith(JOIN) ? nameIn(host) : ''); if (way) return sendCmd(syncAct('connect', { host, code, way })) }
async function joinAsked() {
  const way = await askWay(snap.sync.asked?.device)
  if (way) sendCmd(syncAct('join', { accept: true, way }))
}
/** A device that was here before comes back without a code, and without a question. */
function syncConnect() {
  const [host, code] = ['sync-host', 'sync-code'].map(id => document.getElementById(id).value.trim())
  return code || host.startsWith(JOIN) && host !== snap.sync.host ? joinTo(host, code) : sendCmd(syncAct('connect', { host }))
}
const WAYS = { near: '同一个网络', direct: '不同网络，直接连接', relay: '不同网络，经过中转' }
const syncClient = d => {
  const link = d.host.startsWith(JOIN), on = d.role === 'client'
  const state = d.running && !d.message ? [`已连接「${d.server}」`, WAYS[d.way]].filter(Boolean).join(' · ') : d.message
  return `<div class="set-card"><strong>连接到另一台设备</strong>${on ? `<span class="p-note">${html(state)}</span>` : ''}
    <div class="p-actions"><button class="btn ${on ? '' : 'btn-accent'}" onclick="scanJoin()">扫描二维码</button><button class="btn" onclick="scanPicture()">从图片识别</button>
    ${on && !d.running && link ? button('重新连接', syncAct('connect', { host: d.host })) : ''}${on ? button('断开', syncAct('disconnect')) : ''}</div>
    <details ${on && !link || d.needs_code ? 'open' : ''}><summary class="p-note">输入地址或链接</summary><div class="p-actions" style="margin-top:8px">
      <input id="sync-host" class="p-input" aria-label="地址或链接" placeholder="http://192.168.1.10:23332" value="${html(d.host)}" style="flex:1 1 230px">
      <input id="sync-code" class="p-input" style="flex:1 1 110px" maxlength="200" autocomplete="off" autocapitalize="off" spellcheck="false" aria-label="连接码或密码" placeholder="连接码或密码">
      <button class="btn" onclick="syncConnect()">连接</button></div></details></div>`
}
async function copyInvite() {
  const text = snap.sync.invite
  try { await navigator.clipboard.writeText(text); toast(say('链接已复制，请只发给自己的设备')) } catch { showText('同步链接', text) }
}
async function relayChange() {
  const said = await askAll('中转服务器', '平时用 iroh 的公共服务器，在国外，免费但不保证一直可用。可以换成自己架设的 iroh-relay，留空恢复公共服务器。它只转发加密后的数据。', [['地址', snap.sync.relay, 'text', 'https://relay.example.com']])
  if (said) sendCmd(syncAct('remote', { enabled: true, relay: said[0] }))
}
/** What the code in a picture says, or an empty text. */
const readCode = async picture => {
  const r = await fetch('/api/read-code', { method: 'POST', body: picture })
  return r.ok ? r.text() : ''
}
const joinBy = text => text.startsWith(JOIN) ? joinTo(text) : toast(say(text ? '这不是播放器的同步二维码' : '图片里没有找到二维码'))
function scanPicture() {
  const input = document.createElement('input')
  input.type = 'file'; input.accept = 'image/*'
  input.onchange = async () => { if (input.files[0]) joinBy(await readCode(input.files[0])) }
  input.click()
}
async function scanJoin() {
  if (!navigator.mediaDevices?.getUserMedia) { toast(say('这个浏览器不能在这里使用相机，请选择二维码的截图')); return scanPicture() }
  const box = document.createElement('dialog')
  let stream, open = true
  box.className = 'pick join-scan'
  box.innerHTML = `<strong>扫描二维码</strong><div class="join-film"><video playsinline muted autoplay></video><i></i></div><p class="p-note">对准另一台设备上的二维码</p>
    <div class="pick-end"><button class="btn" data-picture>从图片识别</button><button class="btn" data-shut>取消</button></div>`
  box.onclose = () => { open = false; stream?.getTracks().forEach(t => t.stop()); box.remove() }
  box.querySelector('[data-shut]').onclick = () => box.close()
  box.querySelector('[data-picture]').onclick = () => { box.close(); scanPicture() }
  document.body.append(box); box.showModal()
  try { stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: 'environment', width: { ideal: 1280 } }, audio: false }) } catch (e) {
    if (open) { box.close(); toast(say(e.name === 'NotAllowedError' ? '没有使用相机的权限，请在系统设置里允许，或者选择二维码的截图' : '没有找到相机，请选择二维码的截图')) }
    return
  }
  if (!open) return stream.getTracks().forEach(t => t.stop())
  const film = box.querySelector('video'), canvas = document.createElement('canvas')
  film.srcObject = stream; film.play().catch(() => {})
  let wrong = ''
  while (open) {
    await new Promise(done => setTimeout(done, 250))
    if (!open || !film.videoWidth) continue
    const scale = Math.min(1, 900 / Math.max(film.videoWidth, film.videoHeight))
    canvas.width = film.videoWidth * scale; canvas.height = film.videoHeight * scale
    canvas.getContext('2d').drawImage(film, 0, 0, canvas.width, canvas.height)
    const picture = await new Promise(done => canvas.toBlob(done, 'image/jpeg', .85))
    const text = picture ? await readCode(picture).catch(() => '') : ''
    if (!open || !text) continue
    if (text.startsWith(JOIN)) { box.close(); joinBy(text) } else if (text !== wrong) { wrong = text; toast(say('这不是播放器的同步二维码')) }
  }
}
