// Every way to every page of the app on Android by real taps, as a tablet and as a box in a car, on a screen of
// normal and of big letters. Meant for an emulator with the web view of a car: Android 8.1 has Chrome 61.
//   ADB=/path/to/adb LX_APK=app.apk [ADB_SERIAL=emulator-5554] [LX_SHOTS=folder] node verify_taps.mjs
// Its data is deleted first. The package has to be made with --debug. Without LX_APK nothing is done.
import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { songs } from './tools/test-song.mjs'

const APP = 'lx.music.mobile', apk = process.env.LX_APK
if (!apk) { console.log('no LX_APK, skipped'); process.exit(0) }
const serial = process.env.ADB_SERIAL ? ['-s', process.env.ADB_SERIAL] : []
const adb = (...args) => new Promise((done, no) => execFile(process.env.ADB || 'adb', [...serial, ...args], { encoding: 'buffer', maxBuffer: 1 << 28 }, (e, out, err) => e ? no(new Error(`adb ${args.join(' ')}: ${err}${out.toString('latin1', 0, 400)}`)) : done(out)))
const sh = async command => (await adb('shell', command)).toString().replaceAll('\r', '')
const until = async (what, test, seconds = 12) => {
  let last
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(150)) if (last = await test()) return last
  await shot('fail'); assert.fail(`${what}: ${JSON.stringify(last)}`)
}
const shot = async name => { if (process.env.LX_SHOTS) await writeFile(join(process.env.LX_SHOTS, `taps-${name}.png`), await adb('exec-out', 'screencap', '-p')) }

let wire, id = 0
const waits = new Map(), broken = []
const call = (method, params = {}) => new Promise(r => { waits.set(++id, r); wire.send(JSON.stringify({ id, method, params })) })
// Nothing newer than Chrome 58 in here: the page may be that old.
const run = async code => { const r = await call('Runtime.evaluate', { expression: `(async()=>{${code}})()`, awaitPromise: true, returnByValue: true }); assert.ok(!r.exceptionDetails, JSON.stringify(r.exceptionDetails)); return r.result && r.result.value }
async function start() {
  if (wire) wire.close()
  await sh(`am force-stop ${APP}; sleep 1; am start -W -n ${APP}/.MainActivity`)
  const pid = await until('the app runs', async () => (await sh(`pidof ${APP} || true`)).trim())
  await until('the page can be reached', async () => (await sh('cat /proc/net/unix')).includes(`webview_devtools_remote_${pid}`), 30)
  const port = (await adb('forward', 'tcp:0', `localabstract:webview_devtools_remote_${pid}`)).toString().trim()
  const tab = await until('a page', async () => (await fetch(`http://127.0.0.1:${port}/json/list`).then(r => r.json()).catch(() => [])).find(t => t.type === 'page' && t.url.startsWith('http://127.0.0.1')), 30)
  wire = new WebSocket(tab.webSocketDebuggerUrl)
  await new Promise((r, no) => { wire.onopen = r; wire.onerror = no })
  wire.onmessage = e => { const m = JSON.parse(e.data), w = waits.get(m.id); if (w) w(m.result || m.error); if (m.method === 'Runtime.exceptionThrown') { const d = m.params.exceptionDetails; broken.push(d.exception && d.exception.description || d.text) } }
  await call('Runtime.enable')
  await until('the page has the state', () => run('return typeof snap!=="undefined"&&!!snap'), 20)
  // A phone is held sideways, which takes another turn where the start screen is always upright.
  if (await run('return innerWidth<innerHeight')) { await sh('settings put system accelerometer_rotation 0; settings put system user_rotation 0; settings put system user_rotation 1'); await until('held sideways', () => run('return innerWidth>innerHeight')) }
  await sleep(800)
}
/** A finger on the middle of what `find` gives, which has to be what lies there. */
async function tap(what, find) {
  const at = await until(`${what} is there`, () => run(`const e=${find};if(!e||!e.getClientRects().length)return null;const spot=()=>{const r=e.getBoundingClientRect(),x=r.left+r.width/2,y=r.top+r.height/2,on=document.elementFromPoint(x,y);return on&&e.contains(on)?[x*devicePixelRatio,y*devicePixelRatio]:null}
    if(!spot())e.scrollIntoView({block:'center'});return spot()`))
  await sh(`input tap ${Math.round(at[0])} ${Math.round(at[1])}`)
}
const item = name => `[...document.querySelectorAll('.sidebar .nav-item')].find(e=>e.querySelector('.nav-left')&&e.querySelector('.nav-left').textContent.trim()===${JSON.stringify(name)})`
const button = (name, within = '#stage') => `[...document.querySelectorAll(${JSON.stringify(within + ' button')})].find(e=>e.textContent.trim()===${JSON.stringify(name)})`
const PAGES = [['主页', 'home'], ['发现', 'charts'], ['歌单广场', 'songlist'], ['排行榜', 'charts'], ['我的曲库', 'shelf'], ['平台音乐', 'accounts'], ['下载管理', 'downloads'], ['音效', 'effects'], ['听歌识曲', 'recognize'], ['设备同步', 'sync'], ['我喜欢', 'library'], ['插件中心', 'plugins'], ['设置', 'settings']]
const more = () => run(`const t=document.querySelector('.tabs');return !!t.getClientRects().length`)

