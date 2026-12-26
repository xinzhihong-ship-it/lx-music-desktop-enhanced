// The app on Android, in an emulator or on a phone where nothing of it matters: its data is deleted first.
//   ADB=/path/to/adb LX_APK=app.apk [ADB_SERIAL=emulator-5554] [LX_SHOTS=folder] node verify_android.mjs
// The package has to be made with --debug, or its page cannot be reached. Without LX_APK nothing is done.
import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

const APP = 'lx.music.mobile', apk = process.env.LX_APK
if (!apk) { console.log('no LX_APK, skipped'); process.exit(0) }
const root = await mkdtemp(join(tmpdir(), 'lx-android-')), serial = process.env.ADB_SERIAL ? ['-s', process.env.ADB_SERIAL] : []
const adb = (...args) => new Promise((done, no) => execFile(process.env.ADB || 'adb', [...serial, ...args], { encoding: 'buffer', maxBuffer: 1 << 28 }, (e, out, err) => e ? no(new Error(`adb ${args.join(' ')}: ${err}${out.toString('latin1', 0, 400)}`)) : done(out)))
const sh = async command => (await adb('shell', command)).toString().replaceAll('\r', '')
const until = async (what, test, seconds = 12) => {
  let last
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(150)) if (last = await test()) return last
  assert.fail(`${what}: ${JSON.stringify(last)}`)
}
const shot = async name => { if (process.env.LX_SHOTS) await writeFile(join(process.env.LX_SHOTS, name + '.png'), await adb('exec-out', 'screencap', '-p')) }

const tone = (hz, seconds) => {
  const rate = 48000, wav = Buffer.alloc(44 + rate * 4 * seconds)
  wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(2, 22)
  wav.writeUInt32LE(rate, 24); wav.writeUInt32LE(rate * 4, 28); wav.writeUInt16LE(4, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40)
  for (let i = 0; i < rate * seconds; i++) { const v = Math.round(6000 * Math.sin(i / rate * hz * 2 * Math.PI)); wav.writeInt16LE(v, 44 + i * 4); wav.writeInt16LE(v, 46 + i * 4) }
  return wav
}
/** How much of a tone is in a WAV file, in the middle one of its tenths of a second and in the weakest but one. */
const strength = (wav, hz) => {
  let at = 12; while (wav.toString('latin1', at, at + 4) !== 'data') { assert.ok(at < 4000); at += 8 + wav.readUInt32LE(at + 4) }
  const rate = wav.readUInt32LE(24), channels = wav.readUInt16LE(22), bytes = wav.readUInt16LE(34) / 8, all = Math.floor((wav.length - at - 8) / channels / bytes)
  const part = Math.floor(rate / 10), levels = []
  for (let from = 0; from + part <= all; from += part) {
    let re = 0, im = 0
    for (let i = from; i < from + part; i++) { const v = wav.readIntLE(at + 8 + i * channels * bytes, bytes) / 2 ** (bytes * 8 - 1), a = i / rate * hz * 2 * Math.PI; re += v * Math.cos(a); im += v * Math.sin(a) }
    levels.push(2 * Math.hypot(re, im) / part)
  }
  levels.sort((a, b) => a - b)
  return { level: levels[levels.length >> 1], least: levels[1], seconds: all / rate }
}

