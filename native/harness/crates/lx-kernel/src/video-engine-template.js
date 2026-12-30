/**
 * {{NAME}}
 *
 * 视频引擎插件：在「设置 › 播放 › 视频引擎」里选中它，插件里的视频就由它来放。它启动一个程序，让程序把画面画进
 * 播放器的窗口里，所以只能用在 Windows 和 Linux 的桌面版上，其他平台仍用系统解码。
 * 这份例子用电脑上的 MPV，换成别的程序时，改 lx.program 的名称和说话的方式，并把名称写进插件清单的 permissions：
 *   { "kind": "programs", "scope": ["mpv"] }
 * 第一次使用要在插件中心点「允许」。脚本改过以后，需要重新允许。
 *
 * lx.engine({ … }) 播放器要引擎做的事：
 *   load({ url, position, paused, volume, speed, device, window, system })   放一个视频，从 position 秒开始。
 *       window 是窗口的编号，程序必须画在这个窗口里，不能自己开窗口。system 是 windows 或 linux
 *       device 是用户在播放器里选的输出设备的名称，空的是系统默认
 *   pause(是否暂停)  seek(秒)  volume(0 到 100)  speed(倍数)  stop()
 *   device(名称)   用户换了输出设备，正在放的也要跟着换。不写的话，播放器会告诉用户声音不在所选的设备上
 * lx.playing({ position, duration, paused, waiting, ended, width, height, error })   告诉播放器现在怎样，只写有变化的
 *   waiting 是正在缓冲。找不到所选的输出设备时说 deaf: true，播放器会告诉用户。选集、连播、进度条和全屏由播放器负责，放完时说 ended，它会接着 load 下一集
 */
let mpv = null, device = '', at = 0, due = 0, fresh = false, shown = false
const say = (...command) => mpv?.send({ command })
// 每秒说四次就够了。最后一次不能漏，不然拖动后马上暂停，显示的还是原来的位置
const where = () => { if (shown) due ||= setTimeout(() => { due = 0; if (mpv) lx.playing({ position: at }) }, 250) }

// MPV 用编号认设备，先问它有哪些，再按名称找
const speaker = name => { device = name; say_id(8, 'get_property', 'audio-device-list') }
const say_id = (request_id, ...command) => mpv?.send({ command, request_id })

function open(window, system) {
  if (mpv) return
  // 新启动的程序还不知道用哪个设备
  device = ''
  // 没有显卡时，MPV 在 Linux 上会改用自己开窗口的输出方式，所以只留下能画进这个窗口的
  const output = system === 'linux' ? ['--vo=gpu,xv,x11'] : []
  mpv = lx.program('mpv', [...output, '--wid=' + window, '--idle=yes', '--force-window=yes', '--keep-open=yes', '--hwdec=auto-safe', '--no-config', '--no-terminal', '--osc=no', '--osd-level=0', '--input-default-bindings=no', '--input-vo-keyboard=no', '--input-cursor=no', '--input-ipc-server=$pipe'])
  mpv.on('line', text => {
    const e = JSON.parse(text)
    if (e.request_id === 8) {
      const one = (e.data || []).find(d => d.description === device)
      if (device && !one) lx.playing({ deaf: true })
      return say('set_property', 'audio-device', one ? one.name : 'auto')
    }
    // 换集时，前一集的消息可能还在路上
    if (e.event === 'start-file') fresh = true
    else if (!fresh) return
    else if (e.event === 'file-loaded') mpv.send({ command: ['get_property', 'duration'], request_id: 9 })
    // 载入后先报位置，画面可能还要等一会儿。这时才算真的开始放
    else if (e.event === 'playback-restart') { shown = true; where() }
    else if (e.request_id === 9 && e.data) lx.playing({ duration: e.data })
    else if (e.event === 'end-file' && e.reason === 'error') lx.playing({ error: 'MPV 打不开这个视频' })
    else if (e.event !== 'property-change' || e.data === undefined || e.data === null) return
    else if (e.name === 'eof-reached') lx.playing({ ended: e.data })
    else if (e.name === 'duration') lx.playing({ duration: e.data })
    else if (e.name === 'pause') lx.playing({ paused: e.data })
    else if (e.name === 'paused-for-cache') lx.playing({ waiting: e.data })
    else if (e.name === 'video-params' && e.data.w) lx.playing({ width: e.data.w, height: e.data.h })
    else if (e.name === 'time-pos') { at = e.data; where() }
  })
  const mine = mpv
  mpv.on('exit', (code, why) => { if (mpv !== mine) return; mpv = null; lx.playing({ error: why || 'MPV 已退出' }) })
  for (const name of ['time-pos', 'duration', 'pause', 'paused-for-cache', 'eof-reached', 'video-params']) say('observe_property', 1, name)
}

// MPV takes the third power of its volume. This makes it as loud as the other engines.
const loud = percent => 100 * Math.cbrt(percent / 100)
lx.engine({
  load({ url, position, paused, volume, speed, device: name, window, system }) {
    open(window, system)
    if (name !== device) speaker(name)
    fresh = shown = false
    clearTimeout(due); due = 0
    say('set_property', 'start', String(position))
    say('set_property', 'volume', loud(volume))
    say('set_property', 'speed', speed)
    say('set_property', 'pause', paused)
    say('loadfile', url, 'replace')
  },
  pause: on => say('set_property', 'pause', on),
  seek: to => say('seek', to, 'absolute+exact'),
  volume: to => say('set_property', 'volume', loud(to)),
  speed: to => say('set_property', 'speed', to),
  device: speaker,
  stop() { const old = mpv; mpv = null; old?.stop() },
})