const density = (await sh('wm density')).match(/(\d+)\s*$/)[1]
const own = await mkdtemp(join(tmpdir(), 'lx-taps-'))
const turned = async key => (await sh(`settings get system ${key}`)).trim(), before = [await turned('accelerometer_rotation'), await turned('user_rotation')]
try {
  await sh(`am force-stop ${APP}`); await adb('install', '-r', '-d', apk); await sh(`pm clear ${APP}; logcat -c; input keyevent 224; wm dismiss-keyguard`)
  // Something to play.
  await songs(own, ['第一首 - 甲', '第二首 - 乙'], 90)
  await sh('mkdir -p /sdcard/Music/lxtaps'); for (const [i, name] of ['第一首 - 甲', '第二首 - 乙'].entries()) await adb('push', join(own, name + '.wav'), `/sdcard/Music/lxtaps/${i + 1}.wav`)
  const api = +(await sh('getprop ro.build.version.sdk')).trim()
  for (const p of api >= 33 ? ['READ_MEDIA_AUDIO', 'POST_NOTIFICATIONS'] : ['READ_EXTERNAL_STORAGE']) await sh(`pm grant ${APP} android.permission.${p}`)
  await start()
  await run(`await sendCmd({cmd:'import-local-paths',paths:['/storage/emulated/0/Music/lxtaps']})`); await until('the songs are there', () => run('return snap.tracks.length===2'))
  await run(`await sendCmd({cmd:'set-volume',volume:0})`)
  // Imports stay out of the audition list. Start a local song by touch so the
  // transport and queue below exercise a real selection, even after visiting an empty list.
  await run("await goTo('local')")
  await until('local rows', () => run("return page==='library' && snap.active_playlist_id==='local:all' && document.querySelectorAll('#stage .track-row').length===2"))
  await tap('本地音乐第一首', "document.querySelector('#stage .track-row .t-name')")
  await until('first play', () => run('return snap.playback.playing'))
  await run("await sendCmd({cmd:'toggle-play'});if(page==='lyrics')toggleLyricsStage()")
  await until('paused', () => run("return !snap.playback.playing && page!=='lyrics'"))
  console.log('android', (await sh('getprop ro.build.version.release')).trim(), await run('return navigator.userAgent.match(/Chrome.[0-9.]+/)[0]'))
  for (const [look, car, dpi] of [['tablet', 'off', density], ['car', 'on', density], ['car-big', 'on', String(Math.round(density * 1.5))]]) {
    if (dpi !== density) { await sh(`wm density ${dpi}`); await sleep(1500); await start() }
    await run(`await sendCmd({cmd:'options',action:{op:'set',settings:{car:${JSON.stringify(car)}}}})`)
    await until('the look', () => run(`return document.documentElement.classList.contains('drive')===${car === 'on'}`)); await sleep(500)
    for (const [name, page] of PAGES) {
      if (['歌单广场', '排行榜'].includes(name)) {
        await tap(name, button(name, '.page-seg'))
      } else {
        if (await more()) { await tap('更多', `document.querySelector('.tabs button:last-child')`); await sleep(350) }
        // The compact drawer lists the tools directly.
        if (['effects', 'recognize', 'sync'].includes(page) && await run("return !!document.getElementById('navTools').offsetWidth")) {
          await tap('工具', "document.getElementById('navTools')")
          await tap(name, button(name, 'dialog.menu[open]'))
        } else await tap(name, item(name))
      }
      await until(`${look}: ${name} opens`, () => run(`return page===${JSON.stringify(page)}&&document.getElementById('stage').innerText.trim().length>12&&!document.querySelector('#shellRoot.nav-open')`))
    }
    await shot(`${look}-settings`)
    for (const name of ['外观', '桌面歌词', '下载', '连接与备份', '播放', '外观']) {
      await tap(name, button(name)); await until(`${look}: ${name}`, () => run(`const b=${button(name)};return !!b&&b.className.includes('on')&&document.querySelectorAll('#stage .s-row').length>3`))
    }
    // It stays where it was scrolled to while the page looks after what is new.
    await run(`document.getElementById('stage').scrollTop=60`); await sleep(2500); assert.ok(await run(`return document.getElementById('stage').scrollTop>30`), `${look}: goes back to the top`)
    // A list opens under the finger, and what is chosen there counts.
    await tap('常规', button('常规')); await until(`${look}: 常规`, () => run(`return [...document.querySelectorAll('#stage .s-row')].some(e=>e.textContent.includes('车机模式'))`))
    const list = `[...document.querySelectorAll('#stage .s-row')].find(e=>e.textContent.includes('车机模式')).querySelector('select')`
    await tap('车机模式', list); await until(`${look}: the list opens`, () => run(`return !!document.querySelector('dialog.menu[open] button')`)); await sleep(300); await shot(`${look}-list`)
    const other = car === 'on' ? '总是' : '关闭'
    await tap(other, button(other, 'dialog.menu')); await until(`${look}: the list closes`, () => run(`return !document.querySelector('dialog[open]')&&snap.options.car===${JSON.stringify(car)}`))
    // A song by finger, and its page.
    if (await more()) { await tap('更多', `document.querySelector('.tabs button:last-child')`); await sleep(350) }
    await tap('主页', item('主页')); await sleep(400)
    if (!await run('return snap.playback.playing')) await tap('播放', `document.getElementById('playBtn')`)
    await until(`${look}: it plays`, () => run('return snap.playback.playing&&!snap.playback.loading&&snap.playback.position_sec>0'))
    await tap('播放列表', `document.querySelector('.list-btn')`); await until(`${look}: the queue`, () => run(`return queueBox.open&&document.querySelectorAll('#queuePanel .q-row').length>0`)); await sleep(400); await shot(`${look}-queue`)
    await tap('关闭播放列表', `document.querySelector('#queuePanel .q-head .icon-mini:last-child')`); await until('the queue closes', () => run('return !queueBox.open'))
    await sleep(400); await tap('封面', `document.getElementById('lcdArt')`); await until(`${look}: the lyrics`, () => run(`return page==='lyrics'`)); await sleep(600); await shot(`${look}-lyrics`)
    await sh('input keyevent 4'); await until('back', () => run(`return page!=='lyrics'`))
    assert.deepEqual(broken, [], look)
    console.log(look, dpi, await run('return innerWidth+"x"+innerHeight'), 'ok')
  }
  console.log('taps ok')
} finally {
  await sh(`wm density reset; am force-stop ${APP}; settings put system user_rotation ${before[1] === 'null' ? 0 : before[1]}; settings put system accelerometer_rotation ${before[0]}; rm -rf /sdcard/Music/lxtaps`).catch(() => {}); if (wire) wire.close()
  await rm(own, { recursive: true, force: true })
}
