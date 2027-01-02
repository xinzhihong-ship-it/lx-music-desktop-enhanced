// What one does with the hands on the lyrics page, in the player bar and in the lists: the time and the looks of the
// lyrics, playing from the line one scrolled to, long names, songs of this computer that go, come back or are not found.
// LX_BROWSER names another browser, LX_SHOTS a folder for pictures.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, rename, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-hands-')), music = join(root, 'music')
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins')); await mkdir(music)
/** Ten quiet seconds that say what they are. */
function wav(title, artist, album) {
  const part = (kind, data) => { const n = Buffer.alloc(4); n.writeUInt32LE(data.length); return Buffer.concat([Buffer.from(kind), n, data, Buffer.alloc(data.length & 1)]) }
  const sound = Buffer.alloc(16); sound.writeUInt16LE(1, 0); sound.writeUInt16LE(1, 2); sound.writeUInt32LE(8000, 4); sound.writeUInt32LE(16000, 8); sound.writeUInt16LE(2, 12); sound.writeUInt16LE(16, 14)
  const words = [['INAM', title], ['IART', artist], ['IPRD', album]].filter(w => w[1]).map(([k, v]) => part(k, Buffer.from(v + '\0')))
  const all = Buffer.concat([Buffer.from('WAVE'), part('fmt ', sound), part('LIST', Buffer.concat([Buffer.from('INFO'), ...words])), part('data', Buffer.alloc(160000))])
  return part('RIFF', all)
}
const LONG = 'Stem_mix_123_1798722601201052000_18862_0_and_a_good_deal_more'
for (const [file, ...tags] of [['long', LONG, '甲', ''], ['a', '夜曲', '乙', ''], ['b', '晴天', '乙', ''], ['c', '搬走的歌', '丙', ''], ['d', '一起搬走的', '丙', '']]) await writeFile(join(music, file + '.wav'), wav(...tags))
await writeFile(join(music, 'long.lrc'), Array.from({ length: 20 }, (_, i) => `[00:0${Math.floor(i / 2)}.${i % 2 ? 50 : '00'}]第 ${i} 句唱到这里`).join('\n'))

