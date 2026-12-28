// verify_film.mjs : real episodes in the page of the player. Works on Windows, Mac, Linux, Android and Docker.
//   node verify_film.mjs --exe <lx-harness> --browser <chrome>            starts both (or --web <address> for a player that runs)
//   node verify_film.mjs --cdp <port> [--web <address>]                   a page that is open already, e.g. the web view of Android by adb forward
//   --part a|b   a: the series, next by itself, pause, full screen, music.  b: H.265, quality, error, late address
//   --engine web|native  what is expected   --shots <prefix for pictures>   --size 1280x800
import { spawn } from 'node:child_process'; import { cpSync, mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'; import { tmpdir } from 'node:os'; import { dirname, join } from 'node:path'; import { fileURLToPath } from 'node:url'; import { setTimeout as sleep } from 'node:timers/promises'
const here = dirname(fileURLToPath(import.meta.url)), arg = (n, d) => { const i = process.argv.indexOf('--' + n); return i < 0 ? d : process.argv[i + 1] }
const id = 'user.integration.film-test', part = arg('part', 'a'), want = arg('engine', 'web'), shots = arg('shots', ''), root = mkdtempSync(join(tmpdir(), 'lx-film-'))
let web = arg('web', ''), app, br, port = arg('cdp', ''), bad = []
if (!web && !arg('exe', process.env.LX_TEST_EXE) || !port && !arg('browser', process.env.LX_TEST_BROWSER)) { console.log('skipped: needs --exe and --browser, and the internet'); process.exit(0) }
const t0 = Date.now(), note = (...a) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(6), ...a), check = (n, ok, ...m) => { note(ok ? 'ok ' : 'BAD', n, ...m.map(x => typeof x === 'object' ? JSON.stringify(x) : x)); if (!ok) bad.push(n) }
const post = async (u, b) => (await fetch(web + u, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(b) })).json(), get = async () => (await fetch(web + '/api/snapshot')).json(), cmd = (c, a = {}) => post('/api/command', { cmd: c, ...a })
const until = async (f, s, every = 100) => { const end = Date.now() + s * 1000; let r; do { r = await f(); if (r) return r; await sleep(every) } while (Date.now() < end); return r }
try {
  if (!web) {
    mkdirSync(join(root, 'plugins')); cpSync(join(here, 'tests/film'), join(root, 'plugins/scripts'), { recursive: true })
    app = spawn(arg('exe', process.env.LX_TEST_EXE), ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
    let t = ''; app.stdout.on('data', d => t += d); app.stderr.on('data', d => t += d); web = await until(() => t.match(/http:\/\/127\.0\.0\.1:\d+/)?.[0], 20); if (!web) throw Error(t)
  }
  if (!await until(async () => (await get()).plugins.some(p => p.manifest.id === id), 8)) throw Error('the test plugin is not there')
  if (!(await get()).scripts.some(s => s.id === id)) await cmd('toggle-plugin', { plugin_id: id })
  await until(async () => (await get()).scripts.some(s => s.id === id && s.state === 'running'), 10)
  if (!port) {
    const [w, h] = arg('size', '1280x800').split('x')
    br = spawn(arg('browser', process.env.LX_TEST_BROWSER), ['--headless=new', '--use-mock-keychain', '--remote-debugging-port=0', '--user-data-dir=' + join(root, 'b'), '--no-first-run', '--mute-audio', '--autoplay-policy=no-user-gesture-required', `--window-size=${w},${h}`, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] })
    let t = ''; br.stderr.on('data', d => t += d); port = await until(() => t.match(/ws:\/\/[^:]+:(\d+)/)?.[1], 20)
  }
  const target = await until(async () => (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(x => x.type === 'page' && x.webSocketDebuggerUrl), 10)
  const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no }); let n = 0; const wait = new Map(); ws.onmessage = e => { const m = JSON.parse(e.data); wait.get(m.id)?.(m); wait.delete(m.id) }
  const send = (method, params = {}) => new Promise(ok => { wait.set(++n, m => ok(m.result)); ws.send(JSON.stringify({ id: n, method, params })) })
  const js = async e => { const r = await send('Runtime.evaluate', { expression: e, returnByValue: true, userGesture: true }); if (r.exceptionDetails) throw Error(e.slice(0, 200) + JSON.stringify(r.exceptionDetails).slice(0, 500)); return r.result.value }
  const shot = async name => { if (shots) { const r = await send('Page.captureScreenshot'); if (r?.data) writeFileSync(`${shots}${name}.png`, Buffer.from(r.data, 'base64')) } }
  note('page', target.url)
  if (br) { await send('Page.navigate', { url: web }); await sleep(1500) }
  const ask = async (name, args = {}) => { const r = await post('/api/call', { name: '视频测试.' + name, args }); if (!r.ok) throw Error(r.error); return r.result }
  note('at', web)
  await ask('放', { set: part === 'a' ? 'film' : 'clip', index: 0 })
  await until(() => js(`typeof setPage==='function'`), 10); await js(`setPage('own:${id}/film')`)
  const S = `document.querySelector('.own-film')&&document.querySelector('.own-film').film&&document.querySelector('.own-film').film.state`, st = async () => await js(S) || {}
  const drag = async to => { const d = (await st()).duration; await js(`(()=>{const r=document.querySelector('[data-f=seek]');r.value=Math.round(${to}/${d}*1000);r.dispatchEvent(new Event('input',{bubbles:true}));r.dispatchEvent(new Event('change',{bubbles:true}))})()`) }
  const mouse = async (x, y) => { for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 }) }
  // As a person does: where it is, by whatever lies on top there.
  const press = async f => { const [x, y] = await js(`(()=>{const r=document.querySelector('${f === 'picture' ? '.film-pic' : `[data-f=${f}]`}').getBoundingClientRect();return [r.left+r.width/2,r.top+r.height/2]})()`); await mouse(x, y) }, brief = s => Object.fromEntries(['index', 'engine', 'position', 'duration', 'width', 'height', 'decoder', 'codec', 'frame', 'dropped', 'error'].map(k => [k, s[k]]))
  if (part === 'a') {
    let s = await until(async () => { const s = await st(); return s.position > 1 && s }, 40) || await st()
    check('episode 1 plays', s.position > 1 && s.width === 1920, brief(s)); check('engine', s.engine === want, s.engine)
    const a = await st(), at = Date.now(); await sleep(4000); const b = await st(), took = (Date.now() - at) / 1000; check('pictures and clock advance', b.frame - a.frame > 24 && Math.abs((b.position - a.position) / took - 1) < 0.15, 'frames', b.frame - a.frame, 'clock', ((b.position - a.position) / took).toFixed(2), 'dropped', b.dropped); await shot('play')
    await drag(b.duration - 12); s = await until(async () => { const s = await st(); return s.position > b.duration - 13.5 && !s.waiting && s }, 30); check('seek', !!s, (await st()).position)
    await js(`window.seen=[];window.watch=setInterval(()=>{const s=${S};const v=[...document.querySelectorAll('.own-film video')];seen.push([Math.round(performance.now()),s.index,+(s.position||0).toFixed(2),s.width,document.querySelector('.film-note').hidden,s.engine==='native'||v.some(x=>x.classList.contains('on')&&x.readyState>=2)])},40)`)
    s = await until(async () => { const s = await st(); return s.index === 1 && s.position > 1.2 && s }, 45); check('next episode by itself', !!s, brief(await st()))
    const seen = await js('clearInterval(watch),seen'), i = seen.findIndex(x => x[1] === 1); if (i > 0) { const go = seen.slice(i).find(x => x[2] > 0.05), stop = seen.slice(0, i).findIndex(x => x[2] >= seen[i - 1][2]); check('no black, no message between', seen.slice(Math.max(0, i - 25), i + 25).every(x => x[3] > 0 && x[4] && x[5]), 'still picture ms', go && go[0] - seen[stop][0]) }
    check('plugin knows', (await ask('看')).index === 1, (await ask('看')).log)
    await press('play'); await sleep(700); let p = (await st()).position; await sleep(900); check('pause', Math.abs((await st()).position - p) < 0.05); await press('play'); await sleep(1500); check('goes on', (await st()).position > p + 0.4)
    await press('picture'); await sleep(900); check('a click on the picture pauses', (await st()).paused); await press('picture'); await sleep(900); check('and again plays', !(await st()).paused)
    await press('full'); await sleep(1500); const f = await js(`(()=>{const r=document.querySelector('.own-film').getBoundingClientRect();return [r.width,r.height,innerWidth,innerHeight]})()`); check('whole screen', Math.abs(f[0] - f[2]) < 2 && Math.abs(f[1] - f[3]) < 2, f); await shot('full'); await sleep(2200); check('controls hide', await js(`document.querySelector('.own-film').classList.contains('film-idle')`)); await shot('idle')
    await js(`document.querySelector('.own-film').dispatchEvent(new MouseEvent('mousemove',{bubbles:true}))`); await press('full'); await sleep(900); check('small again', !(await st()).full); await shot('small')
    await press('next'); s = await until(async () => { const s = await st(); return s.index === 2 && s.position > 0.6 && s }, 30); check('episode 3 by the button', !!s, brief(await st()))
    if (app) {
      // Music and the video take turns, five times: a late word of the music must not stop the video again.
      const rate = 8000, n = rate * 120, w = Buffer.alloc(44 + n * 2); w.write('RIFF'); w.writeUInt32LE(36 + n * 2, 4); w.write('WAVEfmt ', 8); [16, 1 | 1 << 16, rate, rate * 2, 2 | 16 << 16].forEach((x, i) => w.writeUInt32LE(x, 16 + i * 4)); w.write('data', 36); w.writeUInt32LE(n * 2, 40)
      for (let i = 0; i < n; i++) w.writeInt16LE(Math.sin(i / 5) * 3000, 44 + i * 2)
      writeFileSync(join(root, 'tone.wav'), w); await cmd('import-local-paths', { paths: [join(root, 'tone.wav')] }); const track = await until(async () => (await get()).tracks[0]?.id, 8), turns = []
      for (let i = 0; i < 5; i++) { await cmd(i ? 'toggle-play' : 'play-track', { track_id: track }); const a = await until(async () => (await st()).paused && (await get()).playback.playing, 5); await press('play'); await sleep(1300); turns.push(!!a, !(await st()).paused, !(await get()).playback.playing) }
      check('music and video take turns', turns.every(Boolean), turns.map(Number).join(''))
    }
    // Two at once, as it begins: it ends at the third, and so does the plugin.
    await ask('放', { set: 'film', index: 0 }); await until(async () => { const s = await st(); return s.index === 0 && s.position > 0.1 }, 30); await press('next'); await sleep(100); await press('next'); await sleep(7000)
    s = await st(); const last = await ask('看'); check('two at once', s.index === 2 && s.position > 0.6 && last.index === 2 && last.log.filter(x => x.startsWith('play')).length < 5, brief(s), last.log)
    await js(`setPage('home')`); await sleep(800); check('leaving ends it', !await js(S) && !await js(`[...document.querySelectorAll('video')].some(v=>!v.paused)`))
  } else {
    let s = await until(async () => { const s = await st(); return (s.position > 1 || s.error) && s }, 40) || await st(), hevc = !s.error
    if (hevc) { check('H.265 plays', s.position > 1 && s.width === 1920, brief(s)); await shot('265'); s = await until(async () => { const s = await st(); return s.index === 1 && s.position > 0.5 && s }, 30); check('H.265 to H.265', !!s, brief(await st())) }
    else { check('without H.265 it says so', s.error.includes('格式'), s.error); await shot('265') }
    // Two of the same length, marked as Apple's decoder wants it: the second one has a length, too.
    await ask('放', { set: 'hvc', index: 0 }); s = await until(async () => { const s = await st(); return s.items === 2 && (s.position > 1 && s.duration > 20 || s.error) && s }, 30) || await st()
    if (s.error) note('hvc1 is not for this device:', s.error)
    else { await drag(s.duration - 4); s = await until(async () => { const s = await st(); return s.index === 1 && s.position > 0.6 && s }, 30); check('the same length twice', !!s && (await st()).duration > 20, brief(await st())) }
    await ask('放', { set: 'two', index: 0 }); await until(async () => { const s = await st(); return s.items === 1 && s.position > 1.5 }, 25); const p = (await st()).position
    await js(`(()=>{const r=document.querySelector('[data-f=source]');r.selectedIndex=1;r.dispatchEvent(new Event('change',{bubbles:true}))})()`); await sleep(400); s = await until(async () => { const s = await st(); return (s.position > p + 0.3 || s.error) && !s.waiting && s }, 20); check(hevc ? 'quality goes on at the place' : 'goes back to the quality that works', s && !s.error && s.position < p + 6, p, brief(await st()))
    await ask('放', { set: 'bad', index: 0 }); s = await until(async () => (await st()).error, 45); check('says that it failed', !!s, s, (await ask('看')).log); await shot('bad')
    await ask('放', { set: 'late', index: 0 }); await until(async () => { const s = await st(); return s.items === 3 && s.position > 1 }, 30); await drag((await st()).duration - 9); s = await until(async () => { const s = await st(); return s.index === 1 && s.position > 0.6 && s }, 45); check('address asked for in time', !!s, (await ask('看')).log)
  }
} catch (e) { bad.push(String(e.message || e)); console.log(e) } finally { br?.kill(); app?.kill(); await sleep(500); try { rmSync(root, { recursive: true, force: true, maxRetries: 10 }) } catch (e) {} console.log('BAD:', bad); process.exit(bad.length ? 1 : 0) }
