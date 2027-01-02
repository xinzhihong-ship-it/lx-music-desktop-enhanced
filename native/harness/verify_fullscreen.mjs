// The lyrics page on the whole screen, in a real browser: the bar with position, speed and volume, keys,
// clicks on the picture, hiding by itself, and the way back.
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const here = path => fileURLToPath(new URL(path, import.meta.url))
const ffmpeg = here('../../node_modules/@ffmpeg-installer/win32-x64/ffmpeg.exe')
const chrome = [process.env.LX_BROWSER, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'].find(p => p && existsSync(p))
if (!chrome || !existsSync(ffmpeg)) {
  console.log('skipped: needs a browser and ffmpeg from node_modules')
  process.exit(0)
}
const root = await mkdtemp(join(tmpdir(), 'lx-full-'))
await mkdir(join(root, 'plugins')); await mkdir(join(root, 'music'))
execFileSync(ffmpeg, ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=size=640x360:rate=25', '-f', 'lavfi', '-i', 'sine=frequency=330', '-t', '90', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', join(root, 'music', '甲 - 影片.mp4')])
const child = spawn(process.env.LX_TEST_EXE || here('./target/release/lx-harness.exe'), ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins'), join(root, 'music')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
let browser
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const cmd = async (cmd, args = {}) => {
    const r = await (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    assert.equal(r.ok, true, `${cmd} ${r.error}`); return r.snapshot
  }
  browser = spawn(chrome, ['--headless=new', '--use-mock-keychain', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${join(root, 'browser')}`, '--window-size=1280,800', '--no-first-run', 'about:blank'], { windowsHide: true })
  const at = await new Promise((done, fail) => { let t = ''; browser.stderr.on('data', d => { t += d; const m = t.match(/ws:\/\/[^\s/]+/); if (m) done(m[0].replace('ws', 'http')) }); setTimeout(() => fail(Error('no browser')), 15000).unref() })
  const tab = (await (await fetch(at + '/json/list')).json()).find(t => t.type === 'page')
  const socket = new WebSocket(tab.webSocketDebuggerUrl); await once(socket, 'open')
  const waiting = new Map(), errors = []; let id = 0
  socket.onmessage = e => { const m = JSON.parse(e.data); waiting.get(m.id)?.(m.result); if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description) }
  const call = (method, params = {}) => new Promise(done => { waiting.set(++id, done); socket.send(JSON.stringify({ id, method, params })) })
  const ev = async js => { const r = await call('Runtime.evaluate', { expression: js, awaitPromise: true, returnByValue: true }); assert.ok(!r.exceptionDetails, js + ' ' + r.exceptionDetails?.exception?.description); return r.result.value }
  const until = async (js, what) => { for (let i = 0; i < 80; i++) { if (await ev(js)) return; await sleep(100) } assert.fail(what + ' ' + await ev(`JSON.stringify([snap.playback, full])`)) }
  const mouse = (type, [x, y], extra = {}) => call('Input.dispatchMouseEvent', { type, x, y, ...extra })
  const click = async (to, count = 1) => {
    if (typeof to === 'string') { const sel = to; to = await ev(`(()=>{const e=document.querySelector(${JSON.stringify(sel)});if(!e)return null;const r=e.getBoundingClientRect();return [r.left+r.width/2,r.top+r.height/2]})()`); assert.ok(to, sel) }
    await mouse('mouseMoved', to)
    for (let n = 1; n <= count; n++) for (const type of ['mousePressed', 'mouseReleased']) await mouse(type, to, { button: 'left', clickCount: n })
    await sleep(150)
  }
  const key = async (name, code) => { for (const type of ['keyDown', 'keyUp']) await call('Input.dispatchKeyEvent', { type, key: name, code: name === ' ' ? 'Space' : name, windowsVirtualKeyCode: code, text: type === 'keyDown' && name === ' ' ? ' ' : undefined }) }
  await call('Runtime.enable'); await call('Page.enable'); await call('Page.navigate', { url: web + '/' }); await call('Page.bringToFront'); await call('Emulation.setFocusEmulationEnabled', { enabled: true })
  await cmd('activate-plugin', { plugin_id: 'language.zh-cn' }); await cmd('set-volume', { volume: 40 })
  await cmd('import-local-paths', { paths: [join(root, 'music', '甲 - 影片.mp4')] })
  let s; for (let i = 0; i < 60; i++) { s = await (await fetch(web + '/api/snapshot')).json(); if (s.tracks.some(t => t.title.includes('影片'))) break; await sleep(100) }
  await cmd('play-track', { track_id: s.tracks.find(t => t.title.includes('影片')).id })
  await until(`typeof snap === 'object' && !!snap?.playback?.playing`, 'plays')
  await ev(`showFilm(true)`); await until(`film.v?.readyState > 2`, 'picture')

  const FULL = '.lyr-top [aria-label$="全屏"]'
  await click(FULL); await until(`full.on && !!document.fullscreenElement && !fullBar().hidden`, 'whole screen')
  assert.deepEqual(await ev(`(()=>{const f=document.querySelector('video.film').getBoundingClientRect();return [f.left,f.top,f.width===innerWidth,f.height===innerHeight]})()`), [0, 0, true, true])
  assert.deepEqual(await ev(`['.full-seek','.full-volume','.full-play .main'].map(q=>{const r=document.querySelector(q).getBoundingClientRect(),e=document.elementFromPoint(r.left+r.width/2,r.top+r.height/2);return !!e?.closest(q)})`), [true, true, true], 'nothing covers the bar')
  assert.equal(await ev(`document.querySelectorAll('.full-time span')[1].textContent`), '01:30')
  // The middle of the bar is the middle of the song.
  await click('.full-seek'); await until(`Math.abs(songTime() - 45000) < 4000 && Math.abs(film.v.currentTime - songTime() / 1000) < 1`, 'position')
  await click('.full-play .full-key:nth-child(2)'); await until(`songTime() < 41000`, 'ten seconds back')
  await key('ArrowRight', 39); await until(`songTime() > 40000`, 'five seconds on')
  await click('.full-more .btn:nth-child(2)')
  assert.deepEqual(await ev(`(()=>{const p=document.querySelector('.menu-pane').getBoundingClientRect(),e=document.elementFromPoint(p.left+30,p.bottom-20);return [!!e.closest('.menu-pane'),p.top>=0]})()`), [true, true], 'the menu is seen')
  await ev(`[...document.querySelectorAll('.menu button')].find(b=>b.textContent.includes('1.50')).click()`)
  await until(`snap.playback.speed_percent === 150 && document.querySelector('.full-more').textContent.includes('1.5x')`, 'speed')
  await click('.full-volume'); await until(`Math.abs(snap.playback.volume - 50) < 4`, 'volume')
  await key('ArrowUp', 38); await until(`snap.playback.volume > 52`, 'louder')
  await key(' ', 32); await until(`!snap.playback.playing`, 'space stops'); await sleep(2900)
  assert.equal(await ev(`document.documentElement.classList.contains('rest')`), false, 'stays while the song rests')
  await click([640, 300]); await until(`snap.playback.playing`, 'a click goes on')
  await until(`document.documentElement.classList.contains('rest')`, 'hides'); await mouse('mouseMoved', [500, 320])
  await until(`!document.documentElement.classList.contains('rest')`, 'comes back')
  // An open menu stops nothing behind it: the clock goes on, and so does what somebody else changes.
  await click('.full-more .btn:nth-child(2)'); await until(`!!menuOpen`, 'menu')
  const began = await ev(`songTime()`); await sleep(4500)
  assert.ok(await ev(`songTime()`) - began > 5500, 'the song goes on behind a menu ' + began + ' ' + await ev(`songTime()`))
  await cmd('toggle-play'); await until(`!snap.playback.playing && !!menuOpen && document.querySelectorAll('.menu button').length > 3`, 'stops behind the menu')
  await cmd('toggle-play'); await until(`snap.playback.playing && !!menuOpen`, 'plays behind the menu')
  await key('Escape', 27); await until(`!menuOpen`, 'menu closed')
  await click('.full-more .btn:nth-child(3)'); await until(`!film.wide && document.querySelector('.lyr-body > :nth-child(2)').getBoundingClientRect().width > 200`, 'lyrics beside the picture')
  await click('.full-more .btn:nth-child(3)'); await until(`film.wide`, 'only the picture')
  await click([640, 300], 2); await until(`!full.on && !document.fullscreenElement && page === 'lyrics' && !film.wide && fullBar().hidden`, 'two clicks leave')
  assert.equal(await ev(`snap.playback.playing`), true)
  await sleep(300); await click(FULL); await until(`full.on`, 'again')
  await click('.lyr-top [aria-label="收起"]'); await until(`!full.on && !document.fullscreenElement && page !== 'lyrics'`, 'closing the page leaves too')
  // Nor does a field that keeps the focus: what plays is shown, and so is that it stopped.
  await ev(`document.querySelector('[data-part=quality] select').focus()`)
  await cmd('toggle-play'); await until(`document.activeElement.matches('[data-part=quality] select') && document.getElementById('playBtn').innerHTML.includes('M8 5v14')`, 'stopped')
  await cmd('toggle-play'); await until(`document.activeElement.matches('[data-part=quality] select') && !document.getElementById('playBtn').innerHTML.includes('M8 5v14')`, 'plays')
  assert.deepEqual(errors, [])
  console.log('whole screen: position, speed, volume, keys, clicks, hiding, way back')
} finally {
  browser?.kill(); child.kill(); await sleep(500); await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
}