const start = async () => {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
  return [child, String((await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0]).match(/http:\/\/127\.0\.0\.1:\d+/)[0]]
}
let [child, web] = await start(), browser
try {
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const ask = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const ok = async (cmd, args) => { const r = await ask(cmd, args); assert.equal(r.ok, true, `${cmd}: ${r.error}`); return r }
  const soon = async (what, test) => { let s; for (let i = 0; i < 80; i++) { if (test(s = await state())) return s; await sleep(100) } assert.fail(`${what}: ${s.active_playlist_id} ${s.tracks.map(t => t.title)} ${s.status_message}`) }
  const lists = (op, args = {}) => ask('lists', { action: { op, ...args } })
  const count = (s, id) => s.playlists.find(l => l.id === id).count
  await ok('activate-plugin', { plugin_id: 'language.zh-cn' })

  // Added songs are songs of this computer, and in no list. What is on the screen is that list, not a page of its own.
  let r = await ok('import-local-paths', { paths: [music] })
  assert.equal(r.message, '已添加 5 首本地歌曲')
  let s = await soon('the songs', s => s.active_playlist_id === 'local:all' && s.tracks.length === 5)
  assert.deepEqual([s.active_playlist_title, count(s, 'native:default')], ['本地音乐', 0])
  assert.equal((await ok('import-local-paths', { paths: [music] })).message, '这些歌已经在本地音乐里了')
  const of = name => s.tracks.find(t => t.title === name).id

  // Out of the songs of this computer is out of every list, and that is said first. The file stays.
  assert.equal((await lists('ask-remove', { track_ids: [of('夜曲')] })).message, 'ok', 'in no list: nothing to ask')
  await lists('put', { list_id: 'native:default', track_id: of('夜曲'), on: true }); await lists('put', { list_id: 'native:favorites', track_id: of('夜曲'), on: true })
  const asks = (await lists('ask-remove', { track_ids: [of('夜曲'), of('晴天')] })).message
  assert.match(asks, /我喜欢/); assert.match(asks, /试听列表/); assert.match(asks, /设备里的文件会保留。$/)
  const before = s.tracks.map(t => t.id), gone = of('夜曲')
  const mcp = async args => JSON.parse(JSON.stringify(await (await fetch(web + '/mcp', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_lists', arguments: args } }) })).json()))
  assert.match(JSON.stringify(await mcp({ op: 'remove', track_ids: [gone] })), /user_agreed/, 'an assistant has to ask too')
  assert.equal((await state()).tracks.length, 5)
  const preview = JSON.parse((await mcp({ op: 'ask-remove', list_id: 'local:all', track_ids: [gone] })).result.content[0].text)
  assert.match(preview.message, /试听列表/)
  assert.ok(preview.confirmation)
  const removed = await mcp({ op: 'remove', who: preview.who, list_id: 'local:all', track_ids: [gone], confirmation: preview.confirmation, user_agreed: true })
  assert.ok(!removed.result.isError, removed.result.content[0].text.slice(0, 150))
  s = await soon('removed', s => s.tracks.length === 4)
  assert.deepEqual([count(s, 'native:default'), count(s, 'native:favorites'), existsSync(join(music, 'a.wav'))], [0, 0, true])
  assert.match(s.jobs[0].title, /已从本地音乐移除「夜曲」/)
  await ok('lists', { action: { op: 'undo', operation_id: s.jobs.find(j => j.state === 'undo').id } })
  s = await soon('back', s => s.tracks.length === 5)
  assert.deepEqual([s.tracks.map(t => t.id), count(s, 'native:default'), count(s, 'native:favorites'), s.jobs.length], [before, 1, 1, 0], 'where they were')
  // Out of one list only: at once, and it can be undone as well.
  await ok('open-playlist', { playlist_id: 'native:default' }); await lists('remove', { track_ids: [gone] })
  s = await soon('out of the list', s => count(s, 'native:default') === 0); assert.equal(count(s, 'native:favorites'), 1)
  await ok('lists', { action: { op: 'undo', operation_id: s.jobs.find(j => j.state === 'undo').id } }); s = await soon('back in the list', s => count(s, 'native:default') === 1)

  // A file that is gone: the song that was chosen stays and says why, also when failed songs are skipped.
  await ok('set-auto-skip-on-error', { enabled: true })
  const moved = join(root, 'moved'); await mkdir(moved)
  for (const f of ['c', 'd']) await rename(join(music, f + '.wav'), join(moved, f + '.wav'))
  await ok('open-playlist', { playlist_id: 'local:all' }); s = await soon('all of them', s => s.active_playlist_id === 'local:all' && s.tracks.length === 5)
  await ask('play-track', { track_id: of('搬走的歌') })
  s = await soon('the reason', s => s.jobs.some(j => j.detail.includes('找不到文件')))
  assert.deepEqual([s.playback.current_track.title, s.playback.playing], ['搬走的歌', false])
  assert.doesNotMatch(JSON.stringify(s.jobs), /os error|No such file|cannot find/i)
  s = await soon('marked', s => s.tracks.filter(t => t.missing).length === 2)
  // Shown where one of them is, the other is found too.
  assert.match((await lists('relocate', { track_id: of('搬走的歌'), path: moved })).message, /另外找到了 1 首/)
  s = await soon('found', s => !s.tracks.some(t => t.missing) && !s.jobs.length); assert.equal(s.tracks.length, 5)
  // Next is a manual choice. Only an actual end of the previous file can start an automatic skip.
  for (const f of ['c', 'd']) await rename(join(moved, f + '.wav'), join(music, f + '.wav'))
  await ok('open-playlist', { playlist_id: 'local:all' }); s = await soon('marked again', s => s.tracks.filter(t => t.missing).length === 2)
  const gap = s.tracks.findIndex(t => t.missing); await ok('set-playback-mode', { index: 1 })
  await ok('play-track', { track_id: s.tracks[(gap + 4) % 5].id }); await soon('plays', s => s.playback.playing); await ok('next-track')
  await soon('manual next stays', s => !s.playback.playing && s.playback.current_track?.id === s.tracks[gap].id && s.jobs.some(j => j.id === 'trouble-file'))
  await ok('play-track', { track_id: s.tracks[(gap + 4) % 5].id })
  await soon('playing before gap', s => s.playback.playing)
  await ok('seek-ms', { position_ms: 9400 })
  await soon('passed over', s => s.playback.playing && !s.tracks.find(t => t.id === s.playback.current_track.id)?.missing && s.playback.current_track.id !== s.tracks[(gap + 4) % 5].id)
  await lists('relocate', { track_id: of2('搬走的歌'), path: music })
  function of2(name) { return s.tracks.find(t => t.title === name).id }
  console.log('removing, undoing, files that are gone ok')

  const chrome = [process.env.LX_BROWSER, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p))
  assert.ok(chrome, 'this check needs a browser')
  browser = spawn(chrome, ['--headless', '--disable-gpu', '--no-sandbox', '--use-mock-keychain', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${join(root, 'browser')}`, '--window-size=1200,900', '--no-first-run', 'about:blank'], { windowsHide: true })
  // Old ones write their port only into this file.
  let at; for (let i = 0; i < 150 && !at; i++) { at = await readFile(join(root, 'browser', 'DevToolsActivePort'), 'utf8').then(t => 'http://127.0.0.1:' + t.split('\n')[0].trim(), () => ''); if (!at) await sleep(100) }
  assert.ok(at, 'no browser')
  let tab; for (let i = 0; i < 50 && !tab; i++) { tab = await fetch(at + '/json').then(r => r.json()).then(l => l.find(t => t.type === 'page'), () => null); if (!tab) await sleep(100) }
  const socket = new WebSocket(tab.webSocketDebuggerUrl); await once(socket, 'open')
  let id = 0; const waits = new Map(), errors = []
  socket.onmessage = e => { const m = JSON.parse(e.data); if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text); waits.get(m.id)?.(m) }
  const call = (method, params = {}) => new Promise(r => { waits.set(++id, r); socket.send(JSON.stringify({ id, method, params })) })
  const run = async code => { const r = (await call('Runtime.evaluate', { expression: `(async()=>{${code}})()`, awaitPromise: true, returnByValue: true })).result; assert.ok(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value }
  const until = async (what, code, want) => { let got; for (let i = 0; i < 60; i++) { got = await run(code); if (want === undefined ? got : JSON.stringify(got) === JSON.stringify(want)) return got; await sleep(100) } assert.fail(`${what}: ${JSON.stringify(got)}`) }
  const shot = async name => { if (process.env.LX_SHOTS) { await mkdir(process.env.LX_SHOTS, { recursive: true }); await writeFile(join(process.env.LX_SHOTS, name + '.png'), Buffer.from((await call('Page.captureScreenshot', { format: 'png' })).result.data, 'base64')) } }
  await call('Page.enable'); await call('Runtime.enable'); await call('Emulation.setFocusEmulationEnabled', { enabled: true })
  const open = async (width, height, mobile = false) => {
    await call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile, fitWindow: false })
    await run('window.before = true'); await call('Page.navigate', { url: web })
    await until('the page', 'return !window.before && typeof snap !== "undefined" && !!snap')
  }
  /** The mouse, as many times in a row as said. */
  const click = async (find, times = 1) => {
    const p = await run(`const e = ${find}; if (!e) return null; e.scrollIntoView({ block: 'nearest' }); const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2].map(Math.round)`) // whole numbers: browsers of 2017 refuse others
    assert.ok(p, 'nothing to click: ' + find)
    await call('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p[0], y: p[1] })
    for (let n = 1; n <= times; n++) for (const type of ['mousePressed', 'mouseReleased']) await call('Input.dispatchMouseEvent', { type, x: p[0], y: p[1], button: 'left', clickCount: n })
  }
  const type = async text => { for (const c of text) { await call('Input.dispatchKeyEvent', { type: 'char', text: c }); await sleep(30) } }
  const escape = async () => { for (const type of ['keyDown', 'keyUp']) await call('Input.dispatchKeyEvent', { type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 }) }
  const $ = q => `document.querySelector(${JSON.stringify(q)})`
  const text = q => run(`return ${$(q)}.innerText.trim()`)
  const key = async k => { for (const type of ['keyDown', 'keyUp']) await call('Input.dispatchKeyEvent', { type, key: k, code: k }) }
  s = await state(); await ok('play-track', { track_id: of2(LONG) }); await soon('plays', s => s.playback.playing && s.lyrics_lines.length === 20)
  await ok('toggle-play'); await ok('seek-ms', { position_ms: 3000 })

  // On every screen the long name has two lines at most, and lies neither over the lyrics nor beyond the edge.
  for (const [name, w, h, mobile, query] of [['desktop', 1280, 800, false, ''], ['wide', 1600, 900, false, ''], ['narrow', 900, 700, false, ''], ['tablet', 1024, 768, true, ''], ['phone', 390, 844, true, ''], ['small phone', 320, 568, true, ''], ['phone on its side', 844, 390, true, ''], ['car', 1280, 720, true, '?car=1']]) {
    await call('Emulation.setTouchEmulationEnabled', { enabled: mobile }); await open(w, h, mobile)
    if (query) { await run('window.before = true'); await call('Page.navigate', { url: web + '/' + query }); await until('the page', 'return !window.before && typeof snap !== "undefined" && !!snap') }
    await run(`page !== 'lyrics' && toggleLyricsStage()`); await sleep(450); await shot('page-' + name)
    const v = await run(`const e = ${$('.lyr-song strong')}, t = e.getBoundingClientRect(), l = ${$('.lyr-lines')}, b = l && l.offsetWidth ? l.getBoundingClientRect() : null, c = getComputedStyle(e)
      return { right: t.right, left: t.left, rows: Math.round(t.height / parseFloat(c.lineHeight)), clear: !b || getComputedStyle(l).visibility === 'hidden' || t.right <= b.left + 1 || t.bottom <= b.top + 1, wide: document.documentElement.scrollWidth, inner: Math.max(innerWidth, document.documentElement.clientWidth), top: [...document.querySelectorAll('.lyr-top > :not(span)')].map(e => e.getAttribute('aria-label') || e.innerText) }`)
    assert.ok(v.left >= 0 && v.right <= w + 1 && v.rows <= 2 && v.clear && v.wide <= v.inner + 1, name + ' ' + JSON.stringify(v))
    assert.deepEqual(v.top.slice(0, 4), ['收起', '时间', '歌词样式', '更多'], name)
    if (name === 'phone' || name === 'small phone') {
      assert.equal(await run('return phoneWords'), false)
      await click($('.lyr-looks'))
      await until('Aa temporary preview', "return !phoneWords && !!document.querySelector('.lyr.words.preview .lyr-lines') && !document.getElementById('pop').hidden")
      await sleep(200)
      await shot('preview-' + name)
      await escape()
      await until('return to the cover', "return !phoneWords && !!document.querySelector('.lyr:not(.words)') && document.getElementById('pop').hidden")
    }
    if (['desktop', 'small phone', 'phone on its side', 'car'].includes(name)) {
      // Measure the actual close and remove buttons with the long song in the queue, including a short car screen.
      if (name === 'car') await call('Emulation.setDeviceMetricsOverride', { width: 640, height: 320, deviceScaleFactor: 1, mobile: true })
      await run('showQueue(true)')
      const row = '.q-row.cur[data-place]'
      const [x, y] = await until('the playing row', `const row = ${$(row)}; if (!row) return null
        row.parentElement.scrollTop = row.offsetTop
        const r = row.getBoundingClientRect(); return [Math.round(r.left + r.width / 2), Math.round(r.top + r.height / 2)]`)
      if (!mobile) await call('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y })
      const size = name === 'car' ? 56 : mobile ? 44 : 34
      const buttons = await run(`const row = ${$(row)}, list = row.parentElement
        const measure = b => {
          const r = b.getBoundingClientRect(), title = b.parentElement.querySelector('.p-main').getBoundingClientRect()
          const top = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)
          return [r.width, r.height, title.width > 0 && title.right <= r.left, r.right <= innerWidth && r.bottom <= innerHeight && b.contains(top)]
        }
        const close = measure(${$('.q-head .icon-mini')}), remove = measure(row.querySelector('.icon-mini'))
        const height = row.offsetHeight
        list.classList.add('moving'); const stable = row.offsetHeight === height; list.classList.remove('moving')
        return [close, remove, stable, list.scrollWidth <= list.clientWidth]`)
      const target = [size, size, true, true]
      assert.deepEqual(buttons, [target, target, true, true], name + ' queue ' + JSON.stringify(buttons))
      console.log(name, 'queue close and remove sizes, hit testing, drag and overflow', JSON.stringify(buttons))
      await shot('queue-' + name.replaceAll(' ', '-'))
      await click($('.q-head .icon-mini'))
      await until('the queue closes', 'return !queueBox.open')
    }
  }
  await call('Emulation.setTouchEmulationEnabled', { enabled: false })

  // The panels lie beside what they change, and Escape closes them before the page.
  await run('sessionStorage.clear(); localStorage.clear()'); await open(1280, 800); assert.ok(await run('return !compact()'), 'a desktop again'); await run(`page !== 'lyrics' && toggleLyricsStage()`); await sleep(400)
  const panel = name => `[...document.querySelectorAll('#pop button, #pop label')].find(b => b.innerText.trim() === ${JSON.stringify(name)})`
  await click($('.lyr-time')); await click(panel('+0.5')); await until('the time', `return ${$('.lyr-time')}.innerText.trim()`, '+0.5s')
  assert.equal((await state()).playback.lyric_offset_ms, 500); await click(panel('复原')); await until('as it was', `return ${$('.lyr-time')}.innerText.trim()`, '时间')
  await escape(); await until('only the panel', `return [document.getElementById('pop').hidden, page]`, [true, 'lyrics'])
  await click($('.lyr-looks'))
  for (const [name, side] of [['居中', 'center'], ['靠右', 'right'], ['靠左', 'left']]) { await click(panel(name)); await until(name, `return getComputedStyle(${$('.lyr-lines')}).textAlign.replace('start', 'left')`, side) }
  await escape(); await until('closed', `return document.getElementById('pop').hidden`)

  // A paused song starts from the lyric clicked with the mouse.
  await click("document.querySelectorAll('.lyr-line')[8]")
  await soon('the lyric resumes the song', s => s.playback.playing && s.playback.position_ms >= 3900 && s.playback.position_ms < 5600)
  await ok('toggle-play'); await ok('seek-ms', { position_ms: 3000 })
  await until('paused near three seconds', 'return !snap.playback.playing && Math.abs(snap.playback.position_ms - 3000) < 500')
  await sleep(450)
  // The cover starts and stops. Scrolled, the line in the middle says where one is and plays from there.
  await click($('.lyr-art')); await soon('the cover starts', s => s.playback.playing); await click($('.lyr-art')); await soon('and stops', s => !s.playback.playing); assert.equal(await run('return page'), 'lyrics')
  // Pressed while the page changes under it, it still counts: here another device starts the song in between.
  const art = await run(`const r = ${$('.lyr-art')}.getBoundingClientRect(); return [r.left + 40, r.top + 40].map(Math.round)`), mouse = type => call('Input.dispatchMouseEvent', { type, x: art[0], y: art[1], button: 'left', clickCount: 1 })
  await mouse('mousePressed'); await ok('toggle-play'); await until('the page heard of it', 'return snap.playback.playing'); await sleep(300); await mouse('mouseReleased')
  await soon('the press counts', s => !s.playback.playing); await until('and what waited is drawn', `return ${$('.lyr-art')}.title`, '播放')
  const box = await run(`const r = ${$('.lyr-lines')}.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2].map(Math.round)`)
  // Browsers of 2017 take no wheel from outside, there the page is told.
  const wheel = async by => { await call('Input.dispatchMouseEvent', { type: 'mouseWheel', x: box[0], y: box[1], deltaX: 0, deltaY: by }); await sleep(200); await run(`if (!document.getElementById('aim').classList.contains('on')) { const l = ${$('.lyr-lines')}; l.dispatchEvent(new WheelEvent('wheel', { deltaY: ${by}, bubbles: true })); l.scrollTop += ${by} }`) }
  await wheel(260)
  await until('where one is', `return document.getElementById('aim').classList.contains('on')`); await sleep(300); await shot('aim')
  const free = async () => run(`const w = document.createRange(); w.selectNodeContents(document.querySelectorAll('.lyr-line')[sight.line]); const a = w.getBoundingClientRect(), b = ${$('#aim span')}.getBoundingClientRect(); return b.right <= a.left + 1 || b.left >= a.right - 1`)
  assert.ok(await free(), 'the time does not lie on the words')
  const line = await run('return snap.lyrics_lines[sight.line].time_ms'); assert.ok(line > 3000)
  await click($('#aim button')); await soon('plays from there', s => s.playback.playing && s.playback.position_ms >= line && s.playback.position_ms < line + 2500)
  assert.equal(await run(`return document.getElementById('aim').classList.contains('on')`), false)
  await ok('toggle-play'); await ok('seek-ms', { position_ms: 2000 }); await sleep(600)
  // Left alone it goes after four seconds.
  await wheel(200); await until('again', `return document.getElementById('aim').classList.contains('on')`)
  // Nothing is written while nothing changes: that would be drawn for every picture.
  await sleep(700); await run(`window.changed = 0; new MutationObserver(l => changed += l.length).observe(document.querySelector('.lyr'), { childList: true, subtree: true, attributes: true, characterData: true })`); await sleep(1500)
  const changed = await run('return changed'); assert.ok(changed < 12, changed + ' changes of a page that stands still')
  await sleep(2600); assert.equal(await run(`return document.getElementById('aim').classList.contains('on')`), false)

  // The bar: one press, the next way to go on. What is not needed every day is in one panel.
  await escape(); await until('the page before', `return page !== 'lyrics'`)
  await sleep(400); const mode = (await state()).playback.active_mode_idx; await click($('[data-part=mode] button')); await soon('the next way', s => s.playback.active_mode_idx === (mode + 1) % 5)
  await click($('[data-pop=bar]')); await until('the panel', `return document.getElementById('pop').innerText.includes('播放速度')`); const more = await text('#pop'); for (const word of ['播放速度', '定时停止', '音效', '桌面歌词'].slice(0, 3)) assert.ok(more.includes(word), word)
  await click(panel('1.5x')); await soon('faster', s => s.playback.speed_percent === 150); await ok('set-speed', { speed_percent: 100 }); await escape()

  // In the list: asked first, gone, back with one press.
  await run(`goTo('local')`); await until('the songs', `return document.querySelectorAll('#stage .track-row').length`, 5)
  await run(`songMenu([snap.tracks.find(t => t.title === '夜曲').id])`); const gets = await until('the menu', `const m = document.querySelector('.menu'); return m && m.innerText`)
  assert.match(gets, /从本地音乐移除/); await click(`[...document.querySelectorAll('.menu button')].find(b => b.innerText.includes('从本地音乐移除'))`)
  await until('the question', `const d = document.querySelector('dialog[open]'); return !!d && /试听列表/.test(d.innerText)`); await shot('question')
  await click(`[...document.querySelectorAll('dialog[open] button')].pop()`); await until('gone', `return document.querySelectorAll('#stage .track-row').length`, 4)
  await until('the card', `return document.getElementById('jobs').innerText.includes('撤销')`); await shot('undo')
  await click(`[...document.querySelectorAll('#jobs button')].find(b => b.innerText.includes('撤销'))`); await until('back', `return document.querySelectorAll('#stage .track-row').length`, 5)

  // The sidebar has few entries in groups; charts and the playlists of the platforms share one.
  await run(`setPage('home')`); await sleep(300)
  const side = await run(`return document.querySelector('#customSidebarNav').innerText.split('\\n').map(t => t.trim()).filter(Boolean)`)
  assert.deepEqual(side, ['主页', '发现', '我的音乐', '我的曲库', '本地音乐', '平台音乐', '下载管理'])
  await click($('[data-nav=discover]')); await until('charts', `return page`, 'charts')
  await click(`[...document.querySelectorAll('#stage .seg button')].find(b => b.textContent.trim() === '歌单广场')`); await until('playlists', `return page`, 'songlist')
  assert.equal(await run(`return document.querySelector('[data-nav=discover]').classList.contains('active')`), true)
  await run(`setPage('home')`); await click($('[data-nav=discover]')); await until('where one was', `return page`, 'songlist')
  await click($('#navTools')); const tools = await until('the tools', `const m = document.querySelector('.menu'); return m && m.innerText`)
  for (const word of ['音效', '听歌识曲', '设备同步', '音源']) assert.ok(tools.includes(word), word)
  await escape()
  // The menu of a song begins with few things, the rest is behind one line. A row has what is used most.
  await run(`goTo('local')`); await until('the songs', `return document.querySelectorAll('#stage .track-row').length`, 5)
  await run(`songMenu([snap.tracks.find(t => t.title === '夜曲').id])`)
  const first = await until('the menu', `const m = document.querySelector('.menu'); return m && [...m.querySelectorAll('button[data-at]')].filter(b => b.offsetWidth).map(b => b.innerText.trim())`)
  assert.ok(first.length <= 8, first.join()); assert.deepEqual(first.slice(0, 2), ['播放', '下一首播放']); assert.ok(first.some(w => w.startsWith('更多')), first.join()); await escape()
  // Settings: what few people need waits behind one line, and everything is found by its name or another word for it.
  await run(`settingsTab = 'play'; setPage('settings')`); const shown = name => `return [...document.querySelectorAll('#stage .s-row')].some(r => r.offsetWidth && r.querySelector('span').textContent.trim() === '${name}')`
  await until('the settings', shown('优先音质')); assert.equal(await run(shown('重试次数')), false)
  await click($('.s-more')); await until('the rest', shown('重试次数')); await click($('.s-more')); await until('away again', shown('重试次数'), false)
  const find = async words => { await click($('#stage .find-box input')); await run(`const f = ${$('#stage .find-box input')}; f.value = '${words}'; f.dispatchEvent(new Event('input', { bubbles: true }))`) }
  await find('重试'); await until('found', shown('重试次数')); await shot('settings-found')
  await find('歌词 大小'); await until('by another word', shown('歌词页字号')); assert.equal(await run(shown('重试次数')), false)
  assert.equal(await run(`return document.activeElement.matches('#stage .find-box input')`), true, 'one goes on typing')
  await find('zzzz'); await until('says so', `return ${$('#stage')}.innerText.includes('没有找到')`)
  await run(`setPage('home'); setPage('settings')`); await until('all again', shown('优先音质'))

  // On a phone a finger that stays chooses songs; the tabs at the bottom lead everywhere.
  await call('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: true }); await call('Emulation.setTouchEmulationEnabled', { enabled: true })
  await run(`goTo('local')`); await until('the songs', `return document.querySelectorAll('#stage .track-row').length`, 5); await sleep(500)
  const playing = (await state()).playback.current_track?.id, rows = await run(`return [...document.querySelectorAll('#stage .track-row')].slice(0, 2).map(r => { const b = r.getBoundingClientRect(); return [Math.round(b.left + 120), Math.round(b.top + b.height / 2)] })`)
  // Browsers of 2017 take no fingers from outside, so the page gets them from within.
  const old = +(await run('return navigator.userAgent')).match(/Chrom\w+\/(\d+)/)[1] < 70
  const finger = (type, x, y) => run(`const el = window.under = ${type === 'touchstart' ? `document.elementFromPoint(${x}, ${y})` : 'window.under'}, t = new Touch({ identifier: 1, target: el, clientX: ${x}, clientY: ${y} }), on = ${type === 'touchstart'} ? [t] : []; el.dispatchEvent(new TouchEvent('${type}', { bubbles: true, cancelable: true, touches: on, targetTouches: on, changedTouches: [t] })); if ('${type}' === 'touchend') el.click()`)
  const touch = async ([x, y], ms) => {
    if (old) await finger('touchstart', x, y); else await call('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] })
    await sleep(ms)
    if (old) await finger('touchend', x, y); else await call('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] })
    await sleep(500)
  }
  await touch(rows[0], 700); await until('one is chosen', `return chosen().length`, 1); assert.equal(await run(`return !!document.querySelector('.menu')`), false); await shot('held')
  await touch(rows[1], 60); await until('two are', `return chosen().length`, 2); assert.equal((await state()).playback.current_track?.id, playing, 'nothing was played by it')
  await run('unpick()')
  for (const wide of [[390, 844], [844, 390], [820, 1180], [1180, 820]]) {
    await call('Emulation.setDeviceMetricsOverride', { width: wide[0], height: wide[1], deviceScaleFactor: 1, mobile: true })
    for (const p of ['home', 'charts', 'shelf', 'library', 'search', 'settings', 'effects', 'downloads', 'lyrics']) {
      await run(`setPage('${p}')`); await sleep(120)
      const out = await run(`const w = innerWidth; return [document.documentElement.scrollWidth - w, ...[...document.querySelectorAll('.page-h1 button, .page-h1 input, .lyr-top button, .lyr button, .s-row button')].filter(e => e.offsetWidth && !e.closest('[hidden], .lyr-lines')).map(e => e.getBoundingClientRect()).filter(r => r.right > w + 1 || r.left < -1).map(r => Math.round(r.right))]`)
      assert.ok(out[0] <= 0 && out.length === 1, `${p} at ${wide}: ${out}`)
    }
    await run(`setPage('home')`)
  }
  await call('Emulation.setTouchEmulationEnabled', { enabled: false }); await call('Emulation.clearDeviceMetricsOverride'); await sleep(300)

  // Every device looks at its own list. What plays is the same for all.
  const phone = async (path, body) => (await fetch(`${web}${path}?who=phone1`, body && { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
  await run(`goTo('local')`); await until('the songs', `return document.querySelectorAll('#stage .track-row').length`, 5)
  assert.equal((await phone('/api/command', { cmd: 'open-playlist', playlist_id: 'native:favorites' })).ok, true)
  await sleep(1500); const there = await phone('/api/snapshot')
  assert.deepEqual([there.active_playlist_id, await run('return snap.active_playlist_id'), await run(`return document.querySelectorAll('#stage .track-row').length`)], ['native:favorites', 'local:all', 5])
  assert.equal((await phone('/api/command', { cmd: 'filter-current-playlist', keyword: '夜' })).ok, true); await sleep(1200)
  assert.deepEqual([await run('return snap.playlist_filter'), (await phone('/api/snapshot')).playlist_filter], ['', '夜'])
  await phone('/api/command', { cmd: 'play-track', track_id: there.tracks[0].id }); const heard = there.tracks[0].title
  await until('plays on both', `return snap.playback.current_track.title`, heard); assert.equal(await run('return snap.active_playlist_id'), 'local:all')
  // Hold the real browser dialog open while another screen changes membership.
  const other = async (cmd, args) => {
    const response = await phone('/api/command', { cmd, ...args })
    assert.equal(response.ok, true, response.error)
    return response.snapshot
  }
  if (await run('return snap.playback.playing')) await other('toggle-play')
  await until('paused for local confirmation', 'return !snap.playback.playing && !snap.playback.loading')
  const target = await run('return snap.tracks.find(t => t.id !== snap.playback.current_track.id && !t.missing).id')
  const mix = async name => (await other('create-playlist', { name })).playlists.find(l => l.name === name).id
  const firstMix = await mix('确认前'), laterMix = await mix('确认后新增')
  await other('open-playlist', { playlist_id: 'local:all' })
  await other('filter-current-playlist', { keyword: '' })
  const include = list_id => other('lists', { action: { op: 'add', list_id, track_ids: [target] } })
  await include(firstMix)
  const question = async () => {
    await run('window.testRemoval = removeTracks([' + JSON.stringify(target) + '])')
    return until('local confirmation', "return document.querySelector('dialog.ask[open] .ask-note')?.innerText")
  }
  const agree = async () => {
    await click($('dialog.ask[open] button[value=go]'))
    await until('accepted', "return !document.querySelector('dialog.ask[open]')")
    await run('await window.testRemoval')
  }
  const beforeEdit = await question()
  assert.ok(beforeEdit.includes('确认前') && !beforeEdit.includes('确认后新增'))
  assert.match(beforeEdit, /设备里的文件会保留。/)
  await include(laterMix)
  await agree()
  const remaining = async () => {
    const s = await phone('/api/snapshot')
    return [s.tracks.some(t => t.id === target), count(s, firstMix), count(s, laterMix)]
  }
  assert.deepEqual(await remaining(), [true, 1, 1])
  assert.match(await question(), /确认后新增/)
  await shot('local-confirm-again')
  await agree()
  assert.deepEqual(await remaining(), [false, 0, 0])
  await run("await sendCmd({cmd:'lists',action:{op:'undo',operation_id:snap.jobs.find(j => j.state === 'undo').id}})")
  assert.deepEqual(await remaining(), [true, 1, 1])
  assert.ok(existsSync(target.slice('path:'.length)))
  console.log('browser dialog stale confirmation rejected, renewed confirmation and undo ok')

  // The missing title itself is red. Dimming its wrapper would also fade the recovery buttons.
  const path = target.slice('path:'.length), away = join(root, 'away.wav')
  await rename(path, away)
  await run("await openPlaylist('local:all')")
  const missingRow = '#stage .track-row.gone'
  await until('missing song', `return ${$(missingRow)}?.dataset.song`, target)
  const [ink, opacity, actions] = await run(`const row=${$(missingRow)}, title=row.querySelector('.t-name span')
    let alpha=1; for(let el=title;el!==row.parentElement;el=el.parentElement)alpha*=Number(getComputedStyle(el).opacity)
    return [getComputedStyle(title).color,alpha,row.querySelectorAll('.link-btn').length]`)
  const [red, green, blue] = ink.match(/\d+/g).map(Number)
  assert.ok(red > green && red > blue, ink)
  assert.deepEqual([opacity, actions], [1, 2])
  await shot('missing')
  await rename(away, path)
  await run("await openPlaylist('local:all')")
  await until('file returned', `return !${$(missingRow)} && document.querySelectorAll('#stage .track-row').length===5`)
  console.log('missing title and recovery', ink, opacity, actions)
  assert.deepEqual(errors, [])
  console.log('lyrics page, bar, lists, sidebar, settings and devices ok')
} finally {
  browser?.kill(); child.kill(); await sleep(500); await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
}
