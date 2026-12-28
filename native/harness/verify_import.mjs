// "本地导入" of the plugin centre in a real browser: a file is chosen, asked about, installed and put into the group it was chosen in.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const browser = [process.env.LX_BROWSER, 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Google/Chrome/Application/chrome.exe', '/usr/bin/chromium', '/usr/bin/google-chrome'].find(p => p && existsSync(p))
if (!browser) { console.log('no browser, skipped'); process.exit() }
const root = await mkdtemp(join(tmpdir(), 'lx-check-')), plugins = join(root, 'plugins')
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(plugins)
const theme = (id, name, version = '1.0.0') => JSON.stringify({ id, name, version, group: 'theme', runtime: 'declarative-file', author: 'x', description: '主题', provides: ['ui.theme'], permissions: [{ kind: 'pure' }], platforms: ['web'], editable: true, config: { accent: '#c33' } })
const SOURCE = `/*\n * @name 本地音源\n * @version 1.0.0\n */\nglobalThis.lx.send('inited', { sources: { wy: { name: 'wy', type: 'music', actions: ['musicUrl'], qualitys: ['128k'] } } })\n`
const app = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
let view
try {
  const web = String((await once(app.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0]).match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const command = async (cmd, args = {}) => { const r = await (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json(); assert.equal(r.ok, true, r.error) }
  await command('category', { action: { op: 'new', name: '常用', plugins: [] } })
  const port = 22000 + Math.floor(Math.random() * 20000)
  view = spawn(browser, ['--headless', '--use-mock-keychain', '--disable-gpu', '--no-sandbox', '--mute-audio', '--remote-debugging-port=' + port, '--user-data-dir=' + join(root, 'browser'), '--no-first-run', '--window-size=1280,800', web], { stdio: 'ignore' })
  let page
  for (let i = 0; i < 100 && !page; i++) { await sleep(150); page = await fetch(`http://127.0.0.1:${port}/json`).then(r => r.json()).then(l => l.find(x => x.type === 'page' && x.url.startsWith(web))).catch(() => null) }
  const ws = new WebSocket(page.webSocketDebuggerUrl), waits = new Map(); await once(ws, 'open')
  let n = 0
  ws.onmessage = e => { const m = JSON.parse(e.data); waits.get(m.id)?.(m.result) }
  const js = async code => { const r = await new Promise(ok => { waits.set(++n, ok); ws.send(JSON.stringify({ id: n, method: 'Runtime.evaluate', params: { expression: `(0, eval)(${JSON.stringify(code)})`, returnByValue: true, awaitPromise: true } })) }); assert.ok(!r.exceptionDetails, r.exceptionDetails?.exception?.description + ' in ' + code); return r.result.value }
  const until = async (what, test) => { for (let i = 0; i < 80; i++) { if (await test()) return; await sleep(100) } assert.fail(`${what}: ${await js('document.querySelector("dialog[open]")?.innerText + " | " + snap.status_message')}`) }
  await until('the page', () => js('typeof snap !== "undefined" && !!snap'))
  // The browser tidies its memory while the dialog is open: what is chosen then is taken all the same, the first time.
  const send = (method, params = {}) => new Promise(ok => { waits.set(++n, ok); ws.send(JSON.stringify({ id: n, method, params })) }), file = join(root, 'first.plugin.json')
  let chooser; ws.addEventListener('message', e => { const m = JSON.parse(e.data); if (m.method === 'Page.fileChooserOpened') chooser = m.params.backendNodeId })
  await writeFile(file, theme('user.theme.first', '第一次'))
  await send('Page.enable'); await send('DOM.enable'); await send('Page.setInterceptFileChooserDialog', { enabled: true })
  await send('Runtime.evaluate', { expression: 'pluginFile()', userGesture: true }); await until('the file dialog', () => chooser)
  for (let i = 0; i < 2; i++) { await send('HeapProfiler.collectGarbage'); await sleep(200) }
  assert.ok(await send('DOM.setFileInputFiles', { files: [file], backendNodeId: chooser }), 'the field for the file is gone')
  await until('the first choice is asked about', () => js(`!!document.querySelector('dialog[open]')?.innerText.includes('第一次')`))
  await js(`document.querySelector('dialog[open]').close('')`); await until('the question is gone', async () => !(await state()).market.waiting)
  await send('Page.setInterceptFileChooserDialog', { enabled: false })
  console.log('the first choice counts')

  // The page opens the file dialog of the system by a click on an input. Here the file is there at once.
  await js(`HTMLInputElement.prototype.click = function () { const d = new DataTransfer(); d.items.add(new File([testFile[1]], testFile[0])); this.files = d.files; this.onchange() }`)
  const press = text => js(`(() => { const b = [...document.querySelectorAll('.page-h1 button, dialog[open] button')].filter(b => b.offsetParent && b.textContent.trim() === ${JSON.stringify(text)}).pop(); if (b) b.click(); return !!b })()`)
  const choose = async (group, name, text) => { await js(`setGroup(${JSON.stringify(group)}); testFile = ${JSON.stringify([name, text])}; render()`); assert.ok(await press('本地导入'), 'the button in ' + group) }
  const mine = async () => (await state()).sidebar_groups.find(g => g.id === 'my:1').plugins
  const has = async id => (await state()).plugins.some(p => p.manifest.id === id)

  for (const group of (await state()).sidebar_groups.map(g => g.id)) { await js(`setGroup(${JSON.stringify(group)})`); assert.equal(await js(`[...document.querySelectorAll('.page-h1 button')].filter(b => b.textContent === '本地导入').length`), 1, group) }
  console.log('a button in every group')

  await choose('my:1', 'sea.plugin.json', theme('user.theme.sea', '海蓝'))
  await until('the question', () => js(`!!document.querySelector('dialog[open]')?.innerText.includes('海蓝')`))
  assert.ok(await press('取消')); await until('the question is gone', async () => !(await state()).market.waiting)
  assert.ok(!await has('user.theme.sea')); assert.deepEqual(await mine(), [])
  await choose('my:1', 'sea.plugin.json', theme('user.theme.sea', '海蓝'))
  await until('the question', () => js(`!!document.querySelector('dialog[open]')?.innerText.includes('海蓝')`)); assert.ok(await press('安装'))
  await until('it is in the group', async () => (await mine()).includes('user.theme.sea'))
  assert.ok((await state()).sidebar_groups.find(g => g.id === 'theme').plugins.includes('user.theme.sea'), 'and in the one of its kind')
  console.log('a plugin file into a group of the user')

  await choose('my:1', '本地音源.js', SOURCE)
  await until('the source is in the group', async () => (await mine()).length === 2)
  console.log('a source script')

  // In a group of the player nothing is put anywhere else, also with the market switched off.
  await command('toggle-plugin', { plugin_id: (await state()).plugins.find(p => p.manifest.provides.includes('plugins.market')).manifest.id })
  await choose('theme', 'moss.plugin.json', theme('user.theme.moss', '苔绿'))
  await until('the question', () => js(`!!document.querySelector('dialog[open]')?.innerText.includes('苔绿')`)); assert.ok(await press('安装'))
  await until('it is there', () => has('user.theme.moss')); await sleep(300)
  assert.equal((await mine()).length, 2)
  await choose('theme', 'notes.json', '{"a":1}'); await sleep(800)
  assert.equal((await state()).market.waiting ?? null, null, 'something else is refused')
  console.log('without the market')
} finally {
  view?.kill(); app.kill(); await sleep(500)
  await rm(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 }).catch(() => {})
}
process.exit()
