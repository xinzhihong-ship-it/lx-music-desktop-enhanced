// Songs saved without the address of a cover, and the play bar: it leaves the sidebar its height and stays one line.
// The platforms are not asked here: what the page gets for a cover is made up.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { crc32, deflateSync } from 'node:zlib'

const chrome = [process.env.LX_BROWSER, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p))
const root = await mkdtemp(join(tmpdir(), 'lx-covers-')), exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins'))
const song = (source, id, meta) => ({ id: `${source}_${id}`, name: `${source} ${id}`, singer: '歌手', interval: '04:00', source, meta: { songId: id, albumName: '', ...meta } })
const list = [
  song('kg', 1, { hash: 'AB12', picUrl: null }), song('kw', '228908', { picUrl: '' }), song('wy', 186016, {}), song('tx', '0039MnYb0qxYhV', { songmid: '0039MnYb0qxYhV' }), song('tx', 'b', { albumMid: '000MkMni19ClKG' }),
  song('kw', 7, { picUrl: 'http://img1.kwcdn.kuwo.cn/star/albumcover/500/a.jpg' }), song('wy', 8, { picUrl: 'https://p1.music.126.net/a.jpg' }), song('kg', 9, { hash: 'x"y' }),
]
// Songs on this computer: one folder with a red picture beside the song, one that is in no list.
const chunk = (name, data) => { const b = Buffer.concat([Buffer.from(name), data]), n = Buffer.alloc(4), c = Buffer.alloc(4); n.writeUInt32BE(data.length); c.writeUInt32BE(crc32(b)); return Buffer.concat([n, b, c]) }
const head = Buffer.alloc(13); head.writeUInt32BE(64, 0); head.writeUInt32BE(64, 4); head.set([8, 2], 8)
const red = Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', head), chunk('IDAT', deflateSync(Buffer.concat(Array(64).fill(Buffer.concat([Buffer.from([0]), Buffer.alloc(192, Buffer.from([210, 40, 40]))]))))), chunk('IEND', Buffer.alloc(0))])
const wav = Buffer.alloc(44 + 88200); wav.write('RIFF'); wav.writeUInt32LE(88236, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22); wav.writeUInt32LE(44100, 24); wav.writeUInt32LE(88200, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(88200, 40)
const mine = join(root, "我的 (音乐) '1'"), other = join(root, 'other')
for (const at of [mine, other]) { await mkdir(at); await writeFile(join(at, '歌手 - 本地歌.wav'), wav); await writeFile(join(at, 'cover.png'), red) }
const app = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
let browser
try {
  const web = (await once(app.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0].toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const post = async (path, body) => (await fetch(web + path, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) })).json()
  const sent = await post('/api/import-list', { type: 'playListPart_v2', data: { id: 'x', name: '没有封面', list } })
  const id = sent.snapshot.playlists.find(l => l.name === '没有封面').id
  await post('/api/command', { cmd: 'open-playlist', playlist_id: id })
  const s = await (await fetch(web + '/api/snapshot')).json()
  assert.deepEqual(s.tracks.map(t => t.cover), ['find:kg:AB12', 'find:kw:228908', 'find:wy:186016', 'find:tx:0039MnYb0qxYhV', 'https://y.gtimg.cn/music/photo_new/T002R500x500M000000MkMni19ClKG.jpg',
    'https://img1.kuwo.cn/star/albumcover/500/a.jpg', 'https://p1.music.126.net/a.jpg', ''])
  assert.deepEqual(await post('/api/covers', ['find:none:1', 'https://example.com/a.jpg', '']), ['', '', ''], 'only what a list says is looked up')
  assert.deepEqual(await post('/api/covers', { wrong: 1 }), [])
  // The picture of a song on this computer goes to pages that have it in a list, and to nobody else.
  await post('/api/command', { cmd: 'import-local-paths', paths: [mine] })
  const local = await (async () => { for (let i = 0; i < 80; i++) { const t = (await (await fetch(web + '/api/snapshot')).json()).tracks; if (t.length === 1 && t[0].cover.startsWith('file:')) return t[0]; await sleep(100) } assert.fail('the song of this computer is there') })()
  const pictureOf = cover => fetch(web + '/api/cover?of=' + encodeURIComponent(cover)), toneOf = async cover => (await fetch(web + '/api/tone?cover=' + encodeURIComponent(cover))).json()
  const got = await pictureOf(local.cover), bytes = Buffer.from(await got.arrayBuffer())
  assert.deepEqual([got.status, got.headers.get('content-type'), bytes.readUInt16BE(0)], [200, 'image/jpeg', 0xffd8], 'the picture of a song in a list')
  assert.match(got.headers.get('cache-control'), /max-age/, 'it is not read again for every look')
  assert.match((await toneOf(local.cover))[0], /^#[0-9a-f]{6}$/i)
  for (const no of ['file:' + join(other, '歌手 - 本地歌.wav'), 'file:' + join(mine, 'cover.png'), join(mine, 'cover.png')]) {
    assert.equal((await pictureOf(no)).status, 404, no); assert.equal(await toneOf(no), null, no)
  }
  // Without a picture that is remembered as well.
  await rm(join(mine, 'cover.png'))
  const none = await pictureOf(local.cover); assert.equal(none.status, 404); assert.match(none.headers.get('cache-control'), /max-age/)
  await writeFile(join(mine, 'cover.png'), red)
  await post('/api/command', { cmd: 'open-playlist', playlist_id: id })
  if (!chrome) { console.log('covers ok, no browser here'); process.exitCode = 0 } else {
    browser = spawn(chrome, ['--headless=new', '--use-mock-keychain', '--disable-gpu', '--no-sandbox', '--mute-audio', '--remote-debugging-port=0', '--user-data-dir=' + join(root, 'chrome'), '--no-first-run', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] })
    const port = await new Promise((done, no) => { let all = ''; browser.stderr.on('data', d => { const m = (all += d).match(/ws:\/\/127\.0\.0\.1:(\d+)/); if (m) done(m[1]) }); setTimeout(() => no(Error('the browser did not start')), 15000).unref() })
    const ws = new WebSocket((await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(t => t.type === 'page').webSocketDebuggerUrl); await once(ws, 'open')
    let n = 0; const wait = new Map(), wrong = []
    ws.onmessage = e => { const m = JSON.parse(e.data); wait.get(m.id)?.(m); if (m.method === 'Runtime.exceptionThrown') wrong.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text) }
    const send = (method, params = {}) => new Promise(done => { wait.set(++n, m => done(m.result ?? m)); ws.send(JSON.stringify({ id: n, method, params })) })
    const js = async code => { const r = await send('Runtime.evaluate', { expression: `(async () => { ${code} })()`, awaitPromise: true, returnByValue: true }); assert.ok(!r.exceptionDetails, JSON.stringify(r.exceptionDetails)); return r.result.value }
    const until = async (what, code) => { for (let i = 0; i < 80; i++) { if (await js(`return !!(${code})`).catch(() => false)) return; await sleep(100) } assert.fail(what) }
    await send('Runtime.enable'); await send('Page.enable')
    await send('Page.addScriptToEvaluateOnNewDocument', { source: `{ const real = window.fetch; window.askedOf = []; window.fetch = (url, o) => { if (url !== '/api/covers') return real(url, o); const all = JSON.parse(o.body); askedOf.push(all); return new Promise(done => setTimeout(() => done(new Response(JSON.stringify(all.map(u => u.includes('wy') ? '' : 'https://pictures.example/' + u.split(':')[2] + '.jpg')))), 50)) } }` })
    await send('Emulation.setDeviceMetricsOverride', { width: 1193, height: 836, deviceScaleFactor: 1, mobile: false })
    await send('Page.navigate', { url: web }); await until('the page opens', 'typeof snap !== "undefined" && snap')
    await js(`setPage('library')`)
    const arts = `[...document.querySelectorAll('.track-row .t-thumb')].map(e => e.style.backgroundImage)`
    await until('the covers arrive', `${arts}.filter(b => b.includes('pictures.example')).length === 3`)
    const seen = await js(`return ${arts}`)
    assert.ok(seen[0].includes('AB12.jpg') && seen[1].includes('228908.jpg') && seen[3].includes('0039MnYb0qxYhV.jpg') && !seen[2].includes('url('), seen.join('\n'))
    await js(`setPage('home')`); await sleep(300); await js(`setPage('library')`); await sleep(400)
    const asked = await js('return askedOf')
    assert.ok(asked.length === 4 && new Set(asked.flat()).size === 4, 'each platform once, and nothing again: ' + JSON.stringify(asked))

    // A list of songs on this computer has their picture and its colour at the top. Rows stay as light as they were.
    await js(`await sendCmd({ cmd: 'import-local-paths', paths: [${JSON.stringify(mine)}] }); setPage('library')`)
    await until('the large picture', `getComputedStyle(document.querySelector('.list-art')).backgroundImage.includes('/api/cover?of=file')`)
    const large = await js(`const url = getComputedStyle(document.querySelector('.list-art')).backgroundImage.match(/url\\("([^"]+)"/)[1], i = new Image(); i.src = url; await i.decode(); return i.naturalWidth`)
    assert.equal(large, 64)
    await until('the colour of the top', `/^rgba/.test(document.documentElement.style.getPropertyValue('--tone'))`)
    assert.ok(!(await js(`return ${arts}`)).some(b => b.includes('/api/cover')))
    // Asked while the player could not be reached: it is asked again.
    await js(`const real = window.fetch; window.fetch = (url, ...more) => String(url).startsWith('/api/tone') ? (window.fetch = real, Promise.reject(Error('offline'))) : real(url, ...more); tones.clear(); drawTone.again = false; drawTone()`)
    await sleep(3400); await until('the colour after a failure', `/^rgba/.test(document.documentElement.style.getPropertyValue('--tone')) && !!tones.get([...tones.keys()][0])`)
    await js(`await sendCmd({ cmd: 'open-playlist', playlist_id: ${JSON.stringify(id)} })`); await sleep(300)

    // The bar.
    const look = () => js(`const box = q => document.querySelector(q).getBoundingClientRect().toJSON(), bar = document.querySelector('.topbar'), parts = [...bar.querySelectorAll('.part')].filter(p => p.offsetWidth).map(p => ({ id: p.dataset.part, at: p.getBoundingClientRect() })).map(p => ({ id: p.id, left: p.at.left, right: p.at.right })).sort((a, b) => a.left - b.left)
      return { bar: box('.topbar'), side: box('.sidebar'), parts, over: bar.scrollWidth - bar.clientWidth }`)
    for (const place of ['bottom', 'top']) {
      await js(`await sendCmd({ cmd: 'update-layout', transport_position: '${place}' })`)
      for (const width of [1500, 1193, 1024, 900, 780]) {
        await send('Emulation.setDeviceMetricsOverride', { width, height: 640, deviceScaleFactor: 1, mobile: false }); await sleep(250)
        const v = await look(), what = `${place} ${width} ${JSON.stringify(v)}`
        assert.ok(v.side.top === 0 && v.side.bottom === 640, 'the sidebar keeps its height: ' + what)
        assert.ok(Math.abs(v.bar.left - v.side.right) <= 1 && Math.abs(v.bar.right - width) <= 1 && v.bar.height <= 66, 'one line beside the sidebar: ' + what)
        assert.ok(v.over <= 0 && v.parts.every((p, i) => (!i || p.left >= v.parts[i - 1].right - 1) && p.right <= width), 'nothing lies on something else: ' + what)
        const now = v.parts.find(p => p.id === 'now'); assert.ok(now.right - now.left >= 165 && v.parts.some(p => p.id === 'controls'), what)
        // What one needs all the time. The place of the sound is there only where there is a choice.
        if (width === 1500) assert.deepEqual(v.parts.map(p => p.id).filter(id => id !== 'output'), ['controls', 'mode', 'now', 'quality', 'volume', 'queue', 'more'], what)
      }
    }
    assert.deepEqual(wrong, [])
    console.log('covers ok')
  }
} finally {
  browser?.kill(); app.kill(); await sleep(500)
  await rm(root, { recursive: true, force: true, maxRetries: 5 }).catch(() => {})
}
process.exit()