let wire, port, resized = false
try {
  const api = +(await sh('getprop ro.build.version.sdk')).trim()
  await sh(`am force-stop ${APP}`)
  await adb('install', '-r', '-d', apk)
  await sh(`pm clear ${APP}`)
  for (const [i, hz] of [440, 660].entries()) {
    const file = join(root, `${i}.wav`)
    await writeFile(file, tone(hz, 40))
    await sh('mkdir -p /sdcard/Music/lxtest'); await adb('push', file, `/sdcard/Music/lxtest/${['第一首', '第二首'][i]}.wav`)
  }
  // What follows is for the page of a phone, so a tablet or the screen of a car becomes one. verify_taps.mjs looks at those.
  const last = text => text.trim().split('\n').pop().match(/\d+/g).map(Number), short = Math.min(...last(await sh('wm size'))) * 160 / last(await sh('wm density'))[0]
  if (short >= 600) { resized = true; await sh('wm size 720x1280; wm density 320; settings put system accelerometer_rotation 0; settings put system user_rotation 0'); await sleep(2000) }
  await sh(`logcat -c; input keyevent 224; wm dismiss-keyguard`)

  // The page, over the wire of the developer tools.
  let id = 0
  const waits = new Map(), broken = []
  const connect = async () => {
    wire?.close()
    const pid = await until('the app runs', async () => (await sh(`pidof ${APP} || true`)).trim())
    await until('the page can be reached', async () => (await sh('cat /proc/net/unix')).includes(`webview_devtools_remote_${pid}`), 20)
    port = (await adb('forward', 'tcp:0', `localabstract:webview_devtools_remote_${pid}`)).toString().trim()
    const tab = await until('a page', async () => (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json().catch(() => [])).find(t => t.type === 'page' && t.url.startsWith('http://127.0.0.1')))
    wire = new WebSocket(tab.webSocketDebuggerUrl)
    await new Promise((r, no) => { wire.onopen = r; wire.onerror = no })
    wire.onmessage = e => { const m = JSON.parse(e.data); waits.get(m.id)?.(m.result || m.error); if (m.method === 'Runtime.exceptionThrown') broken.push(m.params.exceptionDetails.exception?.description) }
    await call('Runtime.enable')
    await until('the page has the state', () => run('return typeof snap!=="undefined"&&!!snap'))
  }
  const call = (method, params = {}) => new Promise(r => { waits.set(++id, r); wire.send(JSON.stringify({ id, method, params })) })
  const run = async code => { const r = await call('Runtime.evaluate', { expression: `(async()=>{${code}})()`, awaitPromise: true, returnByValue: true }); assert.ok(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result?.value }
  const state = () => run('return (await (await fetch("/api/snapshot")).json())')
  const cmd = async (cmd, args = {}) => { const r = await run(`const r=await (await fetch('/api/command',{method:'POST',headers:{'Content-Type':'application/json'},body:${JSON.stringify(JSON.stringify({ cmd, ...args }))}})).json();return {ok:r.ok,error:r.error}`); assert.equal(r.ok, true, `${cmd} ${r.error}`) }
  const when = (what, test, seconds) => until(what, async () => { const s = await state(); return test(s) && s }, seconds)
  const service = () => sh(`dumpsys activity services ${APP}`)
  /** What the system knows of the player. */
  const session = async () => {
    const all = await sh('dumpsys media_session'), at = all.indexOf(`package=${APP}`), own = all.slice(at, at + 2500)
    assert.ok(at > 0, 'the system knows the player')
    return { playing: /state=(PLAYING|3)\b|state=PLAYING\(3\)/.test(own), position: +own.match(/position=(\d+)/)?.[1], title: own.match(/description=([^,\n]*)/)?.[1], own }
  }

  await sh(`am start -W -n ${APP}/.MainActivity`)
  await connect()
  let s = await state()
  assert.equal(s.system, 'android'); assert.match(s.platform, /^Android App/)
  assert.equal(await run('return html0.classList.contains("on-phone")&&!carView()'), true)
  console.log('android', api, await run('return navigator.userAgent.match(/Chrome\\/[\\d.]+/)[0]'))

  // Music on the phone: first a no from the system, then a yes.
  await run(`window.may=null; phoneMay('files').then(v=>{may=v})`)
  await until('the system asks', async () => /permissioncontroller|packageinstaller/.test(await sh('dumpsys window | grep mCurrentFocus || true')))
  await shot('asks')
  if (api < 29) { // Back does not close it there.
    await sh('uiautomator dump /data/local/tmp/ask.xml')
    const [l, t, r, b] = (await sh('cat /data/local/tmp/ask.xml')).match(/permission_deny_button"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/).slice(1).map(Number)
    await sh(`input tap ${(l + r) >> 1} ${(t + b) >> 1}`)
  } else await sh('input keyevent BACK')
  await until('no', () => run('return may===false'))
  // Until Android 10 the folder for recordings and downloads is asked for before it is used.
  for (const p of ["{cmd:'record',action:{op:'toggle'}}", "{cmd:'download',action:{op:'add'}}"]) assert.equal(await run(`return needsOf(${p}).includes('save')`), api <= 29)
  for (const p of api >= 33 ? ['READ_MEDIA_AUDIO', 'READ_MEDIA_VIDEO', 'POST_NOTIFICATIONS'] : api > 29 ? ['READ_EXTERNAL_STORAGE'] : ['READ_EXTERNAL_STORAGE', 'WRITE_EXTERNAL_STORAGE']) await sh(`pm grant ${APP} android.permission.${p}`)
  assert.equal(await run(`return await phoneMay('files')`), true)
  const places = await run(`return (await (await fetch('/api/folders')).json())`)
  assert.ok(JSON.stringify(places).includes('/storage/emulated/0'), JSON.stringify(places).slice(0, 400))
  await cmd('import-local-paths', { paths: ['/storage/emulated/0/Music/lxtest'] })
  s = await when('both songs are there', s => s.tracks.filter(t => /第.首/.test(t.title)).length === 2)
  const [one, two] = ['第一首', '第二首'].map(n => s.tracks.find(t => t.title === n))
  await cmd('play-track', { track_id: one.id })
  s = await when('it plays', s => s.playback.playing && s.playback.position_ms > 1200)
  assert.equal(s.playback.current_track.title, '第一首')
  // One output for all of it, also when somebody cannot decide.
  const outputs = async () => (await sh('logcat -d -s AAudio')).split('\n').filter(l => l.includes('openStream() called')).length
  const opened = await outputs()
  for (let i = 0; i < 6; i++) { await cmd('toggle-play'); await sleep(i * 60) }
  await sleep(1500)
  assert.equal((await state()).playback.playing, true); assert.equal(await outputs(), opened, 'the output stays open')
  console.log('permission, folders and playing ok')

  // Fingers: every touch of the progress bar counts, and the quality is chosen in the player's own list.
  await run(`page!=='lyrics'&&toggleLyricsStage()`); await sleep(700)
  const finger = async place => { const [x, y, dpr] = await run(`const r=${place}.getBoundingClientRect();return [r.x,r.y,devicePixelRatio,r.width,r.height]`).then(([x, y, d, w, h]) => [x + w / 2, y + h / 2, d]); await sh(`input tap ${Math.round(x * dpr)} ${Math.round(y * dpr)}`) }
  const [bx, by, bw, dpr] = await run(`const r=document.querySelector('.now input').getBoundingClientRect();return [r.x,r.y+r.height/2,r.width,devicePixelRatio]`)
  for (const part of [.5, .2, .6, .3, .7, .1]) {
    const x = Math.round((bx + bw * part) * dpr), y = Math.round(by * dpr)
    // Now a short touch, now one that lasts and slips a little.
    await sh(part > .4 ? `input tap ${x} ${y}` : `input swipe ${x} ${y} ${x + 3} ${y + 8} 400`); await sleep(700)
    const now = (await state()).playback.position_ms / 1000
    assert.ok(Math.abs(now - part * 40) < 3.5, `touched at ${part * 40} s, plays at ${now}`)
  }
  await shot('playing')
  await finger(`document.querySelector('.now [data-path=quality]')`)
  await until('the list of the player', () => run(`return document.querySelectorAll('.menu button').length>5`)); await sleep(400); await shot('quality')
  await finger(`[...document.querySelectorAll('.menu button')].find(b=>b.innerText.includes('FLAC'))`)
  await when('the quality', s => s.playback.preferred_quality === 'flac'); await until('the list is gone', () => run(`return !document.querySelector('.menu')`))
  await finger(`document.querySelector('.lyr-icon:last-of-type')`); await until('the other entries', () => run(`return !!document.querySelector('.menu')`)); await sleep(400); await shot('more')
  await sh('input keyevent BACK'); await until('closed', () => run(`return !document.querySelector('.menu')&&page==='lyrics'`))
  await finger(`document.querySelector('.lyr-icon')`); await until('the page before', () => run(`return page!=='lyrics'`))
  await cmd('set-preferred-quality', { quality: '320k' }); await cmd('play-track', { track_id: one.id }); await when('plays on', s => s.playback.playing && s.playback.position_ms > 500)
  console.log('fingers ok')

  // A menu lies over the lyrics, and they go on behind it.
  await cmd('seek-ms', { position_ms: 1000 }); await run(`page!=='lyrics'&&toggleLyricsStage()`); await sleep(700)
  await finger(`document.querySelector('.lyr-icon:last-of-type')`); await until('a menu', () => run(`return !!document.querySelector('.menu')`))
  const began = await run('return songTime()'); await sleep(5000)
  assert.ok(await run('return songTime()') - began > 4000, 'the song goes on behind a menu'); assert.equal(await run(`return !!document.querySelector('.menu')`), true)
  await sh('input keyevent BACK'); await until('closed', () => run(`return !document.querySelector('.menu')`))
  // The output rests after a while. Whatever comes then finds it awake.
  for (const [what, act] of [['another place', () => cmd('seek-ms', { position_ms: 20000 })], ['another song', () => cmd('play-track', { track_id: two.id })]]) {
    await cmd('toggle-play'); await when('paused', s => !s.playback.playing); await sleep(12000)
    await act(); if (what === 'another place') await cmd('toggle-play')
    const from = (await when(what, s => s.playback.playing && !s.playback.loading, 8)).playback.position_ms
    await when(what + ' is heard', s => s.playback.position_ms > from + 500, 5)
  }
  await cmd('play-track', { track_id: one.id }); await when('plays on', s => s.playback.playing && s.playback.position_ms > 500)
  console.log('menus and long pauses ok')

  // The system shows it, and keeps it alive.
  let m = await until('the system says it plays', async () => { const m = await session(); return m.playing && m })
  assert.equal(m.title, '第一首')
  assert.match(await service(), /isForeground=true/)
  assert.match(await sh('dumpsys notification --noredact'), new RegExp(`pkg=${APP}[\\s\\S]*第一首`))
  await sh('cmd statusbar expand-notifications'); await sleep(1200); await shot('card'); await sh('cmd statusbar collapse')
  const key = code => sh(`input keyevent ${code}`)
  await key(127); await when('pause', s => !s.playback.playing); await until('the system knows', async () => !(await session()).playing)
  await key(126); await when('play', s => s.playback.playing)
  await key(87); await when('next', s => s.playback.current_track.title === '第二首'); await until('the new name', async () => (await session()).title === '第二首')
  await key(88); await when('previous', s => s.playback.current_track.title === '第一首' && s.playback.playing)
  await sh('input keyevent HOME'); await sleep(500)
  const before = (await session()).position; await cmd('seek-ms', { position_ms: 15000 })
  await until('a new place', async () => { const p = (await session()).position; return p >= 14000 && p > before })
  await sh('input keyevent 223'); await sleep(4000)
  s = await state(); assert.ok(s.playback.playing && s.playback.position_ms > 17000, `asleep at ${s.playback.position_ms}`)
  await sh('input keyevent 224; wm dismiss-keyguard')
  console.log('card, keys, home and a dark screen ok')

  // A call: it stops and goes on by itself. Only emulators can be called.
  if ((await sh('getprop ro.kernel.qemu; getprop ro.boot.qemu')).includes('1')) {
    await cmd('seek-ms', { position_ms: 2000 })
    await adb('emu', 'gsm', 'call', '123456'); await when('silent for a call', s => !s.playback.playing)
    await adb('emu', 'gsm', 'cancel', '123456'); await when('goes on after it', s => s.playback.playing)
    console.log('calls ok')
  }

  // Recordings have the sound of the player itself, without a microphone.
  await sh(`am start -n ${APP}/.MainActivity`); await sleep(500)
  await cmd('record', { action: { op: 'set', settings: { what: 'music', format: 'wav' } } })
  const record = async seconds => {
    await cmd('record', { action: { op: 'toggle' } }); await when('records', s => s.record.on && s.record.started)
    await sleep(seconds * 1000)
    await cmd('record', { action: { op: 'toggle' } })
    s = await when('the file is there', s => !s.record.on)
    assert.equal(s.record.error || '', '')
    const [name] = (await sh(`run-as ${APP} ls -t '${s.record.folder}' 2>/dev/null || ls -t '${s.record.folder}'`)).split('\n').filter(n => n.endsWith('.wav')), path = `${s.record.folder}/${name}`
    return await adb('exec-out', `run-as ${APP} cat '${path}' 2>/dev/null || cat '${path}'`)
  }
  await cmd('play-track', { track_id: two.id }); await when('plays', s => s.playback.playing && s.playback.position_ms > 800)
  const wav = await record(3)
  if (process.env.LX_SHOTS) await writeFile(join(process.env.LX_SHOTS, 'recording.wav'), wav)
  const own = strength(wav, 660), other = strength(wav, 440)
  assert.ok(own.seconds > 2.4 && own.seconds < 5, `${own.seconds} s`)
  assert.ok(own.level > 0.02 && own.level > 20 * other.level, `660 Hz ${own.level}, 440 Hz ${other.level}`)
  assert.ok(own.least > 0.7 * own.level, `without holes: ${own.least} of ${own.level}`)
  await sh(`pm grant ${APP} android.permission.RECORD_AUDIO`)
  // Only microphones, under names that say what they are.
  await cmd('record', { action: { op: 'devices' } })
  s = await when('microphones', s => s.record.mics.length)
  assert.ok(s.record.mics.every(n => !/:|Speaker|Telephony|^default$/.test(n)) && s.record.mics.includes('内置麦克风'), s.record.mics.join())
  assert.ok(s.audio_devices.every(n => !/:Builtin|Telephony|^default$/.test(n)), s.audio_devices.join())
  await cmd('record', { action: { op: 'set', settings: { what: 'both' } } })
  await cmd('record', { action: { op: 'toggle' } }); await when('records the voice', s => s.record.on && s.record.started)
  // Playing is 2, the microphone 80.
  let kinds = ''
  if (api >= 30) for (let i = 0; i < 20 && !/^(0x)?0*82$/.test(kinds); i++) { await sleep(150); kinds = (await service()).match(/isForeground=true.*?types=(\w+)/)?.[1] || '' }
  if (api >= 30) assert.match(kinds, /^(0x)?0*82$/, 'the system knows that it listens')
  await sleep(1500); await cmd('record', { action: { op: 'toggle' } }); s = await when('ended', s => !s.record.on); assert.equal(s.record.error || '', '')
  assert.ok((await state()).playback.playing, 'the song goes on')
  console.log(`recordings ok, ${own.seconds.toFixed(1)} s, level ${own.level.toFixed(3)}`)

  // Lyrics above other apps.
  await sh(`appops set ${APP} SYSTEM_ALERT_WINDOW allow`)
  await cmd('desktop-lyric', { action: { op: 'show', on: true } })
  await sh('input keyevent HOME')
  await until('a window above the others', async () => /Window\{[^}]* (lx\.music\.mobile|LX[^}]*)\}/.test((await sh('dumpsys window windows')).split('\n').filter(l => /Window #\d+/.test(l) && !l.includes('MainActivity')).join('\n')))
  await sleep(800); await shot('float')
  await cmd('desktop-lyric', { action: { op: 'show', on: false } })
  // Nothing plays: the phone may sleep.
  await cmd('toggle-play'); await when('quiet', s => !s.playback.playing)
  await until('not in front any more', async () => !/isForeground=true/.test(await service()))
  assert.ok(!/LXMusic:playing/.test((await sh('dumpsys power')).split('Wake Locks')[1]?.split('Suspend Blockers')[0] || ''), 'nothing keeps it awake')

  // The page comes back with everything after the system has thrown the app away.
  await sh(`am force-stop ${APP}; am start -W -n ${APP}/.MainActivity`); await connect()
  s = await state(); assert.equal(s.tracks.filter(t => /第.首/.test(t.title)).length, 2)
  assert.equal(s.playback.playing, false)
  await shot('again')
  await sh(`settings put system accelerometer_rotation 0; settings put system user_rotation 1`); await until('held sideways', () => run('return carView()'))
  await run(`setPage('lyrics')`); await sleep(600); await shot('sideways')
  await sh('settings put system user_rotation 0'); await until('upright', () => run('return !carView()'))
  await sh('input keyevent BACK'); await until('back from the lyrics', () => run(`return page!=='lyrics'`))
  assert.deepEqual(broken, [])
  const crash = (await sh('logcat -d -s AndroidRuntime:E DEBUG:F')).split('\n').filter(l => l.includes(APP))
  assert.deepEqual(crash, [])
  console.log('android verified')
} catch (e) {
  console.error((await sh('logcat -d -t 80 -s LXMusic:V AndroidRuntime:E DEBUG:F chromium:E').catch(() => '')).slice(-6000))
  await shot('failed').catch(() => {})
  throw e
} finally {
  wire?.close()
  if (port) await adb('forward', '--remove', 'tcp:' + port).catch(() => {})
  if (resized) await sh('wm size reset; wm density reset').catch(() => {})
  await sh('rm -rf /sdcard/Music/lxtest').catch(() => {})
  await rm(root, { recursive: true, force: true })
}
