// Singing on a phone with room for the words, the line to play from that goes with the page, the length of the song, and
// letters that follow the size that was chosen. Every point is tried, the ones that fail are named at the end.
// LX_BROWSER names another browser, LX_SHOTS a folder for pictures.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-round-')), music = join(root, 'music')
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins')); await mkdir(music)
function wav(title) {
  const part = (kind, data) => { const n = Buffer.alloc(4); n.writeUInt32LE(data.length); return Buffer.concat([Buffer.from(kind), n, data, Buffer.alloc(data.length & 1)]) }
  const sound = Buffer.alloc(16); sound.writeUInt16LE(1, 0); sound.writeUInt16LE(1, 2); sound.writeUInt32LE(8000, 4); sound.writeUInt32LE(16000, 8); sound.writeUInt16LE(2, 12); sound.writeUInt16LE(16, 14)
  return part('RIFF', Buffer.concat([Buffer.from('WAVE'), part('fmt ', sound), part('LIST', Buffer.concat([Buffer.from('INFO'), part('INAM', Buffer.from(title + '\0')), part('IART', Buffer.from('甲\0'))])), part('data', Buffer.alloc(1920000))]))
}
const COUNT = 30, name = n => '第' + String(n).padStart(3, '0') + '首'
for (let n = 1; n <= COUNT; n++) await writeFile(join(music, String(n).padStart(3, '0') + '.wav'), wav(name(n)))
// Words of its own beside every song: one of them each four seconds.
const lrc = Array.from({ length: 29 }, (_, i) => `[${String(Math.floor(i * 4 / 60)).padStart(2, '0')}:${String(i * 4 % 60).padStart(2, '0')}.00]这是第${i + 1}句歌词唱得很慢`).join('\n')
for (let n = 1; n <= COUNT; n++) await writeFile(join(music, String(n).padStart(3, '0') + '.lrc'), lrc)

