// The open interface on a port of its own: off at first, opened, moved, shut, refused, and heard live.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm } from 'node:fs/promises'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins'))
const taken = async () => { const s = createServer(); s.listen(0, '127.0.0.1'); await once(s, 'listening'); return s }
const free = async () => { const s = await taken(), { port } = s.address(); s.close(); await once(s, 'close'); return port }
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
let busy
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const send = async body => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
  const set = settings => send({ cmd: 'options', action: { op: 'set', settings } })
  const until = async (what, check) => {
    for (let i = 0; i < 60; i++) { const s = await state(); if (check(s)) return s; await sleep(200) }
    assert.fail('没有等到：' + what)
  }
  const gone = async url => { for (let i = 0; i < 25; i++) { try { await fetch(url + '/status') } catch { return } await sleep(200) } assert.fail('端口没有关闭') }

  let s = await state()
  assert.equal(s.options.api_on, false)
  assert.deepEqual(s.open_api.addresses, [])

  const first = await free()
  assert.equal((await set({ api_port: 80 })).ok, false)
  assert.equal((await set({ api_on: true, api_port: first })).ok, true)
  s = await until('端口打开', s => s.open_api.addresses.length)
  const api = s.open_api.addresses[0]
  assert.equal(api, `http://127.0.0.1:${first}`)

  const status = await fetch(api + '/status', { headers: { Origin: 'https://example.com' } })
  assert.equal(status.status, 200)
  assert.equal(status.headers.get('access-control-allow-origin'), '*')
  assert.ok('status' in await status.json())
  assert.equal((await fetch(api + '/anything/lyric-all')).status, 200)
  const wrong = await fetch(api + '/api/snapshot')
  assert.equal(wrong.status, 401)
  assert.equal(await wrong.text(), 'Forbidden')
  // Only this port is open to other pages.
  assert.equal((await fetch(web + '/status')).headers.get('access-control-allow-origin'), null)

  await fetch(api + '/volume?volume=37')
  assert.equal((await state()).playback.volume, 37)
  await fetch(api + '/volume?volume=0')

  // Whoever listens hears of a change, and is let go when the port shuts.
  const live = await fetch(api + '/subscribe-player-status?filter=volume')
  const reader = live.body.getReader()
  let heard = '', over = false
  const reading = (async () => { try { for (;;) { const { done, value } = await reader.read(); if (done) break; heard += Buffer.from(value) } } catch {} over = true })()
  await sleep(300)
  await fetch(api + '/volume?volume=12')
  for (let i = 0; i < 30 && !heard.includes("0.12"); i++) await sleep(100)
  assert.match(heard, /event: volume\s+data: 0\.12/)

  const second = await free()
  await set({ api_port: second })
  await until('端口更换', s => s.open_api.addresses[0]?.endsWith(':' + second))
  await gone(api)
  await Promise.race([reading, sleep(8000)])
  assert.ok(over, '旧端口上的订阅应该结束')

  busy = await taken()
  await set({ api_port: busy.address().port })
  s = await until('端口冲突提示', s => s.open_api.error)
  assert.match(s.open_api.error, /占用/)
  await set({ api_port: second })
  await until('重新打开', s => s.open_api.addresses.length && !s.open_api.error)

  await send({ cmd: 'toggle-plugin', plugin_id: 'integration.open-api' })
  await until('停用插件后关闭', s => !s.open_api.addresses.length)
  await gone(`http://127.0.0.1:${second}`)
  await send({ cmd: 'toggle-plugin', plugin_id: 'integration.open-api' })
  await until('启用插件后打开', s => s.open_api.addresses.length)
  await set({ api_on: false })
  await until('关闭', s => !s.open_api.addresses.length)

  // The island and the start.
  assert.equal((await set({ island_open: true, island_place: [300, 20], start_full: true, hot_search: false, focus_search: true })).ok, true)
  s = await state()
  assert.deepEqual([s.options.island_open, s.options.island_place, s.options.start_full, s.options.hot_search, s.options.focus_search], [true, [300, 20], true, false, true])
  assert.equal(s.plugins.find(p => p.manifest.id === 'lyrics.island').enabled, false)
  console.log('open api ok')
} finally {
  busy?.close()
  child.kill()
  await once(child, 'exit').catch(() => {})
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
