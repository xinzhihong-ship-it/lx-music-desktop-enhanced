/**
 * {{NAME}}
 *
 * 播放引擎插件：在「设置 › 播放 › 播放引擎」里选中它，歌曲就由它来放。这份例子用电脑上的 MPV 播放，
 * 换成别的程序时，改 lx.program 的名称和说话的方式，并把名称写进插件清单的 permissions：
 *   { "kind": "programs", "scope": ["mpv"] }
 * 名称可以是 mpv 这样的程序名、完整路径，或 plugins 文件夹里的相对路径（例如 programs/player.exe）。
 * 第一次使用要在插件中心点「允许」。脚本改过以后，需要重新允许。
 *
 * lx.engine({ … }) 播放器要引擎做的事：
 *   load({ path, position, volume, speed, device, song })   放一个文件，从 position 秒开始
 *   pause(是否暂停)  seek(秒)  volume(0 到 100)  speed(倍数)  device(输出设备)  stop()
 * lx.playing({ position, duration, paused, ended, error })   告诉播放器现在怎样，只写有变化的
 * lx.program(名称, 参数)   启动程序，参数里的 $pipe 换成一条管道的地址
 *   .send(内容)  .write(文字)  .stop()  .on('line' 管道 | 'output' | 'error' | 'exit', 函数)
 */
let mpv = null, at = 0, due = 0
const say = (...command) => mpv?.send({ command })

function open() {
  if (mpv) return
  mpv = lx.program('mpv', ['--idle=yes', '--no-video', '--no-config', '--no-terminal', '--force-window=no', '--input-ipc-server=$pipe'])
  mpv.on('line', text => {
    const e = JSON.parse(text)
    if (e.event === 'file-loaded') lx.playing({ position: 0 })
    else if (e.event === 'end-file' && e.reason === 'eof') lx.playing({ ended: true })
    else if (e.event === 'end-file' && e.reason === 'error') lx.playing({ error: 'MPV 打不开这首歌' })
    else if (e.event !== 'property-change' || e.data === undefined || e.data === null) return
    else if (e.name === 'duration') lx.playing({ duration: e.data })
    else if (e.name === 'pause') lx.playing({ paused: e.data })
    // 每秒说四次就够了。最后一次不能漏，不然拖动后马上暂停，显示的还是原来的位置
    else if (e.name === 'time-pos') { at = e.data; due ||= setTimeout(() => { due = 0; if (mpv) lx.playing({ position: at }) }, 250) }
  })
  const mine = mpv
  mpv.on('exit', (code, why) => { if (mpv !== mine) return; mpv = null; lx.playing({ error: why || 'MPV 已退出' }) })
  for (const name of ['time-pos', 'duration', 'pause']) say('observe_property', 1, name)
}

// MPV takes the third power of its volume. This makes it as loud as the other engines.
const loud = percent => 100 * Math.cbrt(percent / 100)
lx.engine({
  load({ path, position, volume, speed }) {
    open()
    clearTimeout(due); due = 0
    say('set_property', 'start', String(position))
    say('set_property', 'volume', loud(volume))
    say('set_property', 'speed', speed)
    say('set_property', 'pause', false)
    say('loadfile', path, 'replace')
  },
  pause: on => say('set_property', 'pause', on),
  seek: to => say('seek', to, 'absolute+exact'),
  volume: to => say('set_property', 'volume', loud(to)),
  speed: to => say('set_property', 'speed', to),
  stop: () => say('stop'),
})
