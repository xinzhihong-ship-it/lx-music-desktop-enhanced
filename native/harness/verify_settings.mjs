// The settings: every section and group is where the shared map says, on every platform, and no setting is there twice.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-settings-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const source = await readFile(new URL('./crates/lx-contract/src/settings.rs', import.meta.url), 'utf8')
const table = [...source.split('const MOVED')[0].matchAll(/\("(\w+)", "([^"]+)", &\[([^\]]+)\]\)/g)].map(m => [m[1], m[2], [...m[3].matchAll(/"([^"]+)"/g)].map(g => g[1])])
assert.equal(table.length, 8)
await mkdir(join(root, 'plugins'))
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
let browser
try {
  const web = String((await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0]).match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const chrome = [process.env.LX_BROWSER, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].find(p => p && existsSync(p))
  assert.ok(chrome, 'this check needs a browser')
  browser = spawn(chrome, ['--headless=new', '--use-mock-keychain', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${join(root, 'browser')}`, '--window-size=1200,900', '--no-first-run', 'about:blank'], { windowsHide: true })
  const at = await new Promise((done, fail) => { let t = ''; browser.stderr.on('data', d => { t += d; const m = t.match(/ws:\/\/[^\s/]+/); if (m) done(m[0].replace('ws', 'http')) }); setTimeout(() => fail(Error('no browser')), 15000).unref() })
  const tab = (await (await fetch(at + '/json/list')).json()).find(t => t.type === 'page')
  const socket = new WebSocket(tab.webSocketDebuggerUrl); await once(socket, 'open')
  let id = 0; const waits = new Map()
  socket.onmessage = e => { const m = JSON.parse(e.data); waits.get(m.id)?.(m) }
  const call = (method, params = {}) => new Promise(r => { waits.set(++id, r); socket.send(JSON.stringify({ id, method, params })) })
  const run = async code => { const r = (await call('Runtime.evaluate', { expression: `(async()=>{${code}})()`, awaitPromise: true, returnByValue: true })).result; assert.ok(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value }
  await call('Page.enable')
  for (const [name, system, platform, phone] of [['Windows', 'windows', 'Windows', false], ['Mac app', 'macos', 'macOS App', false], ['Linux', 'linux', 'Linux', false], ['Android', 'android', 'Android App', true], ['iPhone', 'ios', 'iOS App', true]]) {
    await call('Emulation.setUserAgentOverride', { userAgent: phone ? `Mozilla/5.0 (${system === 'ios' ? 'iPhone; CPU iPhone OS 17_0 like Mac OS X' : 'Linux; Android 13; Phone'}) AppleWebKit/537.36 Chrome/120.0 Mobile Safari/537.36` : 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/120.0 Safari/537.36' })
    await call('Emulation.setDeviceMetricsOverride', { width: phone ? 390 : 1200, height: 850, deviceScaleFactor: 1, mobile: phone })
    await call('Page.navigate', { url: web }); await sleep(1200)
    const shown = await run(`setPage('settings'); const real = snap, out = []
      snap = { ...snap, system: '${system}', platform: '${platform}' }
      const tabs = [...new DOMParser().parseFromString(PAGES.settings(snap), 'text/html').querySelectorAll('.plaza-bar .seg button')].map(b => [b.getAttribute('onclick').match(/'(\\w+)'/)[1], b.textContent])
      for (const [id, title] of tabs) {
        const page = new DOMParser().parseFromString(SETTINGS[id](snap), 'text/html')
        out.push([id, title, [...page.querySelectorAll('.s-head')].map(h => (h.querySelector('span') || h).textContent), [...page.querySelectorAll('.s-row')].flatMap(r => [...new Set([...r.querySelectorAll('[data-send]')].map(e => e.dataset.send + ' ' + e.dataset.path))]), page.querySelectorAll('.s-row').length])
      }
      snap = real; return out`)
    const order = table.map(t => t[0]).filter(t => shown.some(s => s[0] === t))
    assert.deepEqual(shown.map(s => s[0]), order, name + ': the order of the sections')
    for (const must of ['play', 'lyrics', 'look', 'download', 'link', 'general']) assert.ok(order.includes(must), `${name}: ${must}`)
    for (const [id, title, groups] of shown) {
      const [, called, all] = table.find(t => t[0] === id)
      assert.equal(title, called, name)
      let from = 0
      for (const g of groups) { const at = all.indexOf(g, from); assert.ok(at >= 0, `${name} › ${title}: 「${g}」 is not in the map, or out of order`); from = at + 1 }
    }
    const seen = new Map()
    for (const [id, title, , sends] of shown) for (const s of sends) { assert.ok(!seen.has(s), `${name}: ${s} is under ${seen.get(s)} and ${title}`); seen.set(s, title) }
    console.log(name, shown.map(s => `${s[1]} ${s[4]}`).join(' · '))
  }
  // The button for the usual player on a Mac: what macOS answered, and what to do by hand when it refused.
  await call('Emulation.setUserAgentOverride', { userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/120.0 Safari/537.36' })
  await call('Emulation.setDeviceMetricsOverride', { width: 1200, height: 850, deviceScaleFactor: 1, mobile: false })
  await call('Page.navigate', { url: web }); await sleep(1200)
  const answers = await run(`const real = snap, mac = { ...snap, system: 'macos', platform: 'macOS App' }, ask = window.fetch, out = []
    for (const said of [{ ok: false, failed: true }, { ok: true }, { ok: false }]) {
      const toast = document.getElementById('toast'); toast.textContent = ''
      window.fetch = (url, how) => String(url).includes('do=default-player') ? Promise.resolve(new Response(JSON.stringify(said))) : ask(url, how)
      snap = mac; await beDefault(); snap = mac
      const row = [...new DOMParser().parseFromString(SETTINGS.general(snap), 'text/html').querySelectorAll('.s-row')].find(r => r.textContent.includes('默认播放器'))
      out.push([row.textContent.includes('全部更改'), toast.textContent])
    }
    window.fetch = ask; snap = real; return out`)
  assert.deepEqual(answers, [[true, ''], [false, '请在系统弹出的窗口里选择 LX Music'], [false, '已经是默认播放器']])
  if (process.env.LX_SHOTS) for (const [language, width] of [['language.zh-cn', 1200], ['language.zh-tw', 1200], ['language.en-us', 1200], ['language.en-us', 700]]) {
    await run(`await sendCmd({ cmd: 'activate-plugin', plugin_id: '${language}' })`)
    await call('Emulation.setDeviceMetricsOverride', { width, height: 850, deviceScaleFactor: 1, mobile: false })
    await call('Page.navigate', { url: web }); await sleep(1500)
    await run(`load = async () => {}; snap = { ...snap, system: 'macos', platform: 'macOS App' }; notDefault = true; settingsTab = 'general'; setPage('settings')`); await sleep(500)
    await writeFile(join(process.env.LX_SHOTS, `default-${language.slice(9)}-${width}.png`), Buffer.from((await call('Page.captureScreenshot')).result.data, 'base64'))
  }
  console.log('settings ok')
} finally {
  browser?.kill(); child.kill()
  await sleep(500); await rm(root, { recursive: true, force: true }).catch(() => {})
}
