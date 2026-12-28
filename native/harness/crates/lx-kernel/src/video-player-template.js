/**
 * {{NAME}}
 *
 * 视频播放器插件：在插件中心的「视频播放器」里使用它，视频下方的控制条就由这里的网页来画，所有平台都一样。
 * 画面、解码、连播和播不了时的提示仍由播放器负责，所以这里只有界面。
 *
 * lx.videoPlayer({ html, height })   height 是控制条的高度，32 到 240 像素。全屏时它盖在画面下方，几秒不动会收起
 * 网页放在隔离的框里，不能上网，图片和字体用 data:。网页里可以用：
 *   lx.on(state => { … })   状态变化时运行，一秒几次。state 有：
 *     title 标题   index 第几集，从 0 开始   items 每一集的标题   position、duration 秒   paused   waiting 正在缓冲
 *     ended   error 出错的原因   volume 0 到 100   muted   rate 倍速   auto 自动连播   source、sources 画质   full 全屏
 *   lx.send(做什么, 值)   做什么：
 *     play  pause  toggle  retry  prev  next  episode(第几集)  seek(秒)  volume(0 到 100)  mute(是否静音)
 *     rate(倍数)  auto(是否连播)  source(画质的名称)  full(是否全屏)
 * 颜色可以用 var(--accent)。空格、方向键、F、M 这些快捷键由播放器处理。
 */
lx.videoPlayer({
  height: 76,
  html: `
<style>
  body { display: flex; flex-direction: column; justify-content: center; padding: 0 14px; box-sizing: border-box; font-size: 13px }
  input { width: 100%; accent-color: var(--accent) }
  div { display: flex; align-items: center }
  button, select { background: none; border: 0; color: inherit; font: inherit; height: 32px; padding: 0 10px; cursor: pointer; border-radius: 8px }
  button:hover { background: rgba(255, 255, 255, .14) }
  option { color: #000 }
  #title { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding: 0 8px }
  #time { margin-right: 8px }
</style>
<input id="seek" type="range" min="0" max="1000" value="0">
<div>
  <button id="play">播放</button><button id="next">下一集</button>
  <span id="title"></span><span id="time"></span>
  <select id="rate"><option>0.5</option><option selected>1</option><option>1.5</option><option>2</option></select>
  <button id="full">全屏</button>
</div>
<script>
  const $ = id => document.getElementById(id)
  const clock = s => Math.floor(s / 60) + ':' + String(Math.floor(s % 60)).padStart(2, '0')
  let now = {}, dragging = false
  $('play').onclick = () => lx.send('toggle')
  $('next').onclick = () => lx.send('next')
  $('full').onclick = () => lx.send('full', !now.full)
  $('rate').onchange = e => lx.send('rate', +e.target.value)
  $('seek').oninput = () => { dragging = true }
  $('seek').onchange = e => { dragging = false; lx.send('seek', e.target.value / 1000 * now.duration) }
  lx.on(state => {
    now = state
    $('play').textContent = state.paused || state.ended ? '播放' : '暂停'
    $('title').textContent = state.title
    $('time').textContent = clock(state.position) + ' / ' + clock(state.duration)
    $('next').disabled = state.index + 1 >= state.items.length
    if (!dragging) $('seek').value = state.duration ? state.position / state.duration * 1000 : 0
  })
</script>`,
})
