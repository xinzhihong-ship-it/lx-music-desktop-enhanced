// The colours of the lyrics page: chosen with sliders or a code where the settings are, seen there at once, and the picture
// behind the window through them. LX_BROWSER names another browser, such as an old one, LX_SHOTS a folder for pictures.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { crc32, deflateSync } from 'node:zlib'

const root = await mkdtemp(join(tmpdir(), 'lx-colours-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins'))
/** A PNG whose colour depends on the place. */
function png(w, h, at) {
  const part = (kind, data) => { const b = Buffer.concat([Buffer.from(kind), data]), n = Buffer.alloc(4), c = Buffer.alloc(4); n.writeUInt32BE(data.length); c.writeUInt32BE(crc32(b)); return Buffer.concat([n, b, c]) }
  const head = Buffer.alloc(13); head.writeUInt32BE(w, 0); head.writeUInt32BE(h, 4); head.set([8, 2], 8)
  const rows = Buffer.alloc((w * 3 + 1) * h)
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) rows.set(at(x, y), y * (w * 3 + 1) + 1 + x * 3)
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), part('IHDR', head), part('IDAT', deflateSync(rows)), part('IEND', Buffer.alloc(0))])
}
await writeFile(join(root, 'white.png'), png(1600, 1000, () => [255, 255, 255]))
await writeFile(join(root, 'stripes.png'), png(1600, 1000, x => x >> 4 & 1 ? [255, 160, 40] : [20, 60, 160]))
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
let browser
try {
  const web = String((await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0]).match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const chrome = [process.env.LX_BROWSER, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p))
  assert.ok(chrome, 'this check needs a browser')
  browser = spawn(chrome, ['--headless', '--disable-gpu', '--no-sandbox', '--use-mock-keychain', '--mute-audio', '--remote-debugging-port=0', '--force-color-profile=srgb', `--user-data-dir=${join(root, 'browser')}`, '--window-size=1200,900', '--no-first-run', 'about:blank'], { windowsHide: true })
  // Old ones write their port only into this file.
  let at; for (let i = 0; i < 150 && !at; i++) { at = await readFile(join(root, 'browser', 'DevToolsActivePort'), 'utf8').then(t => 'http://127.0.0.1:' + t.split('\n')[0].trim(), () => ''); if (!at) await sleep(100) }
  assert.ok(at, 'no browser')
  let tab; for (let i = 0; i < 50 && !tab; i++) { tab = await fetch(at + '/json').then(r => r.json()).then(l => l.find(t => t.type === 'page'), () => null); if (!tab) await sleep(100) }
  const socket = new WebSocket(tab.webSocketDebuggerUrl); await once(socket, 'open')
  let id = 0; const waits = new Map(), errors = []
  socket.onmessage = e => { const m = JSON.parse(e.data); if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text); waits.get(m.id)?.(m) }
  const call = (method, params = {}) => new Promise(r => { waits.set(++id, r); socket.send(JSON.stringify({ id, method, params })) })
  const run = async code => { const r = (await call('Runtime.evaluate', { expression: `(async()=>{${code}})()`, awaitPromise: true, returnByValue: true })).result; assert.ok(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value }
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const send = async (cmd, action) => { const r = await (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, action }) })).json(); assert.equal(r.ok, true, r.error); return r }
  const set = layout => send('layout', { op: 'set', layout })
  const colours = async () => { const l = (await state()).layout; return [l.lyric_back, l.lyric_ink, l.lyric_clear, l.lyric_blur] }
  const until = async (what, test) => { let got; for (let i = 0; i < 60; i++) { if (test(got = await run(what))) return got; await sleep(100) } assert.fail(`${what}: ${JSON.stringify(got)}`) }
  const picture = async () => (await call('Page.captureScreenshot', { format: 'png' })).result.data
  const shot = async name => { if (process.env.LX_SHOTS) { await mkdir(process.env.LX_SHOTS, { recursive: true }); await writeFile(join(process.env.LX_SHOTS, name + '.png'), Buffer.from(await picture(), 'base64')) } }
  /** What is on screen there, in parts of the page. */
  const seen = async (...places) => run(`const i = new Image(); i.src = 'data:image/png;base64,${await picture()}'; await new Promise(r => i.onload = r)
    const c = document.createElement('canvas'); c.width = i.width; c.height = i.height; const g = c.getContext('2d'); g.drawImage(i, 0, 0)
    return ${JSON.stringify(places)}.map(([x, y]) => [...g.getImageData(Math.round(i.width * x), Math.round(i.height * y), 1, 1).data].slice(0, 3))`)
  const near = (a, b, by, what) => assert.ok(a.every((v, i) => Math.abs(v - b[i]) <= by), `${what}: ${a} instead of ${b}`)
  const settings = async () => { await run(`setPage('settings')`); await sleep(200); await run('openLyrics()'); await sleep(300) }
  await call('Page.enable'); await call('Runtime.enable')
  const open = async (width, height, mobile = false) => {
    await call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile })
    await run('window.before = true'); await call('Page.navigate', { url: web })
    await until('return !window.before && typeof snap !== "undefined" && !!snap', v => v)
    await run(`window.openLyrics = () => { const b = [...document.querySelectorAll('.plaza-bar .seg button')].find(b => /'lyrics'/.test(b.getAttribute('onclick'))); b.click() }`)
  }
  await open(1200, 1000)

  // Nothing to turn while the page follows the cover.
  await settings()
  const rows = () => run(`return [...document.querySelectorAll('.stage .s-row')].map(r => (r.querySelector('div > span') || r).textContent.trim()).filter(t => /颜色|色相|饱和|明度|透明|模糊|^背景/.test(t))`)
  assert.deepEqual([await rows(), await run(`return document.querySelectorAll('.lyr-sample, .stage input[type=color]').length`)], [['背景', '文字颜色'], 0])

  // A chosen colour can be turned right there.
  await run(`const s = [...document.querySelectorAll('.stage .s-row')].find(r => r.textContent.startsWith('背景')).querySelector('select'); s.selectedIndex = 1; s.dispatchEvent(new Event('change', { bubbles: true }))`)
  await until(`return document.querySelectorAll('.tone').length`, n => n === 3)
  assert.deepEqual([await rows(), await colours()], [['背景', '颜色代码', '色相', '饱和度', '明度', '背景透明度', '文字颜色', '歌词页的颜色'], ['#26304A', '', 0, 40]])
  assert.equal(await run(`return document.querySelectorAll('[data-tune=lyric_clear]').length`), 0, 'nothing to see through it without a picture')

  // The hue slider shows the hues, in old browsers as well.
  const hues = await run(`const r = document.querySelector('[data-tune=lyric_back][data-part="0"]').getBoundingClientRect(); return [r.left / innerWidth, r.width / innerWidth, (r.top + r.height / 2) / innerHeight]`)
  near((await seen([hues[0] + hues[1] / 3, hues[2]]))[0], [0, 255, 0], 60, 'green at a third of the hues')

  // Held: the example and the code change at once, the player hears of it when it is let go.
  const hold = (part, value) => run(`const el = document.querySelector('[data-tune=lyric_back][data-part="${part}"]'); el.value = ${value}; el.dispatchEvent(new Event('input', { bubbles: true }))
    return [document.querySelector('.tone-code').value, getComputedStyle(document.querySelector('.lyr-sample')).backgroundColor, el.nextElementSibling.textContent, el.isConnected]`)
  const release = part => run(`document.querySelector('[data-tune=lyric_back][data-part="${part}"]').dispatchEvent(new Event('change', { bubbles: true }))`)
  assert.deepEqual(await hold(0, 0), ['#4A2626', 'rgb(74, 38, 38)', '0°', true])
  await run(`await load()`)
  assert.deepEqual([(await colours())[0], await run(`return [document.querySelector('.tone-code').value, getComputedStyle(document.querySelector('.lyr-sample')).backgroundColor]`)], ['#26304A', ['#4A2626', 'rgb(74, 38, 38)']], 'a new state meanwhile takes nothing back')
  await release(0); await sleep(400)
  assert.equal((await colours())[0], '#4A2626')
  // Through a grey and back: the hue is still the one that was chosen.
  await hold(0, 210); await release(0); await sleep(300)
  await hold(1, 0); await release(1); await sleep(300)
  assert.equal((await colours())[0], '#4A4A4A')
  assert.equal(await run(`return document.querySelector('[data-part="0"]').value`), '210')
  await hold(1, 100); await release(1); await sleep(300)
  assert.equal((await colours())[0], '#00254A')

  // The code as people write it.
  const type = async text => { await run(`const el = document.querySelector('[data-code=lyric_back]'); el.value = ${JSON.stringify(text)}; el.dispatchEvent(new Event('change', { bubbles: true }))`); await sleep(400); return (await colours())[0] }
  for (const [text, want] of [['353535', '#353535'], [' #abc ', '#AABBCC'], ['＃f4efe6', '#F4EFE6'], ['red', '#F4EFE6'], ['#12', '#F4EFE6']]) assert.equal(await type(text), want, text)
  assert.equal(await run(`return document.querySelector('.tone-code').value`), '#F4EFE6', 'what is refused does not stay in the field')
  assert.equal(await run(`return getComputedStyle(document.querySelector('.lyr-sample')).color`), 'rgb(27, 27, 31)', 'dark words on a light colour')

  // The picture behind the window.
  await send('appearance', { op: 'new', name: '图片' })
  await send('appearance', { op: 'picture', path: join(root, 'white.png') })
  await send('appearance', { op: 'edit', theme: { dim: 0 } })
  await set({ lyric_back: '#000000', lyric_clear: 0 })
  await open(1200, 1000); await settings()
  assert.deepEqual((await rows()).filter(t => /透明|模糊/.test(t)), ['背景透明度'])
  await run(`setPage('lyrics')`); await sleep(500)
  near((await seen([.97, .6]))[0], [0, 0, 0], 1, 'nothing shows through at 0')
  await set({ lyric_clear: 50 }); await run(`await load()`)
  await until(`return getComputedStyle(document.documentElement).getPropertyValue('--lyr-page')`, v => /blur=40/.test(v)); await sleep(400)
  near((await seen([.97, .6]))[0], [128, 128, 128], 4, 'half of it')
  await until(`return getComputedStyle(document.documentElement).getPropertyValue('--on').trim()`, v => v === '27,27,31')
  await set({ lyric_clear: 0 }); await run(`await load()`); await sleep(200)
  assert.equal(await run(`return getComputedStyle(document.documentElement).getPropertyValue('--on').trim()`), '255,255,255', 'words follow what is seen')

  // Blurred by the player: small, and the stripes are gone.
  await send('appearance', { op: 'picture', path: join(root, 'stripes.png') })
  const theme = (await state()).appearance.active, get = more => fetch(`${web}/api/theme-picture?id=${encodeURIComponent(theme)}${more}`)
  const [sharp, soft] = [Buffer.from(await (await get('')).arrayBuffer()), await get('&blur=100')]
  const small = Buffer.from(await soft.arrayBuffer())
  assert.ok(soft.status === 200 && small.readUInt16BE(0) === 0xffd8 && small.length < 20000 && small.length < sharp.length, `${soft.status} ${small.length} of ${sharp.length}`)
  assert.ok(Buffer.from(await (await get('&blur=101')).arrayBuffer()).equals(sharp), 'only 1 to 100')
  const spread = async () => { const all = await seen(...[...Array(24)].map((_, i) => [.9 + i * .004, .6])); return Math.max(...all.map(c => c[0])) - Math.min(...all.map(c => c[0])) }
  await set({ lyric_back: '#203040', lyric_clear: 60, lyric_blur: 0 }); await run(`await load()`); await sleep(900)
  const clear = await spread(); await shot('page-sharp')
  await set({ lyric_blur: 60 }); await run(`await load()`); await sleep(900)
  const blurred = await spread(); await shot('page-blurred')
  assert.ok(clear > 80 && blurred < 20, `stripes ${clear}, blurred ${blurred}`)
  // The slider of the blur: the picture before stays until the new one is there.
  await settings()
  const veiled = await run(`const el = document.querySelector('[data-tune=lyric_blur]'); el.value = 20; el.dispatchEvent(new Event('input', { bubbles: true })); return getComputedStyle(document.documentElement).getPropertyValue('--lyr-example')`)
  assert.match(veiled, /blur=60/)
  await until(`return getComputedStyle(document.documentElement).getPropertyValue('--lyr-example')`, v => /blur=20/.test(v))
  await run(`document.querySelector('[data-tune=lyric_blur]').dispatchEvent(new Event('change', { bubbles: true }))`); await sleep(300)
  assert.deepEqual(await colours(), ['#203040', '', 60, 20])
  await run(`document.querySelector('.lyr-sample').scrollIntoView({ block: 'center' })`); await shot('settings-desktop')

  // On a phone everything fits.
  await set({ lyric_ink: '#FFD27A' })
  await open(390, 850, true); await settings()
  await run(`document.querySelector('.lyr-sample').scrollIntoView({ block: 'center' })`); await sleep(200)
  assert.deepEqual(await run(`const w = innerWidth; return [...document.querySelectorAll('.stage .s-row *')].filter(el => { const r = el.getBoundingClientRect(); return r.width && (r.right > w + 1 || r.left < -1) }).map(el => el.outerHTML.slice(0, 80))`), [])
  await shot('settings-phone')

  // One step back to how it was.
  await run(`[...document.querySelectorAll('.stage .s-row')].find(r => r.textContent.startsWith('歌词页的颜色')).querySelector('button').click()`); await sleep(500)
  assert.deepEqual([await colours(), await rows()], [['', '', 0, 40], ['背景', '文字颜色']])

  // A theme of one's own takes the colours along.
  await open(1200, 1000)
  const use = id => send('appearance', { op: 'use', id }), edit = theme => send('appearance', { op: 'edit', theme })
  const mine = (await state()).appearance.active, file = async () => (await state()).plugins.find(p => p.manifest.id === mine).manifest.config.lyric
  await set({ lyric_back: '#112233', lyric_blur: 10 })
  await run(`setPage('settings'); await load()`); await sleep(200)
  await run(`[...document.querySelectorAll('.plaza-bar .seg button')].find(b => /'look'|外观/.test(b.getAttribute('onclick') + b.textContent)).click()`); await sleep(300)
  await run(`const r = [...document.querySelectorAll('.stage .s-row')].find(r => r.textContent.includes('自带歌词页颜色')); r.scrollIntoView({ block: 'center' }); (r.querySelector('input') || r.querySelector('button')).click()`); await sleep(500)
  assert.deepEqual(await file(), { lyric_back: '#112233', lyric_ink: '', lyric_clear: 0, lyric_blur: 10 }, 'it begins with what is on screen')
  await shot('theme-switch')
  await set({ lyric_back: '#445566', lyric_ink: '#FFEEDD', lyric_clear: 25 })
  assert.deepEqual([await colours(), (await file()).lyric_back], [['#445566', '#FFEEDD', 25, 10], '#445566'])
  await settings(); assert.ok(await run(`return [...document.querySelectorAll('.stage .s-row')].some(r => r.textContent.startsWith('颜色存在主题里'))`))
  await shot('theme-lyrics')
  await use('theme.apple-dark'); assert.deepEqual(await colours(), ['#112233', '', 0, 10], 'another theme leaves it to the layout')
  await set({ lyric_back: '#665544' })
  await use(mine); assert.deepEqual(await colours(), ['#445566', '#FFEEDD', 25, 10], 'and back')
  // What else is set goes into the layout, without the colours of the theme.
  await set({ row_height: 60, lyric_ink: '' }); assert.deepEqual([await colours(), (await state()).layout.row_height], [['#445566', '', 25, 10], 60])
  const wrong = await (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd: 'layout', action: { op: 'set', layout: { lyric_back: '#000000', lyric_ink: 'red' } } }) })).json()
  assert.deepEqual([wrong.ok, await colours()], [false, ['#445566', '', 25, 10]], 'a mistake changes nothing')
  await send('layout', { op: 'move', part: 'songs', zone: 'hidden' })
  // A copy has them too, and goes its own way.
  await send('appearance', { op: 'new', name: '第二个' }); await set({ lyric_back: '#010203' })
  await use(mine); assert.equal((await colours())[0], '#445566')
  // A browser that follows its own system shows the half it is in.
  await send('appearance', { op: 'follow', on: true })
  for (const half of ['dark', 'light']) {
    await call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: half }] }); await open(1200, 1000)
    // Old ones know nothing of it and stay light.
    const shown = await run(`return systemDark.matches ? 'dark' : 'light'`), want = (await state()).appearance[shown] === mine ? '#445566' : '#665544'
    await until(`return snap.layout.lyric_back`, v => v === want)
  }
  await send('appearance', { op: 'follow', on: false }); await use(mine)
  await edit({ lyric: false }); assert.deepEqual([await file() ?? null, await colours()], [null, ['#665544', '', 0, 10]], 'off: the layout as it was all the time')
  assert.deepEqual(errors, [])
  console.log('lyric colours: sliders, codes, the example, the picture through them, blur')
} finally {
  browser?.kill(); child.kill(); await sleep(400)
  await rm(root, { recursive: true, force: true, maxRetries: 5 }).catch(() => {})
}
