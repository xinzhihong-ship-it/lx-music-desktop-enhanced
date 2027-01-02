// The browser as loudspeaker: parts of a song, a song that is still arriving, reports of the page,
// plain samples for formats browsers do not know, and a real browser when one is installed.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-browser-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const music = join(root, 'music')
await mkdir(join(root, 'plugins'))
await mkdir(music)
const tone = (seconds, hz) => {
  const rate = 44100, count = Math.round(rate * seconds), wav = Buffer.alloc(44 + count * 2)
  wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8)
  wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22); wav.writeUInt32LE(rate, 24)
  wav.writeUInt32LE(rate * 2, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34)
  wav.write('data', 36); wav.writeUInt32LE(count * 2, 40)
  for (let i = 0; i < count; i++) wav.writeInt16LE(Math.round(Math.sin(i / rate * 2 * Math.PI * hz) * 6000), 44 + i * 2)
  return wav
}
const first = tone(20, 220)
await writeFile(join(music, '一 - 甲.wav'), first)
await writeFile(join(music, '二 - 乙.wav'), tone(3, 330))
await writeFile(join(music, '三 - 丙.wav'), tone(4, 440))

// An online song that arrives slowly.
const long = tone(60, 262)
let base = '', gate = null
const server = createServer(async (req, res) => {
  if (req.url === '/index.js') {
    return res.end(`/**\n * @name 慢\n */
const { EVENT_NAMES, on, send } = lx
on(EVENT_NAMES.request, async () => '${base}/song')
send(EVENT_NAMES.inited, { sources: { wy: { type: 'music', actions: ['musicUrl'], qualitys: ['128k', '320k', 'flac'] } } })`)
  }
  res.writeHead(200, { 'Content-Type': 'audio/wav', 'Content-Length': long.length })
  res.write(long.subarray(0, 1_200_000))
  await sleep(400)
  res.write(long.subarray(1_200_000, 1_500_000))
  await gate
  res.end(long.subarray(1_500_000))
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
base = `http://127.0.0.1:${server.address().port}`

const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins'), music], { env: { ...process.env, LX_DOCKER: '1', LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
let browser
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const cmd = async (cmd, args = {}) => {
    const r = await (await fetch(web + '/api/command', { method: 'POST', body: JSON.stringify({ cmd, ...args }) })).json()
    assert.equal(r.ok, true, r.error)
    return r.snapshot
  }
  const until = async (what, test, seconds = 15) => {
    let s
    for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(50)) if (test(s = await state())) return s
    assert.fail(`${what}: ${s.status_message} ${JSON.stringify(s.playback)}`)
  }
  const heard = report => fetch(web + '/api/heard', { method: 'POST', body: JSON.stringify(report) }).then(r => assert.equal(r.status, 204))
  const ask = (sound, range, method = 'GET') => fetch(`${web}/api/audio?sound=${sound}`, { method, headers: range ? { Range: range } : {} })

  let s = await state()
  assert.deepEqual(s.playback.browser, { sound: 0, intent: 0, jump: 0, heard: false }, 'a server starts with the browser')
  const idle = s
  assert.ok(Number.isSafeInteger(idle.web_run) && idle.web_run > 0)
  assert.ok(Number.isSafeInteger(idle.web_seq) && idle.web_seq > 0)
  const lean = await (await fetch(web + '/api/snapshot?have=x:0')).json()
  assert.equal(lean.web_run, idle.web_run)
  assert.ok(lean.web_seq > idle.web_seq)
  s = await cmd('open-playlist', { playlist_id: 'local:all' })
  assert.equal(s.web_run, idle.web_run)
  assert.ok(s.web_seq > lean.web_seq)
  const id = name => s.tracks.find(t => t.title.includes(name) || t.artist.includes(name)).id
  const [a, b, c] = ['甲', '乙', '丙'].map(id)
  const play = async track => { const old = (await state()).playback.browser.sound; await cmd('play-track', { track_id: track }); return until('song', s => s.playback.browser.sound > old && s.playback.current_track?.id === track) }

  s = await play(a)
  let { sound } = s.playback.browser
  assert.ok(Math.abs(s.playback.duration_sec - 20) <= 1)
  let r = await ask(sound)
  assert.deepEqual([r.status, r.headers.get('content-type'), r.headers.get('accept-ranges')], [200, 'audio/wav', 'bytes'])
  assert.ok(Buffer.from(await r.arrayBuffer()).equals(first), 'whole song')
  r = await ask(sound, 'bytes=0-1')
  assert.deepEqual([r.status, r.headers.get('content-range'), await r.text()], [206, `bytes 0-1/${first.length}`, 'RI'])
  r = await ask(sound, 'bytes=1000-')
  assert.ok(Buffer.from(await r.arrayBuffer()).equals(first.subarray(1000)), 'from the middle')
  r = await ask(sound, 'bytes=-10', 'HEAD')
  assert.deepEqual([r.status, r.headers.get('content-length')], [206, '10'])
  assert.equal((await ask(sound, `bytes=${first.length}-`)).status, 416)
  assert.equal((await ask(sound - 1)).status, 404)

  // Nobody plays it, so it stands still. Then a page does.
  s = await until('waits', s => s.playback.loading)
  assert.equal(s.playback.position_ms, 0)
  await heard({ sound, jump: 0, position: 5, duration: 20, sounding: true })
  s = await until('goes on', s => s.playback.browser.heard && s.playback.position_ms >= 5000 && !s.playback.loading)
  assert.ok(s.playback.position_ms < 7000)
  await cmd('seek', { position_sec: 12 })
  s = await until('jump', s => s.playback.browser.jump === 1)
  await heard({ sound, jump: 0, position: 6, duration: 20, sounding: true })
  await sleep(200)
  assert.ok((await state()).playback.position_ms >= 12000, 'a late report changes nothing')
  const playing = s.playback.browser.intent
  assert.ok(playing > 0)
  await cmd('toggle-play')
  s = await until('pause', s => !s.playback.playing)
  const paused = s.playback.browser.intent
  assert.ok(paused > playing)
  assert.equal(s.playback.browser.sound, sound)
  await cmd('toggle-play')
  s = await until('on', s => s.playback.playing)
  assert.ok(s.playback.browser.intent > paused)
  assert.equal(s.playback.browser.sound, sound)
  await heard({ sound, intent: playing, jump: 1, position: 20, duration: 20, ended: true })
  await sleep(200)
  assert.equal((await state()).playback.browser.sound, sound, 'a late end from before the pause cannot skip')
  // A previous release that sends no intent can still report the real end.
  await heard({ sound, jump: 1, position: 20, duration: 20, ended: true })
  s = await until('next song by itself', s => s.playback.browser.sound > sound)
  assert.notEqual(s.playback.current_track.id, a)
  console.log('parts, reports, jumps and the next song')

  // A format the browser cannot read comes again as plain samples, then the player gives up.
  await cmd('set-auto-skip-on-error', { enabled: false })
  s = await play(b)
  sound = s.playback.browser.sound
  await heard({ sound, failed: true })
  s = await until('samples', s => s.playback.browser.sound > sound)
  assert.equal(s.playback.current_track.id, b)
  sound = s.playback.browser.sound
  r = await ask(sound, 'bytes=0-3')
  assert.deepEqual([r.status, r.headers.get('content-type'), await r.text()], [206, 'audio/wav', 'RIFF'])
  await heard({ sound, failed: true })
  s = await until('gives up', s => !s.playback.playing && !s.playback.loading)
  assert.match(s.status_message, /浏览器无法播放/)
  console.log('unknown formats')

  await cmd('import-lx-source-online', { url: base + '/index.js' })
  await until('script', s => s.sources.scripts[0]?.phase === 'ready')
  await cmd('search-online', { query: '海阔天空 Beyond', source: 'wy' })
  s = await until('search', s => !s.catalog_loading && s.tracks.length > 5)
  const found = s.tracks[0].id
  let open; gate = new Promise(done => { open = done })
  s = await play(found)
  sound = s.playback.browser.sound
  r = await ask(sound, 'bytes=1000000-1399999')
  assert.deepEqual([r.status, r.headers.get('content-range')], [206, `bytes 1000000-1399999/${long.length}`])
  assert.ok(Buffer.from(await r.arrayBuffer()).equals(long.subarray(1_000_000, 1_400_000)), 'before all of it is here')
  const rest = ask(sound, `bytes=${long.length - 1000}-`).then(r => r.arrayBuffer())
  assert.equal(await Promise.race([rest, sleep(400, 'waits')]), 'waits')
  open()
  assert.ok(Buffer.from(await rest).equals(long.subarray(-1000)), 'the end once it arrived')
  console.log('a song that is still arriving')

  const chrome = [process.env.LX_CHROME, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p))
  if (!chrome) {
    console.log('NOT CHECKED: no browser on this computer')
  } else {
    // An ALAC file, which Chrome cannot read.
    s = await cmd('open-playlist', { playlist_id: 'local:all' })
    const alac = s.transfers.formats.find(f => f.id === 'alac')?.usable
    if (alac) {
      await cmd('download', { action: { op: 'convert', files: [join(music, '三 - 丙.wav')], format: 'alac', folder: join(root, 'alac') } })
      await until('conversion', s => s.transfers.conversions[0]?.state === 'done')
    }
    await cmd('stop').catch(() => {})
    browser = spawn(chrome, ['--headless=new', '--incognito', '--use-mock-keychain', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${join(root, 'chrome')}`, '--no-first-run', 'about:blank'])
    const address = await new Promise(done => { let t = ''; browser.stderr.on('data', d => { t += d; const m = t.match(/ws:\/\/\S+/); if (m) done(m[0]) }) })
    const tab = (await (await fetch(`http://127.0.0.1:${new URL(address).port}/json/list`)).json()).find(t => t.type === 'page')
    const socket = new WebSocket(tab.webSocketDebuggerUrl)
    await new Promise(done => { socket.onopen = done })
    let n = 0
    const waiting = new Map(), errors = []
    socket.onmessage = e => { const m = JSON.parse(e.data); waiting.get(m.id)?.(m.result ?? m.error); if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description) }
    const call = (method, params = {}) => new Promise(done => { waiting.set(++n, done); socket.send(JSON.stringify({ id: n, method, params })) })
    const js = async expression => (await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true })).result?.value
    await call('Runtime.enable')
    await call('Page.enable')
    s = await play(a)
    await call('Page.navigate', { url: web + '/' })
    // It stays silent until somebody touches the page.
    for (let i = 0; i < 100 && !(await js('typeof here !== "undefined" && here.blocked')); i++) await sleep(50)
    assert.equal(await js('here.blocked'), true)
    assert.equal((await state()).playback.browser.heard, false)
    for (const type of ['mousePressed', 'mouseReleased']) await call('Input.dispatchMouseEvent', { type, x: 640, y: 5, button: 'left', clickCount: 1 })
    s = await until('sound after a click', s => s.playback.browser.heard && s.playback.position_ms > 700)
    const near = async () => { const [page, s] = await Promise.all([js('document.getElementById("webAudio").currentTime'), state()]); return Math.abs(page - s.playback.position_ms / 1000) }
    // A busy computer may answer one of the two late.
    let apart = 9
    for (let i = 0; i < 10 && apart >= 0.7; i++) apart = await near()
    assert.ok(apart < 0.7, `apart by ${apart}`)
    await cmd('seek', { position_sec: 15 })
    let place = 0
    for (let i = 0; i < 60 && place < 15; i++) { await sleep(50); place = await js('document.getElementById("webAudio").currentTime') }
    assert.ok(place > 15 && place < 18, `at ${place}`)
    await cmd('toggle-play')
    await until('page stops', () => true)
    for (let i = 0; i < 60 && !(await js('document.getElementById("webAudio").paused')); i++) await sleep(50)
    assert.equal(await js('document.getElementById("webAudio").paused'), true)
    await js('togglePlayWebAware()')
    await until('page goes on', s => s.playback.browser.heard)
    sound = (await state()).playback.browser.sound
    s = await until('plays to the end and on', s => s.playback.browser.sound > sound && s.playback.browser.heard, 15)
    assert.notEqual(s.playback.current_track.id, a)
    // Another song while one plays.
    await cmd('play-track', { track_id: c })
    await until('switched', s => s.playback.current_track.id === c && s.playback.browser.heard && s.playback.position_ms > 300)
    // The page itself stops, as with headphones that are pulled out.
    await js('document.getElementById("webAudio").pause()')
    await until('the player stops too', s => !s.playback.playing)
    console.log('a real browser plays, follows and goes on by itself')
    if (alac) {
      await cmd('import-local-paths', { paths: [join(root, 'alac')] })
      s = await until('imported', s => s.playlists.some(l => l.name.includes('alac')) || s.tracks.some(t => /\.m4a/.test(t.id)))
      const list = s.playlists.find(l => l.name.includes('alac'))
      if (list) s = await cmd('open-playlist', { playlist_id: list.id })
      const song = s.tracks.find(t => /m4a/.test(t.id)).id
      await cmd('play-track', { track_id: song })
      s = await until('ALAC is heard', s => s.playback.current_track?.id === song && s.playback.browser.heard)
      console.log('ALAC through plain samples')
    } else {
      console.log('NOT CHECKED: this computer cannot write ALAC')
    }
    // The guide for plugins and the plugins stay where one scrolled to, though the page is drawn again every second.
    const inner = (go, sel, way) => js(`(async () => { ${go}; const box = () => document.querySelector('${sel}'); box().${way} = 60; await new Promise(r => setTimeout(r, 2300)); return box().${way} })()`)
    await call('Emulation.setDeviceMetricsOverride', { width: 1000, height: 500, deviceScaleFactor: 1, mobile: false })
    assert.equal(await inner('await openGuide()', '.hub-main', 'scrollTop'), 60, 'the guide jumped')
    assert.equal(await inner("setGroup('theme')", '.hub-main', 'scrollTop'), 60, 'the plugins jumped')
    await call('Emulation.setDeviceMetricsOverride', { width: 390, height: 700, deviceScaleFactor: 1, mobile: false })
    assert.equal(await inner("setPage('charts')", '.chart-tabs', 'scrollLeft'), 60, 'the platforms jumped')
    console.log('nothing jumps while it is read')
    // The menus are drawn by the page: opened with the mouse, walked through with the keys.
    await call('Emulation.setDeviceMetricsOverride', { width: 1200, height: 800, deviceScaleFactor: 1, mobile: false })
    const key = async name => {
      for (const type of ['keyDown', 'keyUp']) await call('Input.dispatchKeyEvent', { type, key: name, code: name })
      await sleep(80)
    }
    const press = async selector => {
      const at = await js(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2] })()`)
      for (const type of ['mousePressed', 'mouseReleased']) await call('Input.dispatchMouseEvent', { type, x: at[0], y: at[1], button: 'left', clickCount: 1 })
      await sleep(200)
    }
    const menus = () => js('document.querySelectorAll(".menu-pane").length')
    await js("setPage('library'), 1")
    await sleep(300)
    await js("listMenu('native:queue'), 1")
    assert.equal(await menus(), 1, 'the menu of a list')
    assert.equal(await js('document.querySelector(".menu-pane").innerText.trim()'), '下一首播放\n还没有歌曲')
    await key('Escape')
    await sleep(250)
    await js("menu('', [['播放', () => {}], null, ['排序', [['按平台', () => {}]]]], { at: { x: 200, y: 200 } }), document.querySelectorAll('.menu button')[1].focus()")
    await key('ArrowRight')
    assert.equal(await menus(), 2, 'the ways to sort')
    await key('Escape')
    await sleep(250)
    assert.equal(await menus(), 0, 'Esc closes them')
    await js("setPage('settings'), 1")
    await sleep(400)
    const choice = () => js(`document.querySelector('.stage select').value`)
    await press('.stage select')
    assert.equal(await menus(), 1, 'the choices of a setting')
    const was = await choice()
    await key('ArrowDown')
    await key('Escape')
    assert.equal(await choice(), was)
    console.log('menus open, nest and close')

    // A corrupt local file should get the same actionable explanation
    // through a real browser as through native output, even after a retry.
    const damaged = '音频文件可能已损坏或不完整，请重新导入完整文件'
    const card = s => s.jobs.find(j => j.id === 'trouble')
    const broken = async (track, label) => {
      const stopped = await until(label, s => s.playback.current_track?.id === track && card(s) && !s.playback.loading)
      assert.equal(stopped.playback.playing, false)
      assert.equal(card(stopped).detail, damaged, label + ': ' + card(stopped).detail)
      assert.ok(stopped.playback.browser && !stopped.playback.browser.heard)
      console.log(label, card(stopped).detail)
    }
    await cmd('open-playlist', { playlist_id: 'local:all' })
    const sizes = [44, 16044, 12, 36, 43, 4]
    const paths = sizes.map(n => join(root, 'broken-' + n + '.wav'))
    for (const [i, size] of sizes.entries()) await writeFile(paths[i], first.subarray(0, size))
    const imported = await cmd('import-local-paths', { paths })
    for (const [i, size] of sizes.entries()) {
      const track = imported.tracks.find(t => t.id === 'path:' + paths[i]).id
      await cmd('play-track', { track_id: track })
      await broken(track, 'local WAV ' + size)
      if (size !== 4) continue
      await cmd('toggle-play')
      await broken(track, 'retry WAV ' + size)
      await cmd('play-track', { track_id: a })
      await until('browser recovers after error', s => s.playback.current_track?.id === a && s.playback.browser.heard && !card(s))
      await cmd('lists', { action: { op: 'queue', track_ids: [track] } })
      await cmd('queue', { action: { op: 'play-later', track_id: track } })
      await broken(track, 'waiting WAV ' + size)
    }
    for (const [language, expected] of [
      ['zh-cn', damaged],
      ['zh-tw', '音訊檔可能已損壞或不完整，請重新匯入完整檔案'],
      ['en-us', 'The audio file may be damaged or incomplete. Import a complete copy.'],
    ]) {
      await cmd('activate-plugin', { plugin_id: 'language.' + language })
      const visible = () => js('document.body.innerText.includes(' + JSON.stringify(expected) + ')')
      for (let i = 0; i < 70 && !await visible(); i++) await sleep(100)
      assert.equal(await visible(), true, language + ' damaged WAV message visible on page')
      console.log(language, 'damaged WAV message visible')
    }
    await cmd('activate-plugin', { plugin_id: 'language.zh-cn' })
    assert.deepEqual(errors, [])
    await cmd('activate-plugin', { plugin_id: 'audio.rust-native' })
    assert.equal((await until('back', s => !s.playback.browser)).playback.browser, null)
    for (let i = 0; i < 40 && await js('document.getElementById("webAudio").hasAttribute("src")'); i++) await sleep(50)
    assert.equal(await js('document.getElementById("webAudio").hasAttribute("src")'), false)
  }
} finally {
  browser?.kill()
  child.kill()
  await once(child, 'exit')
  server.closeAllConnections()
  server.close()
  await sleep(300)
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
}
