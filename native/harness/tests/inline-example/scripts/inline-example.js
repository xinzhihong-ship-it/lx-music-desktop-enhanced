// Public, non-expiring CC BY 3.0 test resources from tests/film/film-test.js.
// In production, obtain short-lived materials inside this resolver and register onCancel.
const films = {
  first: 'https://archive.org/download/Caminandes1LlamaDrama/01_llama_drama_1080p.mp4',
  second: 'https://archive.org/download/Caminandes2GranDillama/02_gran_dillama_1080p.mp4',
}
if (typeof lx.nativeVideo === 'function') lx.nativeVideo(ref => ({ url: films[ref] }))

lx.page({ id: 'example', name: '内嵌视频体验', at: '侧栏', icon: '播放', show: () => ({
  height: 438,
  html: `
<style>
  * { box-sizing:border-box }
  body { margin:0; background:transparent; color:white; font:14px -apple-system,sans-serif }
  #movie { height:100vh; display:flex; flex-direction:column; justify-content:space-between; overflow:auto }
  header,footer { padding:8px; background:rgba(10,15,24,.82) }
  header { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:6px }
  footer { margin-top:auto }
  small,output { display:block; color:#e4e9ef; font-variant-numeric:tabular-nums; line-height:1.5 }
  output { min-height:22px }
  .row { display:flex; gap:5px; align-items:center }
  button { min-width:0; flex:1; min-height:44px; border:0; border-radius:10px; padding:4px; font:inherit;
    background:rgba(255,255,255,.13); color:white; cursor:pointer }
  button:active { background:rgba(255,255,255,.36) }
  button:disabled { opacity:.52 }
  #start { color:#102e25; background:#91f5d3; font-weight:600 }
  #vol { width:30% }
  #bar { width:100%; margin:0 }
  input { height:38px; accent-color:#91f5d3 }
  footer .row + .row { margin-top:5px }
  [hidden] { display:none!important }
  @media (max-height:400px) { header { display:none } }
</style>
<div id="movie" data-lx-native-video>
  <header><strong id="which">Caminandes</strong><small>Blender Foundation · CC BY 3.0</small></header>
  <footer>
    <output id="status">正在检查当前设备的播放能力…</output>
    <div id="controls" hidden>
      <input type="range" id="bar" aria-label="播放位置" value="0" min="0" max="1" step=".1" disabled>
      <div class="row"><button id="start">播放</button><button id="change">换集</button><button id="full">全屏</button><button id="end">停止</button></div>
      <div class="row"><button id="rate">1×</button><button id="mute">开声音</button><input type="range" id="vol" aria-label="视频音量" min="0" step=".05" max="1" value=".3"><button id="auto">连播关</button></div>
    </div>
  </footer>
</div>
<script>
  const v = lx.nativeVideo, by = id => document.getElementById(id)
  const note = text => by('status').textContent = text
  const types = {loading:'加载中', playing:'播放中', paused:'已暂停', ended:'已播完', stopped:'已停止'}
  const problems = {
    domainDenied:'网络地址未获准，请检查媒体域名和网络环境', rangeUnsupported:'片源不支持分段，请换一集',
    sourceFailed:'暂时取不到片源，请重试', network:'网络连接失败，请重试', timeout:'加载超时，请重试',
    badSource:'片源格式不支持，请换一集', audio:'未能接管声音，请先暂停音乐', audioReset:'音频服务已重置，请重试',
    resourceLimit:'资源不足，请稍后重试', seekFailed:'跳转失败，请重试', decode:'当前系统无法解码这部影片',
  }
  let episode = 0, active = false, paused = false, muted = true, auto = false, speed = 1, dragging = false, revision = 0
  let lastEnd
  const timer = sec => Math.floor(sec / 60) + ':' + ('0' + Math.floor(sec % 60)).slice(-2)
  function draw() {
    by('which').textContent = episode ? '02 · Gran Dillama' : '01 · Llama Drama'
    by('start').textContent = !active ? '播放' : paused ? '继续' : '暂停'
    by('full').disabled = by('end').disabled = !active
    by('mute').textContent = muted ? '开声音' : '静音'
    by('rate').textContent = speed + '×'
    by('auto').textContent = auto ? '连播开' : '连播关'
  }
  async function open(next) {
    const version = ++revision, old = active
    episode = next
    active = true
    paused = false
    by('bar').disabled = true
    by('bar').value = 0
    draw()
    note('正在打开第 ' + (episode + 1) + ' 集…')
    const accepted = await v[old ? 'switch' : 'open'](next ? 'second' : 'first',
      { muted, volume: +by('vol').value, rate: speed })
    if (version === revision && !accepted) {
      active = false
      draw()
      note('当前未能开始播放，请回到前台后重试')
    }
  }
  function changed(s) {
    active = !['stopped','error'].includes(s.state)
    paused = s.paused === true || s.state === 'ended'
    draw()
    if (!dragging) {
      by('bar').max = s.duration || 1
      by('bar').value = s.position || 0
    }
    by('bar').disabled = !active || !s.duration
    if (!active) {
      revision++
      return note(s.error ? problems[s.error] || '无法播放，请换一集或重试' : types.stopped)
    }
    note(types[s.state] + ' · ' + timer(s.position) + ' / ' + timer(s.duration) + ' · 已缓冲 ' + s.buffered.toFixed(1) + ' 秒')
    if (s.state === 'ended' && s.session !== lastEnd) {
      lastEnd = s.session
      if (auto && episode === 0) open(1)
    }
  }
  async function start() {
    if (!v || !(await v.capabilities()).available) return note('此客户端未提供内嵌原生视频，本示例需要支持该能力的 iOS 测试版。')
    by('controls').hidden = false
    draw()
    note('点播放开始，默认静音。示例仅播放公开的明文影片。')
    v.onState(changed)
    v.onFullscreen(on => by('full').textContent = on ? '退出' : '全屏')
    by('start').onclick = () => !active ? open(episode) : paused ? v.play() : v.pause()
    by('end').onclick = () => v.stop()
    by('change').onclick = () => open(1 - episode)
    by('full').onclick = () => v.fullscreen(!v.isFullscreen)
    by('rate').onclick = () => { speed = speed === 1 ? 1.5 : speed === 1.5 ? 2 : 1; draw(); if (active) v.rate(speed) }
    by('mute').onclick = () => { muted = !muted; draw(); if (active) v.muted(muted) }
    by('vol').oninput = e => { if (active) v.volume(+e.target.value) }
    by('auto').onclick = () => { auto = !auto; draw() }
    by('bar').oninput = () => { dragging = true }
    by('bar').onchange = e => { dragging = false; v.seek(+e.target.value) }
    by('bar').onpointercancel = () => { dragging = false }
  }
  start()
</script>`
}) })