const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
let browser; const failed = []
const point = async (what, test) => { try { await test(); console.log('ok   ' + what) } catch (e) { failed.push(what); console.log('FAIL ' + what + ': ' + String(e.message).replace(/\s+/g, ' ').slice(0, 500)) } }
try {
  const web = String((await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0]).match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const ask = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const ok = async (cmd, args) => { const r = await ask(cmd, args); assert.equal(r.ok, true, `${cmd}: ${r.error}`); return r }
  const soon = async (what, test) => { let s; for (let i = 0; i < 60; i++) { if (test(s = await state())) return s; await sleep(100) } assert.fail(`${what}: ${s.active_playlist_id} ${s.tracks.length} ${s.status_message}`) }
  await ok('activate-plugin', { plugin_id: 'language.zh-cn' })
  await ok('import-local-paths', { paths: [music] })
  await ok('open-playlist', { playlist_id: 'local:all' })
  const s = await soon('all songs', s => s.active_playlist_id === 'local:all' && s.tracks.length === COUNT)
  const of = n => s.tracks.find(t => t.title === name(n)).id
  const chrome = [process.env.LX_BROWSER, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p))
  assert.ok(chrome, 'this check needs a browser')
  browser = spawn(chrome, ['--headless', '--disable-gpu', '--no-sandbox', '--use-mock-keychain', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${join(root, 'browser')}`, '--window-size=1200,900', '--no-first-run', 'about:blank'], { windowsHide: true })
  let at; for (let i = 0; i < 150 && !at; i++) { at = await readFile(join(root, 'browser', 'DevToolsActivePort'), 'utf8').then(t => 'http://127.0.0.1:' + t.split('\n')[0].trim(), () => ''); if (!at) await sleep(100) }
  assert.ok(at, 'no browser')
  let tab; for (let i = 0; i < 50 && !tab; i++) { tab = await fetch(at + '/json').then(r => r.json()).then(l => l.find(t => t.type === 'page'), () => null); if (!tab) await sleep(100) }
  const socket = new WebSocket(tab.webSocketDebuggerUrl); await once(socket, 'open')
  let id = 0; const waits = new Map(), errors = []
  socket.onmessage = e => { const m = JSON.parse(e.data); if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text); waits.get(m.id)?.(m) }
  const call = (method, params = {}) => new Promise(r => { waits.set(++id, r); socket.send(JSON.stringify({ id, method, params })) })
  const run = async code => { const r = (await call('Runtime.evaluate', { expression: `(async()=>{${code}})()`, awaitPromise: true, returnByValue: true })).result; assert.ok(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value }
  const until = async (what, code, want) => { let got; for (let i = 0; i < 30; i++) { got = await run(code); if (want === undefined ? got : JSON.stringify(got) === JSON.stringify(want)) return got; await sleep(100) } assert.fail(`${what}: ${JSON.stringify(got)}`) }
  const shot = async name => { if (process.env.LX_SHOTS) { await mkdir(process.env.LX_SHOTS, { recursive: true }); await writeFile(join(process.env.LX_SHOTS, name + '.png'), Buffer.from((await call('Page.captureScreenshot', { format: 'png' })).result.data, 'base64')) } }
  await call('Page.enable'); await call('Runtime.enable'); await call('Emulation.setFocusEmulationEnabled', { enabled: true })
  const size = (width, height, mobile = false) => call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile })
  const PHONE = 'Mozilla/5.0 (Linux; Android 13; Pixel 6) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/VERSION Mobile Safari/537.36 LXMusicApp/0.1.0'
  // The player picks the page by the version of the browser.
  const version = (await run('return navigator.userAgent')).match(/Chrom\w+\/([\d.]+)/)[1]
  const open = async (width, height, mobile = false) => {
    await call('Emulation.setUserAgentOverride', { userAgent: (mobile ? PHONE : 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/VERSION Safari/537.36').replace('VERSION', version) })
    await call('Emulation.setTouchEmulationEnabled', { enabled: mobile }); await size(width, height, mobile)
    await run('window.before = true'); await call('Page.navigate', { url: web })
    await until('the page', 'return !window.before && typeof snap !== "undefined" && !!snap')
  }
  /** What is there and can be pressed, by its text or its name. */
  const KEY = (text, inside = '') => `[...document.querySelectorAll(${JSON.stringify(inside + ' button,' + inside + ' [role=menuitem]')})].reverse().find(b => b.offsetWidth && (b.textContent.trim() === '${text}' || b.getAttribute('aria-label') === '${text}' || b.title === '${text}'))`
  const press = async (text, inside) => { await until('the button ' + text, `return !!${KEY(text, inside)}`); await run(`${KEY(text, inside)}.click()`) }
  const away = () => run(`document.querySelectorAll('dialog[open]').forEach(d => d.close()); typeof closeMenu === 'function' && closeMenu()`)
  const set = (settings) => ok('options', { action: { op: 'set', settings } })
  const lyrics = async (view, width, height, mobile) => { await set({ lyric_view: view }); await open(width, height, mobile); await run('toggleLyricsStage(); phoneWords = true; render()'); await sleep(500) }
  const box = q => `(() => { const e = document.querySelector(${JSON.stringify(q)}); if (!e) return null; const r = e.getBoundingClientRect(); return { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: r.width, height: r.height } })()`
  await set({ lyric_view: 'sing' }); await ok('play-track', { track_id: of(3) })
  await soon('words to sing', s => s.sing.lines.length > 0 && s.playback.playing)

  // Everything of the player can be pressed where it is seen.
  const covered = () => run(`const bad = []; for (const e of document.querySelectorAll('.now button, .now input, .now-time span[role=button]')) { const r = e.getBoundingClientRect(); if (r.width < 2 || getComputedStyle(e).visibility === 'hidden') continue; for (const x of [.25, .5, .75]) { const top = document.elementFromPoint(r.left + r.width * x, r.top + r.height / 2); if (!e.contains(top)) { bad.push((e.getAttribute('aria-label') || e.title || e.textContent || e.tagName) + ' under ' + (top && (top.className || top.tagName))); break } } } return bad`)
  const PLAYER = `[...document.querySelectorAll('.now button, .now input, .now-time span[role=button]')].filter(e => e.getBoundingClientRect().width > 1).length`
  const sides = [['a phone', 360, 780, 60, 0.5], ['a small phone', 320, 568, 60, 0.3], ['a phone on its side', 780, 360, 0, 0.75], ['a small phone on its side', 640, 320, 0, 0.7], ['a small screen for driving', 640, 320, 0, 0.6, true], ['a low screen for driving', 800, 360, 0, 0.6, true], ['a screen for driving', 800, 480, 0, 0.6, true], ['a very low screen for driving', 640, 280, 0, 0.55, true], ['a tall screen for driving', 1024, 600, 90, 0.25, true]]
  for (const [what, width, height, row, room, drive] of sides)
    await point(`the buttons for singing leave room for the words on ${what}`, async () => {
      await set({ car: drive ? 'on' : 'auto' }); await lyrics('sing', width, height, true)
      const low = drive ? 56 : 44, texts = await run(`return [...document.querySelectorAll('.sing-keys button')].map(b => b.textContent.trim())`)
      for (const name of ['麦克风音高', '录音', '更多 ▾']) assert.ok(texts.includes(name), `${name} is not in ${texts}`)
      assert.ok(await run(`return ${PLAYER}`) >= 6, 'the player has its buttons, the bar and the time')
      assert.deepEqual(await covered(), [], 'the player is covered')
      assert.deepEqual(await run(`return [...document.querySelectorAll('.now button')].map(b => b.getBoundingClientRect()).filter(r => r.width > 1 && (r.width < ${drive ? 56 : 40} || r.height < ${low})).map(r => r.width + 'x' + r.height)`), [], 'small buttons of the player')
      const keys = await run(`return ${box('.sing-keys')}`), canvas = await run(`return ${box('.lyr-sing canvas')}`), now = await run(`return ${box('.now')}`)
      await shot('sing-' + what.replaceAll(' ', '-'))
      if (row) assert.ok(keys.height <= row, `the buttons take ${keys.height}`)
      assert.ok(canvas.height >= height * room && canvas.width >= width * (drive ? 0.4 : 0.5), `the words have ${canvas.width}x${canvas.height}`)
      assert.ok(keys.bottom <= now.top + 1 && keys.right <= width + 1, `buttons ${JSON.stringify(keys)} over the player ${JSON.stringify(now)}`)
      // Every button can be seen or scrolled to, and nothing lies over it.
      assert.deepEqual(await run(`const bad = []; for (const b of document.querySelectorAll('.sing-keys button')) { b.scrollIntoView({ block: 'nearest', inline: 'nearest' }); const r = b.getBoundingClientRect(); if (r.height < ${low} || !b.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2))) bad.push(b.textContent + ' ' + r.height) } return bad`), [])
      // Words of the song are on the upper part of the canvas, not only the notes.
      assert.ok(await run(`const c = document.querySelector('.lyr-sing canvas'), d = c.getContext('2d').getImageData(0, 0, c.width, Math.max(1, c.height - 140)).data; let n = 0; for (let i = 3; i < d.length; i += 4) n += d[i] > 120; return n`) > 200, 'no words above the notes')
      // The notes are drawn as well: below the words, in the lower part.
      assert.ok(await run(`const c = document.querySelector('.lyr-sing canvas'), h = Math.min(100, c.height / 2 | 0), d = c.getContext('2d').getImageData(0, c.height - h, c.width, h).data; let n = 0; for (let i = 3; i < d.length; i += 4) n += d[i] > 120; return n`) > 60, 'no notes below the words')
      // A plugin that fails has a button of its own in the row, with all it says behind it.
      for (const why of ['C:/<b>"plug & in"</b>/' + 'long'.repeat(60), '这个插件处理得太慢跟不上播放的速度请换一个插件试试']) {
        const trouble = await run(`window.failing = () => { snap.sing.voice = { ...snap.sing.voice, enabled: true, path: 'x', name: 'Plugin', on: true, trouble: true, state: ${JSON.stringify(why)} }; document.getElementById('stage').lastPage = null; render() }; failing(); const bad = []; let found = null; for (const b of document.querySelectorAll('.sing-keys button')) { b.scrollIntoView({ block: 'nearest', inline: 'nearest' }); const r = b.getBoundingClientRect(); if (r.height < ${low} || !b.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2))) bad.push(b.textContent + ' ' + r.height); if (b.classList.contains('sing-trouble')) found = b.textContent } const c = document.querySelector('.lyr-sing canvas').getBoundingClientRect(), k = document.querySelector('.sing-keys').getBoundingClientRect(), n = document.querySelector('.now').getBoundingClientRect(); failing(); document.querySelector('.sing-trouble').click(); const m = document.querySelector('dialog.menu[open] .menu-title'), r = m.getBoundingClientRect(); const out = { bad, found, high: c.height, clear: k.bottom <= n.top + 1, says: m.textContent, fits: r.left >= 0 && r.right <= innerWidth + 1 && m.scrollWidth <= m.clientWidth + 1 }; document.querySelector('dialog.menu[open]').close(); return out`)
        assert.deepEqual([trouble.bad, trouble.found, trouble.clear, trouble.says, trouble.fits], [[], '消音出错', true, 'Plugin：' + why, true])
        assert.ok(trouble.high >= height * room, `the words have ${trouble.high}`)
      }
    })
  await set({ car: 'auto' })
  await point('the row stays where it was moved to while a recording runs', async () => {
    await ok('record', { action: { op: 'set', settings: { what: 'music', source: 'player' } } })
    await lyrics('sing', 320, 568, true); await ok('update-layout', { font_size: 18 })
    await ok('record', { action: { op: 'toggle' } }); await soon('recording', s => s.record.on)
    try {
      await until('the clock', `return !!(document.querySelector('.sing-keys [data-recording]') || {}).textContent`); await sleep(1200)
      const was = await run(`const k = document.querySelector('.sing-keys'); k.scrollLeft = 9999; window.drawn = document.querySelector('.lyr-sing canvas'); return [k.scrollLeft, k.querySelector('[data-recording]').textContent]`)
      assert.ok(was[0] > 20, `nothing to move: ${was}`); await sleep(3200)
      const now = await run(`const k = document.querySelector('.sing-keys'); return [k.scrollLeft, k.querySelector('[data-recording]').textContent, window.drawn === document.querySelector('.lyr-sing canvas')]`)
      assert.notEqual(now[1], was[1], 'the clock stands'); assert.equal(now[0], was[0], 'the row went back'); assert.ok(now[2], 'the page was drawn anew for the clock')
      await run(`document.getElementById('stage').lastPage = null; render()`); assert.equal(await run(`return document.querySelector('.sing-keys').scrollLeft`), was[0], 'the row went back with a new page')
      assert.match(await run(`return document.querySelector('.sing-keys [data-recording]').textContent`), /^\d+:\d\d$/, 'the clock is there at once')
      assert.ok(await run(`return !document.querySelector('.sing-keys [data-mic-level]')`), 'a meter though only the music is recorded')
      assert.ok(await run(`snap.record.settings.what = 'both'; render(); return !!document.querySelector('.sing-keys [data-mic-level]')`), 'no meter while the voice is recorded')
    } finally { await ok('record', { action: { op: 'toggle' } }); await soon('stopped', s => !s.record.on); await until('the clock is gone', `return !document.querySelector('.sing-keys [data-recording]')`); await ok('update-layout', { font_size: 16 }) }
  })
  await point('the microphone can be tried from the lyrics page of a phone', async () => {
    await lyrics('sing', 360, 780, true); await press('更多 ▾', '.sing-keys')
    await until('the menu', `return !!document.querySelector('dialog.menu[open]')`)
    await run(`[...document.querySelectorAll('dialog.menu[open] [role=menuitem]')].find(b => b.textContent.startsWith('麦克风')).click()`)
    await until('the button to try it', `return [...document.querySelectorAll('dialog.menu[open] [role=menuitem]')].some(b => b.textContent.trim() === '试音')`)
    await away()
    // The button does what it says, also when the trial ended or a recording began while the menu was open. Nothing is sent: the microphone stays off.
    assert.deepEqual(await run(`const real = sendCmd, sent = [], was = { ...snap.record }; sendCmd = async c => { sent.push(c.cmd === 'record' && c.action.op === 'test' ? c.action.on : c) }
      try { for (const [before, after, name] of [[{ testing: false }, {}, '试音'], [{ testing: true }, {}, '停止试音'], [{ testing: true }, { testing: false }, '停止试音'], [{ testing: false }, { on: true }, '试音']]) { Object.assign(snap.record, { on: false }, before); micMenu(); const b = [...document.querySelectorAll('dialog.menu[open] [role=menuitem]')].find(b => b.textContent.trim() === name); Object.assign(snap.record, after); b.click(); sent.push(name) } } finally { sendCmd = real; Object.assign(snap.record, was) } return sent`), [true, '试音', false, '停止试音', false, '停止试音', '试音'])
    assert.ok(await run(`snap.record.testing = true; render(); const m = document.querySelector('.sing-keys [data-mic-level]'); return !!m && m.getBoundingClientRect().width > 0`), 'no meter while it is tried')
  })
  await point('large letters in English leave every button in reach', async () => {
    await ok('activate-plugin', { plugin_id: 'language.en-us' }); await ok('update-layout', { font_size: 18 })
    try {
      for (const [width, height, car] of [[360, 780, 'auto'], [640, 320, 'auto'], [640, 320, 'on'], [1024, 600, 'on']]) {
        await set({ car }); await lyrics('sing', width, height, true); assert.deepEqual(await covered(), [], `${width}x${height}`)
        assert.deepEqual(await run(`const bad = []; for (const b of document.querySelectorAll('.sing-keys button')) { b.scrollIntoView({ block: 'nearest', inline: 'nearest' }); const r = b.getBoundingClientRect(); if (b.scrollWidth > b.clientWidth + 1 || !b.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2))) bad.push(b.textContent) } return bad`), [], `${width}x${height}`)
      }
    } finally { await set({ car: 'auto' }); await ok('activate-plugin', { plugin_id: 'language.zh-cn' }); await ok('update-layout', { font_size: 16 }) }
  })
  await point('what the row leaves out is behind its last button', async () => {
    await lyrics('sing', 360, 780, true); await press('更多 ▾', '.sing-keys')
    const names = await until('the menu', `const all = [...document.querySelectorAll('dialog.menu[open] [role=menuitem] > span')].map(e => e.textContent.trim()); return all.length ? all : null`)
    for (const name of ['变调', '麦克风', '录什么', '找伴奏', '大小']) assert.ok(names.some(n => n.startsWith(name)), `${name} is not in ${names}`)
    await shot('sing-more')
    await run(`[...document.querySelectorAll('dialog.menu[open] [role=menuitem]')].find(b => b.textContent.startsWith('变调')).click()`); await sleep(200)
    await run(`[...document.querySelectorAll('dialog.menu[open] [role=menuitem]')].find(b => b.textContent.trim() === '+2').click()`)
    await soon('two half tones up', s => Math.round(12 * Math.log2(s.sound.pitch.percent / 100)) === 2)
    await ok('sound', { action: { op: 'pitch', percent: 100 } })
    // An entry can open a menu of its own.
    await press('更多 ▾', '.sing-keys'); await run(`[...document.querySelectorAll('dialog.menu[open] [role=menuitem]')].find(b => b.textContent.startsWith('录什么')).click()`)
    await until('what to record', `return [...document.querySelectorAll('dialog.menu[open] [role=menuitem]')].some(b => b.textContent.includes('麦克风'))  && !document.querySelector('dialog.menu[open]').textContent.includes('找伴奏')`); await away()
  })
  await point('a window keeps all buttons for singing', async () => {
    await lyrics('sing', 1200, 800); const text = await run(`return document.querySelector('.sing-keys').textContent`)
    for (const name of ['变调', '消音', '麦克风音高', '录音', '找伴奏', '大小']) assert.ok(text.includes(name), name)
  })
  for (const [what, width, height, mobile] of [['a phone', 390, 844, true], ['a window', 1200, 800, false]])
    await point(`the button to play from a line goes with the lyrics page on ${what}`, async () => {
      await lyrics('scroll', width, height, mobile)
      const on = `return document.getElementById('aim').classList.contains('on')`
      for (const leave of ['toggleLyricsStage()', `setPage('settings')`]) {
        await run(`if (page !== 'lyrics') toggleLyricsStage(); phoneWords = true; render()`); await sleep(300)
        await run(`const b = document.querySelector('.lyr-lines'); b.scrollTop += 200; sightOn()`); await until('the line', on, true)
        await run(leave); await sleep(400); assert.equal(await run(on), false, 'still there after ' + leave)
      }
    })
  await point('the lyrics page shows what is left, or how long the song is', async () => {
    assert.equal((await state()).options.lyric_length, false, 'what is left at first')
    for (const [width, height, mobile] of [[390, 844, true], [1200, 800, false]]) {
      await lyrics('scroll', width, height, mobile); const time = `return document.querySelector('.now-time span:last-child').textContent`
      assert.match(await until('the time', time), /^-\d/)
      const r = await run(`return ${box('.now-time span:last-child')}`)
      for (const type of ['mousePressed', 'mouseReleased']) await call('Input.dispatchMouseEvent', { type, x: r.right - 8, y: r.top + r.height / 2, button: 'left', clickCount: 1 })
      await soon('the length', s => s.options.lyric_length); await until('the length on the page', time, '2:00'); await sleep(1200); assert.equal(await run(time), '2:00', 'it stays')
      await run(`document.querySelector('.now-time span:last-child').click()`); await soon('what is left again', s => !s.options.lyric_length); await until('what is left on the page', `return document.querySelector('.now-time span:last-child').textContent[0]`, '-')
      // With the keyboard as well; the space bar does not pause the song.
      for (const [key, want] of [['Enter', true], [' ', false]]) { await run(`document.querySelector('.now-time span:last-child').focus()`); for (const type of ['keyDown', 'keyUp']) await call('Input.dispatchKeyEvent', { type, key, code: key === ' ' ? 'Space' : key, windowsVirtualKeyCode: key === ' ' ? 32 : 13, text: type === 'keyDown' ? key === ' ' ? ' ' : '\r' : '' }); const s = await soon('the key ' + key, s => s.options.lyric_length === want); assert.ok(s.playback.playing, 'still playing'); await sleep(300) }
    }
  })
  await point('all letters follow the size that is chosen', async () => {
    // By what it is and says, so that one that went away is not taken for another. Clocks run on.
    const sizes = `const all = {}; for (const e of document.querySelectorAll('body *')) { const text = [...e.childNodes].filter(n => n.nodeType === 3).map(n => n.data.trim()).join('').replace(/[\\d:]+/g, '#'); if (e.offsetWidth && text && parseFloat(getComputedStyle(e).fontSize)) { const k = e.tagName + '.' + e.className + ' ' + text; (all[k] = all[k] || []).push(parseFloat(getComputedStyle(e).fontSize)) } } return all`
    for (const [width, height, mobile] of [[390, 844, true], [1200, 800, false]]) for (const where of ['home', 'library', 'settings', 'plugins']) {
      await open(width, height, mobile); await run(`setPage('${where}')`); await sleep(400)
      const usual = await run(sizes), ids = Object.keys(usual); assert.ok(ids.length > 5, where)
      for (const size of [18, 15]) {
        await ok('update-layout', { font_size: size }); await until('the size', `return document.body.style.fontSize`, size + 'px'); const now = await run(sizes)
        const gone = ids.filter(i => now[i]?.length !== usual[i].length), off = ids.filter(i => !gone.includes(i) && !usual[i].every((u, n) => Math.abs(now[i][n] / u - size / 16) <= 0.02))
        assert.deepEqual(gone, [], `${where} at ${size}: gone`)
        assert.deepEqual(off, [], `${where} at ${size}: ${off.length} of ${ids.length} stay, such as ${off.slice(0, 4)}`)
        assert.ok(await run(`return document.documentElement.scrollWidth <= innerWidth`), `${where} at ${size} is too wide`)
        if (size === 18) await shot(`size-${mobile ? 'phone' : 'window'}-${where}`)
      }
      await ok('update-layout', { font_size: 16 }); await until('back', `return document.body.style.fontSize`, '16px'); assert.deepEqual(await run(sizes), usual, 'the usual size is as before')
    }
  })
  await point('no errors in the page', async () => assert.equal(errors.join(' | '), ''))
  assert.deepEqual(failed, [])
  console.log('lyric page ok')
} finally {
  browser?.kill(); child.kill(); await sleep(400)
  await rm(root, { recursive: true, force: true, maxRetries: 5 }).catch(() => {})
}
process.exit()
