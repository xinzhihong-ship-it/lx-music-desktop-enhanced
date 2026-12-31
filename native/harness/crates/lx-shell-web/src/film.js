// The video of a plugin: one or many episodes, controls and the whole screen, the same in every window. What
// decodes is up to the device: MPV on Windows and Linux, MediaCodec on Android, and otherwise the web view with
// the decoder of the system (AVFoundation on Apple's). `api.native(order)` answers with a state, or is missing.
// The first picture of an episode takes the place of the last one of the episode before, never a black one.
const lxFilm = (box, api) => {
  const words = text => api.say ? api.say(text) : text
  const icon = d => `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${d}"/></svg>`
  const PLAY = 'M8 5v14l11-7z', PAUSE = 'M6 5h4v14H6zM14 5h4v14h-4z', NEXT = 'M6 6v12l9-6zM16 6h2v12h-2z', PREV = 'M18 6v12l-9-6zM6 6h2v12H6z'
  const FULL = 'M4 9V4h5v2H6v3zM15 4h5v5h-2V6h-3zM6 15v3h3v2H4v-5zM18 15h2v5h-5v-2h3z', SMALL = 'M9 4v5H4V7h3V4zM20 9h-5V4h2v3h3zM4 15h5v5H7v-3H4zM15 15h5v2h-3v3h-2z'
  const LOUD = 'M4 9v6h4l5 4V5L8 9zM16 8.5a4.5 4.5 0 0 1 0 7z', MUTE = 'M4 9v6h4l5 4V5L8 9zM16 9l5 6-1 1-5-6zM20 8l1 1-5 6-1-1z'
  box.classList.add('lx-film')
  box.tabIndex = 0
  box.innerHTML = `<div class="film-pic"><video playsinline webkit-playsinline></video><video playsinline webkit-playsinline></video><div class="film-note" role="status"><i></i><span></span><p data-f="aid"></p><code data-f="line"></code><div><button type="button" data-f="retry"></button><button type="button" data-f="first"></button><button type="button" data-f="second"></button></div></div></div>
<div class="film-bar"><button type="button" data-f="prev" title="${words('上一集')}">${icon(PREV)}</button><button type="button" data-f="play" title="${words('播放')}">${icon(PLAY)}</button><button type="button" data-f="next" title="${words('下一集')}">${icon(NEXT)}</button><span class="film-time">0:00</span><input type="range" data-f="seek" min="0" max="1000" value="0" aria-label="${words('进度')}"><span class="film-left">0:00</span><button type="button" data-f="auto" class="film-word">${words('连播')}</button><select data-f="rate" title="${words('倍速')}">${[0.5, 0.75, 1, 1.25, 1.5, 2, 3].map(r => `<option value="${r}">${r}×</option>`).join('')}</select><select data-f="source" title="${words('画质')}"></select><button type="button" data-f="mute" title="${words('静音')}">${icon(LOUD)}</button><input type="range" data-f="volume" min="0" max="100" aria-label="${words('音量')}"><button type="button" data-f="full" title="${words('全屏')}">${icon(FULL)}</button></div>`
  const $ = name => box.querySelector(`[data-f="${name}"]`), pic = box.querySelector('.film-pic'), bar = box.querySelector('.film-bar'), note = box.querySelector('.film-note')
  const videos = [...pic.querySelectorAll('video')]
  const kept = (() => { try { return JSON.parse(localStorage.getItem('lx-film') || '{}') } catch (e) { return {} } })()
  const set = { volume: 100, muted: false, rate: 1, auto: true, source: '', ...kept }
  const keep = () => { try { localStorage.setItem('lx-film', JSON.stringify(set)) } catch (e) {} }
  const clock = s => { s = Math.max(0, Math.floor(s || 0)); const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60; return (h ? h + ':' + String(m).padStart(2, '0') : m) + ':' + String(s % 60).padStart(2, '0') }

  let items = [], index = -1, given = null, about = {}, paused = false, gone = false, seq = 0
  let state = {}, engine = null, opened = '', wantedAt = 0, tries = 0, needed = '', told = 0, dragging = false, error = '', ahead = '', begun = false
  const sourcesOf = item => item ? item.sources && item.sources.length ? item.sources : item.url ? [{ name: '', url: item.url }] : [] : []
  // Another film at the same number: by the name the plugin gives it, or what stands there.
  const workOf = (data, i) => { const item = data.items[i]; return data.id || item && (item.title || data.items.length < 2 && sourcesOf(item)[0] && sourcesOf(item)[0].url.split('?')[0]) || '' }
  // Apple's decoder may only dislike the name the file has for its pictures: the shell can change that on the way.
  const tried = new Set()
  let mends = false
  const addressOf = source => route && !/\.m3u8([?#]|$)/i.test(source.url) ? api.own(source.url) : api.mend && (mends || tried.has(source.url)) ? api.mend(source.url) : source.url
  // The player plays the sound of the web view: that is let out only of what comes from the page's own address, and
  // stays so for a video element that was used like this once. Streams in pieces are not let out at all.
  let route = null, routed = false
  // One this device has failed to decode makes way for another of the same episode.
  const cannot = new Set()
  const sourceOf = item => { const all = sourcesOf(item), can = all.filter(s => !cannot.has(s.url)); return can.find(s => s.name === set.source) || can[0] || all[0] }
  const tell = (type, more) => api.send({ type, index, ...more })
  // What the plugin was told of episodes chosen here. It comes back as its own index a moment later, maybe when the next
  // one has been chosen already, and is no wish to go there again.
  let own = []
  const chosen = () => { own.push([index, Date.now()]); tell('play') }
  const echo = to => { own = own.filter(o => Date.now() - o[1] < 10000); const i = own.findIndex(o => o[0] === to); own = own.slice(i + 1); return i >= 0 }
  const progress = () => { if (begun) { told = Date.now(); tell('progress', { position: state.position || 0, duration: state.duration || 0, paused }) } }

  // ---- The decoder of the web view: two of them, one plays while the other gets ready.
  const web = (() => {
    let at = 0, names = ['', ''], failed = '', refused = '', unlocked = false, sink = ''
    // Chromium accepts the device before the first sound and may still begin with the usual one. Told again while it
    // plays it moves for certain; until then the element is silent.
    const moved = new WeakSet(), unsure = v => !!sink && !!v.setSinkId && !moved.has(v)
    const again = async v => {
      if (!unsure(v)) return
      moved.add(v)
      try { await v.setSinkId(''); await v.setSinkId(sink) } catch (e) { if (api.lost) api.lost() }
      v.volume = set.volume / 100
    }
    const now = () => videos[at], spare = () => videos[1 - at]
    const drop = i => { names[i] = ''; videos[i].removeAttribute('src'); videos[i].load() }
    const show = () => videos.forEach((v, i) => v.classList.toggle('on', i === at))
    const dress = v => { v.volume = unsure(v) ? 0 : set.volume / 100; v.muted = set.muted; v.defaultPlaybackRate = v.playbackRate = set.rate }
    const go = v => { hand(v); const p = v.play(); if (p) p.catch(e => { if (v === now() && e.name === 'NotAllowedError') { paused = true; blocked = true; draw() } }) }
    // Also at the usual device again: what was taken once sounds only through `route`.
    const hand = v => { if (route && v.src.startsWith(location.origin)) route.starts(v); else if (routed) api.lost() }
    let blocked = false
    // The device its sound comes from, as the browser calls it.
    const place = v => { if (v.setSinkId && v.sinkId !== sink) v.setSinkId(sink).catch(() => { if (api.lost) api.lost() }) }
    // Not found and not understood have the same number. What browsers say about it differs: Chromium has words only
    // for the first, Safari for neither.
    const why = v => {
      const { code, message = '' } = v.error
      if (code === 3) return 'decode'
      if (code !== 4) return 'network'
      if (/DEMUXER|DECODER|CODEC|NS_ERROR_DOM_MEDIA/i.test(message)) return 'decode'
      if (/\.m3u8([?#]|$)/i.test(v.src) && !v.canPlayType('application/vnd.apple.mpegurl')) return 'decode'
      if (/^\d{3}\b|MEDIA_ELEMENT_ERROR/.test(message)) return 'missing'
      return !message && +(/Chrome\/(\d+)/.exec(navigator.userAgent) || [])[1] > 79 ? 'decode' : 'source'
    }
    const turn = () => {
      const old = at
      at = 1 - at; failed = ''
      dress(now()); if (!paused) go(now())
      // Its first picture is there: the last one of the other may go.
      const was = names[old]
      show(); setTimeout(() => { if (at !== old && was && names[old] === was) { videos[old].pause(); drop(old) } }, 400)
    }
    videos.forEach((v, i) => {
      v.addEventListener('playing', () => again(v))
      v.addEventListener('error', () => { if (i === at && names[i] && v.error) failed = why(v); else if (i !== at && !names[i].startsWith('open')) { refused = names[i]; names[i] = '' } })
      v.addEventListener('ended', () => { if (i === at && names[1 - i] && !names[1 - i].startsWith('open') && videos[1 - i].readyState >= 2 && set.auto) turn() })
      v.addEventListener('loadeddata', () => { if (i !== at && names[i] && names[i].startsWith('open')) { names[i] = names[i].slice(5); turn() } })
    })
    return {
      name: 'web',
      unlock() { if (!unlocked) { unlocked = true; if (!names[1 - at]) spare().load() } },
      open(name, url, from) {
        failed = ''; blocked = false
        // The picture on screen stays until the new one is there.
        const i = names[at] && now().videoWidth ? 1 - at : at, v = videos[i]
        if (i !== at) { now().pause(); names[i] = 'open ' + name } else names[i] = name
        v.src = from > 0 ? url.split('#')[0] + '#t=' + from.toFixed(2) : url
        v.preload = 'auto'; dress(v); v.load(); this.opening = i !== at ? name : ''
        if (!paused) go(v)
        show()
      },
      next(name, url) {
        const i = 1 - at
        if (names[i].startsWith('open') || names[i] === name || name && name === refused) return
        if (!name) return names[i] && drop(i)
        const left = now().duration - now().currentTime, b = now().buffered
        if (!(left < 60 || b.length && b.end(b.length - 1) >= now().duration - 1)) return
        names[i] = name; videos[i].src = url; videos[i].preload = 'auto'; videos[i].muted = true; videos[i].load()
      },
      pause(on) { blocked = false; on ? videos.forEach(v => v.pause()) : go(now()) },
      seek(to) { now().currentTime = to },
      sound() { dress(now()) },
      output(id) { sink = id; videos.forEach(v => { if (!v.paused && v.readyState > 2) moved.add(v); else dress(v); place(v) }) },
      // While another one opens, that is the one the sound will come from.
      local() { const i = names.findIndex(n => n.startsWith('open')); return (i >= 0 ? videos[i] : now()).src.startsWith(location.origin) },
      tap() { for (const v of videos) if (!v.paused && v.src) hand(v) },
      close() { drop(0); drop(1) },
      state() {
        const wait = names.findIndex(n => n.startsWith('open')), v = wait >= 0 ? videos[wait] : now(), b = v.buffered
        let more = 0
        for (let i = 0; i < b.length; i++) if (b.start(i) <= v.currentTime + 0.1 && b.end(i) > v.currentTime) more = b.end(i) - v.currentTime
        // Some browsers play the sound of a format whose pictures they do not know.
        const blind = v.readyState >= 2 && v.currentTime > 1.5 && !v.videoWidth
        const bad = wait >= 0 && v.error ? why(v) : failed || (blind ? 'decode' : '')
        const q = v.getVideoPlaybackQuality ? v.getVideoPlaybackQuality() : { totalVideoFrames: v.webkitDecodedFrameCount || 0, droppedVideoFrames: v.webkitDroppedFrameCount || 0 }
        return { open: true, name: wait >= 0 ? names[wait].slice(5) : names[at], loaded: v.readyState >= 1, error: bad, position: v.currentTime, duration: isFinite(v.duration) ? v.duration : 0, paused: v.paused, blocked, waiting: !v.paused && v.readyState < 3, ended: v.ended, width: v.videoWidth, height: v.videoHeight, frame: q.totalVideoFrames, dropped: q.droppedVideoFrames, ahead: more, decoder: 'system' }
      },
    }
  })()

  // ---- A decoder of the shell, whose picture lies over the page.
  const native = api.native && (() => {
    let last = {}, busy = false, place = '', sent = ''
    const ask = async (o, mine) => {
      try { const s = await api.native(o); if (s && (!under || mine)) last = s } catch (e) { if (!under || mine) last = { open: false } }
      return last
    }
    // One after the other. Nobody asks how it goes meanwhile: a decoder that is still starting is not one that is gone.
    let line = Promise.resolve(), under = 0
    const order = o => { under++; return line = line.then(() => ask(o, true)).then(s => { under--; return s }) }
    const spot = () => {
      const r = pic.getBoundingClientRect(), full = box.classList.contains('film-full')
      let top = Math.max(0, r.top), bottom = Math.min(innerHeight, r.bottom)
      if (full) { if (!box.classList.contains('film-idle')) bottom = Math.min(bottom, bar.getBoundingClientRect().top) }
      else for (let up = box.parentElement; up; up = up.parentElement) if (up.scrollHeight > up.clientHeight + 1 || up.classList.contains('stage')) { const u = up.getBoundingClientRect(); top = Math.max(top, u.top); bottom = Math.min(bottom, u.bottom) }
      // Menus and messages of the page lie below the picture, so it makes way for them.
      const x = r.left + r.width / 2, over = [[x, top + 4], [x, (top + bottom) / 2], [x, bottom - 4], [r.left + 12, bottom - 4], [r.right - 12, bottom - 4]]
      const clear = bottom - top > 24 && over.every(([a, b]) => { const el = document.elementFromPoint(a, b); return !el || box.contains(el) })
      const on = clear && note.hidden && !document.hidden && state.width > 0 && !gone
      return { at: [r.left, r.top, r.width, r.height].map(n => Math.round(n * 100) / 100), seen: [top, bottom].map(n => Math.round((n - r.top) * 100) / 100), on, scale: devicePixelRatio, full }
    }
    const lay = async () => {
      if (busy) return
      const p = spot(), text = JSON.stringify(p)
      if (text === place) return
      place = text; busy = true
      await ask({ op: 'place', ...p })
      busy = false
    }
    return {
      name: 'native', ask, lay,
      unlock() {},
      open: (name, url, at) => { sent = ''; last = { ...last, open: true, name, error: '', loaded: false, ended: false, position: at || 0 }; return order({ op: 'open', name, url, at, paused, volume: set.volume, muted: set.muted, rate: set.rate }) },
      next(name, url) { if (sent !== name) { sent = name; order({ op: 'next', name, url }) } },
      pause: on => order({ op: 'pause', on }),
      seek: to => order({ op: 'seek', to }),
      sound() { order({ op: 'volume', volume: set.volume, muted: set.muted }); order({ op: 'rate', rate: set.rate }) },
      close() { last = {}; place = ''; order({ op: 'close' }) },
      look: () => under ? Promise.resolve(last) : ask({ op: 'state' }),
      state: () => last,
    }
  })()

  // ---- What plays.
  const nameOf = (i, source) => `${i}|${source.name}|${seq}`
  const open = (from, again) => {
    const item = items[index], source = sourceOf(item)
    error = ''; ahead = ''
    if (!again) tries = pushed = 0
    wantedAt = from || 0
    // Without an address the one before does not go on behind the message.
    if (!source) { if (opened) engine.pause(true); opened = ''; moved = Date.now(); ask(index, false); return draw() }
    seq++
    opened = nameOf(index, source)
    engine.open(opened, addressOf(source), wantedAt)
    moved = Date.now(); lastAt = -1
    draw()
  }
  const ask = (i, failed) => {
    const key = i + (failed ? '!' : '')
    if (needed === key) return
    needed = key
    api.send({ type: 'need', index: i, failed: !!failed })
  }
  const jump = (i, from, wished) => {
    if (i < 0 || i >= items.length) return
    progress(); needed = ''; begun = false
    index = i; paused = false; state = { ...state, position: 0, duration: 0, ended: false }
    open(from); if (wished) { own = []; tell('play') } else chosen()
  }
  const pause = on => {
    paused = on
    if (!on && state.ended) { engine.seek(0); state.ended = false }
    if (!on && error) return retry()
    if (opened) engine.pause(on); if (!on && api.quiet) api.quiet()
    progress(); draw()
  }
  const retry = () => { const at = state.position || wantedAt; needed = ''; paused = false; error = ''; open(at) }
  const trouble = why => {
    const source = sourceOf(items[index]), at = state.position || wantedAt
    if (api.mend && engine === web && (why === 'decode' || why === 'source') && source && !tried.has(source.url)) { tried.add(source.url); if (!mends) return open(at) }
    if ((why === 'decode' || why === 'source' || why === 'missing') && source && !cannot.has(source.url)) { cannot.add(source.url); if (sourceOf(items[index]) !== source) return open(at) }
    // Once more at the same place, then another address or quality from the plugin.
    if (tries++ < 1) return open(state.position || wantedAt, true)
    if (engine === native && why === 'gone') { native.close(); engine = web; tries = 0; fell = true; return open(state.position || wantedAt, true) }
    // An engine of the user has its own words for it.
    error = engine === native && state.message ? state.message : why === 'decode' ? '这台设备不能播放这种格式的视频' : why === 'source' ? '视频没有加载成功，或者这台设备不能播放这种格式' : '视频没有加载成功'
    failedUrl = (sourceOf(items[index]) || {}).url || ''
    fault = why; none = false
    if (engine === web) web.pause(true)
    ask(index, true); tell('error', { message: error })
    draw()
  }
  // The plugin was asked for an address. If none comes, or one that is not allowed, that is said instead of waiting for ever.
  const lacks = () => {
    const { refused } = items[index] || {}
    if (opened || error || index < 0 || !items.length || Date.now() - moved < (refused ? 3000 : 30000)) return
    error = refused ? words('插件给的视频地址不能用：{}').replace('{}', words(refused)) : '插件没有给出这一集的地址'
    fault = 'address'; failedUrl = ''; tell('error', { message: error }); draw()
  }
  // ---- What helps where this device cannot play it: an MPV, which begins by itself as soon as it is there, or another player.
  let fault = '', fell = false, none = false, mpv = null, looked = 0
  const helpless = () => !!error && (fault === 'decode' || fault === 'source') && !!failedUrl
  const VLC = 'https://www.videolan.org/vlc/'
  const useMpv = () => { const at = state.position || wantedAt; web.close(); engine = native; cannot.clear(); needed = ''; paused = false; open(at) }
  // Another engine was chosen than the one that plays more formats.
  const other = () => !!(by && by !== 'video.mpv' && api.mpv && api.mpv.choose)
  const askMpv = async () => {
    if (!api.mpv || engine !== web && !other() || fell && !other() || !helpless() || Date.now() - looked < 1000) return
    looked = Date.now()
    const now = await api.mpv.look().catch(() => null)
    if (gone || engine !== web && !other() || !helpless()) return
    if (now) mpv = now
    if (mpv && mpv.found && native && !other()) { const s = await native.look(); if (!gone && engine === web && helpless() && s.ready) useMpv() }
  }
  const copy = text => () => { if (api.copy) api.copy(text) }
  const aid = () => {
    if (!helpless()) return null
    if (other()) {
      if (!mpv) return null
      const load = !mpv.found && mpv.megabytes
      return { text: words(load ? '换成 MPV 视频引擎就能播放，要从 mpv 官方下载约 {} MB' : '换成 MPV 视频引擎就能播放').replace('{}', load), acts: [[words('换成 MPV'), () => { looked = 0; api.mpv.choose(!!load && !mpv.installing) }]] }
    }
    if (engine === web && api.mpv) {
      if (!mpv || fell) return null
      const get = () => { looked = 0; api.mpv.install() }
      if (mpv.found) return null
      if (mpv.installing) return { text: words(mpv.note), acts: [[words('取消'), () => { looked = 0; api.mpv.stop() }]] }
      if (mpv.failed) return { text: words(mpv.note), acts: [[words('重新安装 MPV'), get]] }
      if (mpv.megabytes) return { text: words('装上 MPV 就能播放。从 mpv 官方下载，约 {} MB，装好后接着放').replace('{}', mpv.megabytes), acts: [[words('安装 MPV 并播放'), get]] }
      if (mpv.line) return { text: words('装上 MPV 就能播放。在终端运行下面这行，装好后接着放'), line: mpv.line, acts: [[words('复制命令'), copy(mpv.line)]] }
      return { text: words('装上 MPV 就能播放，装好后接着放'), acts: api.visit ? [[words('打开 MPV 主页'), () => api.visit('https://mpv.io/installation/')]] : [] }
    }
    if (api.other) return none ? { text: words('没有找到能播放它的应用，可以先装一个 VLC'), acts: [[words('下载 VLC'), () => api.visit(api.vlc || VLC)]] }
      : { text: words('可以用这台设备上的其他播放器打开，例如 VLC'), acts: [[words('用其他播放器打开'), async () => { none = !!(await api.other(failedUrl) || {}).none; draw() }]] }
    return api.visit ? { text: words(api.mend ? '系统的解码器不认识这种格式。可以复制地址，用 VLC 打开' : '这个浏览器播不了它。可以用 LX Music 桌面版播放，或者复制地址，用 VLC 打开'), acts: [[words('复制视频地址'), copy(failedUrl)], [words('下载 VLC'), () => api.visit(VLC)]] } : null
  }
  let help = null
  let begged = false
  let moved = Date.now(), lastAt = -1, failedUrl = '', pushed = 0
  // A program of its own may take long to start. Later, and in the page, nothing for 25 seconds means that it is gone.
  const patience = () => engine === native && !begun ? 60000 : 25000
  const turnOf = name => { const i = parseInt(name, 10); return i >= 0 && String(name).endsWith('|' + seq) ? i : -1 }
  const step = async () => {
    if (gone || !engine || changing) return
    if (engine === native) await native.look()
    if (gone || changing) return
    if (error) askMpv()
    lacks()
    const s = engine.state()
    if (opened && s.name && s.name === ahead) {
      // The next one has begun by itself.
      begun = false; index = turnOf(ahead); opened = ahead; ahead = ''; tries = pushed = 0; needed = ''; wantedAt = 0
      state = s; chosen(); if (api.quiet) api.quiet()
    }
    if (s.name && s.name !== opened) { if (opened && !error && !paused && Date.now() - moved > patience()) { moved = Date.now(); trouble('network') } return draw() }
    const before = state
    state = s
    if (s.blocked) { paused = true; if (api.allow && !begged) { begged = true; api.allow() } }
    // It was only slow.
    if (error && fault === 'network' && engine === native && s.open && !s.error && s.width && before.name === s.name && s.position > before.position) { error = ''; paused = !!s.paused }
    if (opened && !error) {
      if (engine === native && s.open === false) trouble('gone')
      else if (s.error) trouble(s.error)
      if (s.width && s.position > 0 && !begun) { begun = true; if (tried.has((sourceOf(items[index]) || {}).url)) mends = true; if (!paused && api.quiet) api.quiet(); progress() }
      if (s.position !== lastAt || paused || s.ended || dragging) { lastAt = s.position; moved = Date.now(); pushed = Math.min(pushed, 1); if (s.position > wantedAt + 3) tries = pushed = 0 }
      else if (Date.now() - moved > patience()) { moved = Date.now(); trouble('network') }
      // After a change on a slow line the player of Apple may stay at one picture for half a minute, although it has what
      // follows. Pausing, moving and another speed do not wake it, only opening it again does.
      else if (engine === web && s.width && !s.paused && !s.waiting && !document.hidden && s.ahead > 2 && pushed < 2 && Date.now() - moved > (pushed ? 10000 : 2500)) { pushed++; return open(s.position, true) }
      if (s.ended && !before.ended) { progress(); if (index + 1 < items.length && set.auto) jump(index + 1); else tell('ended') }
      if (Date.now() - told > 10000 && begun && !paused) progress()
      const item = set.auto && items[index + 1], source = sourceOf(item)
      if (source && begun) engine.next(ahead = nameOf(index + 1, source), addressOf(source))
      else { if (ahead) { ahead = ''; engine.next('', '') } if (item && !source && s.duration && s.duration - s.position < 90) ask(index + 1, false) }
    }
    draw()
  }
  const draw = () => {
    if (gone) return
    const wait = !error && (!opened || !state.width || state.waiting && !paused && !state.ended)
    // A short wait is not worth a message, and the picture stays behind it.
    if (!wait) note.since = 0; else note.since = note.since || Date.now()
    const seen = engine === native ? state.width : videos.some(v => v.classList.contains('on') && v.videoWidth)
    const asks = !error && paused && state.blocked, over = asks || wait && (!seen || Date.now() - note.since > 900)
    note.hidden = !(error || over)
    note.classList.toggle('bad', !!error || !!asks)
    const line = words(error || (asks ? '点一下开始播放' : '正在加载…'))
    if (note.children[1].textContent !== line) note.children[1].textContent = line
    help = aid()
    const say = (name, text) => { const el = $(name); el.hidden = !text; if (text && el.textContent !== text) el.textContent = text }
    say('retry', error && words('重试')); say('aid', help && help.text); say('line', help && help.line)
    say('first', help && help.acts[0] && help.acts[0][0]); say('second', help && help.acts[1] && help.acts[1][0])
    const put = (el, d) => { const p = el.querySelector('path'); if (p.getAttribute('d') !== d) p.setAttribute('d', d) }
    put($('play'), paused || state.ended ? PLAY : PAUSE)
    put($('mute'), set.muted || !set.volume ? MUTE : LOUD)
    put($('full'), box.classList.contains('film-full') ? SMALL : FULL)
    $('prev').disabled = index <= 0; $('next').disabled = index + 1 >= items.length
    $('prev').hidden = $('next').hidden = $('auto').hidden = items.length < 2
    $('auto').classList.toggle('on', set.auto)
    if (!dragging) $('seek').value = state.duration ? Math.round(state.position / state.duration * 1000) : 0
    box.querySelector('.film-time').textContent = clock(dragging ? $('seek').value / 1000 * (state.duration || 0) : state.position)
    box.querySelector('.film-left').textContent = clock(state.duration)
    $('volume').value = set.muted ? 0 : set.volume
    if (document.activeElement !== $('rate')) $('rate').value = String(set.rate)
    const all = sourcesOf(items[index]), list = all.map(s => s.name).join('\n'), pick = $('source')
    if (pick.list !== list) { pick.list = list; pick.replaceChildren(...all.map(s => new Option(s.name, s.name))) }
    pick.hidden = all.length < 2
    const now = sourceOf(items[index]); if (now && document.activeElement !== pick) pick.value = now.name
    box.dataset.state = error ? 'error' : wait ? 'wait' : paused ? 'paused' : 'playing'
    box.dataset.index = index
    if (native) native.lay()
    report()
  }

  // ---- Controls that a plugin draws in place of the usual ones: a page closed off from this one and the network. It hears
  // how things are and says what to do.
  const FRAME = accent => `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:"><style>:root{color-scheme:dark;--accent:${accent}}html,body{margin:0;height:100%;overflow:hidden;background:transparent;color:#fff;font:13px system-ui,"Segoe UI","PingFang SC","Microsoft YaHei UI",sans-serif;user-select:none;-webkit-user-select:none}</style><script>var lx=function(){var hears=[],last=null,moved=0,say=function(d,v){parent.postMessage({lx:{do:d,value:v}},'*')};addEventListener('message',function(e){if(e.source!==parent)return;last=e.data;hears.forEach(function(f){f(last)})});['mousemove','touchstart','click'].forEach(function(n){addEventListener(n,function(){var t=Date.now();if(t-moved>300){moved=t;say('stir')}},true)});addEventListener('keydown',function(e){if(/^(INPUT|SELECT|TEXTAREA)$/.test(e.target.tagName)||e.ctrlKey||e.altKey||e.metaKey)return;if([' ','ArrowLeft','ArrowRight','f','m','Escape'].indexOf(e.key)>=0){e.preventDefault();say('key',e.key)}});return{send:say,on:function(f){hears.push(f);if(last)f(last)}}}()</` + 'script>'
  let skin = null, skinned = '', reported = ''
  const report = () => {
    if (!skin || !skin.there) return
    const item = items[index] || {}, now = sourceOf(item), round = n => Math.round((n || 0) * 10) / 10
    const data = { title: item.title || '', index, items: items.map(i => i.title || ''), position: round(state.position), duration: round(state.duration), paused, waiting: box.dataset.state === 'wait', ended: !!state.ended, error, volume: set.volume, muted: set.muted, rate: set.rate, auto: set.auto, source: now ? now.name : '', sources: sourcesOf(item).map(s => s.name), full: box.classList.contains('film-full') }
    const text = JSON.stringify(data)
    if (text !== reported) { reported = text; skin.contentWindow.postMessage(data, '*') }
  }
  const wear = it => {
    const page = it && it.html || '', key = page && it.height + '|' + page
    if (key === skinned) return
    skinned = key; reported = ''
    if (skin) skin.remove()
    skin = null
    box.classList.toggle('film-dressed', !!page)
    bar.style.height = page ? Math.max(32, Math.min(240, +it.height || 64)) + 'px' : ''
    if (page) {
      const view = skin = document.createElement('iframe')
      view.setAttribute('sandbox', 'allow-scripts')
      // Until it is there some browsers show a white area.
      view.style.opacity = 0
      view.onload = () => { view.there = true; view.style.opacity = ''; reported = ''; report() }
      view.srcdoc = FRAME(getComputedStyle(box).getPropertyValue('--accent').trim() || '#fa586a') + page
      bar.append(view)
    }
    draw()
  }
  const number = (v, from, to) => typeof v === 'number' && isFinite(v) ? Math.max(from, Math.min(to, v)) : null
  const ordered = e => {
    if (!skin || e.source !== skin.contentWindow || !e.data || typeof e.data.lx !== 'object' || !e.data.lx || !engine) return
    const { do: what, value } = e.data.lx, n = number(value, 0, 1e6)
    if (what !== 'key') stir()
    const does = {
      play: () => pause(false), pause: () => pause(true), toggle: () => pause(!(paused || state.ended)), retry, prev: () => jump(index - 1), next: () => jump(index + 1),
      episode: () => { if (n !== null && n !== index) jump(Math.floor(n)) }, seek: () => { if (n !== null) go(n) },
      volume: () => { if (n !== null) { set.volume = Math.min(100, n); set.muted = false; keep(); engine.sound() } }, mute: () => { set.muted = value === undefined ? !set.muted : !!value; keep(); engine.sound() },
      rate: () => { if (n) { set.rate = number(n, 0.25, 4); keep(); engine.sound() } }, auto: () => { set.auto = value === undefined ? !set.auto : !!value; keep() },
      source: () => { if (sourcesOf(items[index]).some(s => s.name === value)) { set.source = value; keep(); open(state.position) } },
      full: () => full(value === undefined ? !box.classList.contains('film-full') : !!value), key: () => key(value),
    }[what]
    if (does) { does(); draw() }
  }
  addEventListener('message', ordered)

  // ---- The whole screen.
  // The page around may be shorter without the video, and the window takes a moment to be small again.
  const back = () => { if (api.back) { api.back(); setTimeout(() => { if (!gone) api.back() }, 400) } }
  const full = on => {
    if (on === box.classList.contains('film-full')) return
    box.classList.toggle('film-full', on); stir()
    if (!on) back()
    if (api.full) api.full(on)
    else if (on && box.requestFullscreen) box.requestFullscreen().catch(() => {})
    else if (!on && document.fullscreenElement) document.exitFullscreen().catch(() => {})
    draw()
  }
  const left = () => { if (!document.fullscreenElement && !api.full) full(false) }
  let still = 0
  const stir = () => { box.classList.remove('film-idle'); clearTimeout(still); still = setTimeout(() => { if (box.classList.contains('film-full') && !paused && !dragging && !error && !bar.contains(document.activeElement && document.activeElement.tagName === 'SELECT' ? document.activeElement : null)) { box.classList.add('film-idle'); draw() } }, 2800) }

  // After a finger the browser makes up a mouse that moves, up to 1.6 seconds later. It is not one.
  let tapped = 0, tap = 0, felt = 0, turned = 0
  const byFinger = () => Date.now() - felt < 2500
  const touch = () => {
    // One tap pauses, two change the size. On a touch screen the first one brings the controls back.
    const hidden = box.classList.contains('film-idle'), now = Date.now()
    stir()
    if (paused && state.blocked) { tapped = 0; return pause(false) }
    if (now - tapped < 300) { clearTimeout(tap); tapped = 0; turned = now; return full(!box.classList.contains('film-full')) }
    tapped = now
    if (hidden && (byFinger() || matchMedia('(pointer: coarse)').matches)) return draw()
    tap = setTimeout(() => pause(!paused), 260)
  }
  const press = name => ({
    play: () => pause(!(paused || state.ended)), prev: () => jump(index - 1), next: () => jump(index + 1), retry,
    first: () => { if (help && help.acts[0]) help.acts[0][1]() }, second: () => { if (help && help.acts[1]) help.acts[1][1]() },
    auto: () => { set.auto = !set.auto; keep(); draw() }, mute: () => { set.muted = !set.muted; keep(); engine.sound(); draw() }, full: () => full(!box.classList.contains('film-full')),
  })[name]
  box.addEventListener('click', e => {
    if (engine) engine.unlock()
    const b = e.target.closest('button[data-f]')
    if (b) { stir(); return press(b.dataset.f)() }
    if (pic.contains(e.target)) touch()
  })
  // An iPhone makes one click and a double one of two quick taps.
  box.addEventListener('dblclick', e => {
    if (!byFinger() || !pic.contains(e.target) || Date.now() - turned < 700) return
    clearTimeout(tap); tapped = 0; turned = Date.now(); full(!box.classList.contains('film-full'))
  })
  // An iPhone gives the click of a first tap up to 1.6 seconds late. The buttons go by the finger itself.
  let finger = null
  box.addEventListener('touchstart', e => { felt = Date.now(); const t = e.touches[0], b = e.touches.length === 1 && e.target.closest('button[data-f]'); finger = b ? { b, x: t.clientX, y: t.clientY } : null }, { passive: true })
  box.addEventListener('touchend', e => {
    const f = finger, t = e.changedTouches[0]; finger = null; felt = Date.now()
    if (!f || !e.cancelable || Math.abs(t.clientX - f.x) > 10 || Math.abs(t.clientY - f.y) > 10) return
    e.preventDefault(); f.b.click()
  }, { passive: false })
  // A finger that comes down just before the controls go away would miss them.
  box.addEventListener('pointerdown', () => { if (!box.classList.contains('film-idle')) stir() })
  box.addEventListener('mousemove', () => { if (byFinger()) return; const hidden = box.classList.contains('film-idle'); stir(); if (hidden) draw() })
  box.addEventListener('input', e => {
    const f = e.target.dataset.f, v = e.target.value
    stir()
    // Drawing now would put the old choice back before `change` reads the new one.
    if (f === 'rate' || f === 'source') return
    if (f === 'seek') dragging = true
    if (f === 'volume') { set.volume = +v; set.muted = false; keep(); engine.sound() }
    draw()
  })
  box.addEventListener('change', e => {
    const f = e.target.dataset.f, v = e.target.value
    if (f === 'seek') { dragging = false; go(v / 1000 * (state.duration || 0)) }
    if (f === 'rate') { set.rate = +v; keep(); engine.sound(); e.target.blur() }
    if (f === 'source') { set.source = v; keep(); e.target.blur(); open(state.position) }
    draw()
  })
  // Before its length is known there is no place to go to.
  const go = to => { if (!state.duration) return; to = Math.max(0, Math.min(state.duration || 0, to)); state.position = to; state.ended = false; engine.seek(to); if (paused === false) engine.pause(false) }
  const key = name => {
    const move = by => { const to = Math.max(0, Math.min(state.duration || 0, (state.position || 0) + by)); state.position = to; engine.seek(to) }
    const does = { ' ': () => pause(!paused), ArrowLeft: () => move(-5), ArrowRight: () => move(5), f: () => press('full')(), m: () => press('mute')(), Escape: box.classList.contains('film-full') && (() => full(false)) }[name]
    if (!does) return false
    stir(); does()
    return true
  }
  box.addEventListener('keydown', e => {
    if (e.target.tagName === 'SELECT' || e.ctrlKey || e.altKey || e.metaKey) return
    if (key(e.key)) { e.preventDefault(); e.stopPropagation() }
  })
  document.addEventListener('fullscreenchange', left)
  const beat = setInterval(step, 250), follow = native && setInterval(() => native.lay(), 60)
  // The video engine in the plugin centre. Without one of the shell the decoder of the web view does it.
  let by = '', changing = false
  const pick = async () => {
    if (!native) return web
    // A plugin that was just chosen needs a moment to start.
    const own = by && !by.startsWith('video.'), end = Date.now() + 7000
    let there = (await native.look()).ready
    while (own && !there && !gone && Date.now() < end) { await new Promise(done => setTimeout(done, 250)); there = (await native.look()).ready }
    return there ? native : web
  }
  const change = async id => {
    const first = !by
    by = id
    if (!native || !engine || first && id.startsWith('video.')) return
    changing = true
    const at = state.position || wantedAt, next = await pick()
    if (gone || by !== id) return
    changing = false; fell = false; looked = 0; cannot.clear()
    // The decoder of the web view goes on undisturbed, or says again what helps.
    if (next === engine && next === web) return draw()
    engine.close(); engine = next; needed = ''; begun = false; state = { position: at }
    if (index >= 0) open(at)
  }
  const start = async () => {
    engine = await pick()
    if (!gone && index >= 0 && !opened) { open(wantedAt); tell('play') }
  }
  start()
  return {
    get state() { return { ...state, index, paused, error, engine: engine && engine.name, full: box.classList.contains('film-full'), items: items.length } },
    /** What the plugin says now: another `index` than the last time goes there, new addresses are for later. */
    update(data) {
      data = data || {}
      const old = about
      about = { id: data.id, items: items = Array.isArray(data.items) ? data.items : [] }
      const to = Math.max(0, Math.min(items.length - 1, data.index | 0))
      if (data.auto !== undefined && data.auto !== null && given === null && kept.auto === undefined) set.auto = !!data.auto
      if (!items.length) return
      const other = given !== to, changed = index >= 0 && old.items && old.items[index] && index < items.length && workOf(old, index) !== workOf(about, index)
      given = to
      const known = echo(to) && !changed
      if (index < 0) { index = to; wantedAt = +data.at || 0; paused = data.paused === true; if (engine) { open(wantedAt); tell('play') } return }
      if (changed || other && to !== index && !known) return jump(to, +data.at || 0, true)
      if (index >= items.length) return jump(to, 0, true)
      const source = sourceOf(items[index])
      if (source && engine && (!opened || error && source.url !== failedUrl)) open(state.position || wantedAt)
      if (needed === String(index + 1) && sourceOf(items[index + 1])) needed = ''
      draw()
    },
    /** Another video engine was chosen. It goes on at the same place. */
    use(id) { if (id && id !== by) change(id) },
    /** Controls of a plugin, `{ html, height }`, or nothing for the usual ones. */
    wear,
    pause: () => { if (!paused) pause(true) },
    /** Where the web view sends the sound: an id of its own for a device, or '' for the usual one. An engine of the shell knows by itself. */
    output(id) {
      if (id !== 'player') { if (route) route.set(''); if (!routed) web.output(id); routed = false; return }
      if (routed || !api.own) return
      const post = lxSoundPost(() => { routed = false; route.set(''); api.lost() })
      routed = true
      route = route || lxSoundFrame({ say: what => { if (what && what.pcm) post(what) } })
      if (!route) { routed = false; return api.lost() }
      route.set('post')
      // One that comes from the page's own address already goes on without a stop.
      const source = sourceOf(items[index])
      if (engine === web && opened && !error && source && !web.local() && addressOf(source) !== source.url) open(state.position || wantedAt, true)
      web.tap()
    },
    /** The shell lets it begin without a click. */
    play: () => { if (paused && state.blocked) pause(false) },
    pointer(what) { if (what === 'tap') touch(); else { const hidden = box.classList.contains('film-idle'); stir(); if (hidden) draw() } },
    /** The shell has left the whole screen by itself. */
    left() { box.classList.remove('film-full', 'film-idle'); back(); draw() },
    get isFull() { return box.classList.contains('film-full') },
    close() { if (gone) return; progress(); if (box.classList.contains('film-full')) full(false); gone = true; clearInterval(beat); clearInterval(follow); clearTimeout(still); document.removeEventListener('fullscreenchange', left); removeEventListener('message', ordered); web.close(); if (native) native.close() },
  }
}
const LX_FILM_CSS = `.lx-film{position:relative;display:flex;flex-direction:column;background:#000;color:#fff;border-radius:12px;overflow:hidden;outline:none;box-sizing:border-box;font-size:13px;user-select:none;-webkit-user-select:none}
.film-pic{position:relative;flex:1 1 auto;min-height:0;overflow:hidden;background:#000}
.film-pic video{position:absolute;left:0;top:0;width:100%;height:100%;object-fit:contain;background:#000;visibility:hidden}.film-pic video.on{visibility:visible}
.film-note{position:absolute;left:0;top:0;right:0;bottom:0;display:flex;flex-direction:column;align-items:center;justify-content:center;background:rgba(0,0,0,.35);text-align:center;padding:16px}.film-note>*{margin:6px;max-width:100%}.film-note p{opacity:.8;font-size:12px;line-height:1.6;max-width:420px}.film-note code{background:rgba(0,0,0,.45);border-radius:6px;padding:6px 10px;font-size:12px;overflow-wrap:anywhere;user-select:text;-webkit-user-select:text}.film-note div button{margin:4px}.film-note[hidden],.lx-film [hidden]{display:none!important}
.film-note i{width:28px;height:28px;border:3px solid rgba(255,255,255,.25);border-top-color:#fff;border-radius:50%;animation:film-turn .9s linear infinite}.film-note.bad i{display:none}@keyframes film-turn{to{transform:rotate(360deg)}}
.lx-film .film-note button{background:rgba(255,255,255,.16);border-radius:8px;padding:7px 16px}.lx-film .film-note button[data-f=first]{background:var(--accent,#fa586a);color:var(--accent-text,#fff)}
.film-bar{flex:none;display:flex;align-items:center;height:48px;padding:0 10px;background:#111;position:relative;z-index:1}.film-bar>*{flex:none;margin:0 3px}
.lx-film button{border:0;background:none;color:#fff;cursor:pointer;font:inherit}.film-bar button{height:36px;min-width:36px;padding:0 6px;border-radius:8px;display:inline-flex;align-items:center;justify-content:center}.film-bar button:hover{background:rgba(255,255,255,.12)}.lx-film button:disabled{opacity:.3;cursor:default}
.lx-film svg{width:22px;height:22px;fill:currentColor}.film-word{opacity:.55}.film-word.on{opacity:1;color:var(--accent,#fa586a)}
.lx-film select{height:28px;background:rgba(255,255,255,.12);color:#fff;border:0;border-radius:7px;font:inherit;padding:0 4px;max-width:96px}.lx-film option{color:#000;background:#fff}
.lx-film input[type=range]{height:28px;min-width:0;accent-color:var(--accent,#fa586a);cursor:pointer}.lx-film [data-f=seek]{flex:1 1 40px}.lx-film [data-f=volume]{width:72px}.film-time,.film-left{font-variant-numeric:tabular-nums;opacity:.85}
.lx-film.film-full{position:fixed!important;left:0;top:0;right:0;bottom:0;width:100%!important;height:100%!important;max-height:none!important;border-radius:0;z-index:9999;margin:0}
.film-full .film-pic{position:absolute;left:0;top:0;right:0;bottom:0}.film-full .film-bar{position:absolute;left:0;right:0;bottom:0;height:auto;min-height:56px;padding:0 calc(10px + var(--safe-right,0px)) var(--safe-bottom,0px) calc(10px + var(--safe-left,0px));background:rgba(17,17,17,.92)}
.film-dressed .film-bar{padding:0}.film-dressed .film-bar>*{display:none}.film-dressed .film-bar iframe{display:block;margin:0;width:100%;height:100%;border:0;background:transparent}
.film-idle{cursor:none}.film-idle .film-bar{visibility:hidden}
@media (max-width:640px){.lx-film [data-f=volume]{display:none}.film-bar{padding:0 4px}.film-bar>*{margin:0 1px}.film-bar button{min-width:32px;padding:0 3px}.lx-film select{max-width:58px}}`
