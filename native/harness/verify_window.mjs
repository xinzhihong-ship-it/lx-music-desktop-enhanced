// The page in a browser and the window of the app offer each other: a server without a window says so,
// a player that waits in the tray has one. The window itself is not opened here.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, rm } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const free = async () => {
  const s = createServer().listen(0, '127.0.0.1')
  await once(s, 'listening')
  const { port } = s.address()
  s.close()
  return port
}
const check = async (args, there) => {
  const root = await mkdtemp(join(tmpdir(), 'lx-check-')), base = `http://127.0.0.1:${await free()}`
  const app = spawn(exe, [...args, '--bind', base.slice(7)], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, LX_NULL_AUDIO: '1' }, stdio: 'ignore' })
  try {
    for (let i = 0; ; i++) {
      try { await fetch(base + '/health'); break } catch (e) { if (i > 100) throw e; await sleep(100) }
    }
    const reply = (method, headers = {}) => fetch(base + '/api/window', { method, headers })
    assert.deepEqual(await (await reply('GET')).json(), { ok: there })
    if (!there) assert.deepEqual(await (await reply('POST')).json(), { ok: false })
    // A new icon has a new address, or browsers go on showing the old one.
    const icon = (await (await fetch(base + '/')).text()).match(/rel="icon"[^>]*href="(\/icon\.png\?v=[0-9a-f]{8})"/)?.[1]
    assert.equal((await fetch(base + icon)).headers.get('content-type'), 'image/png')
    // Another web page may not open it.
    assert.equal((await reply('POST', { origin: 'https://example.com' })).status, 403)
  } finally {
    const gone = once(app, 'exit')
    // A player in the tray is asked to close: one that is killed leaves its icon behind.
    if (there) await once(spawn('taskkill', ['/PID', app.pid], { stdio: 'ignore' }), 'exit')
    else app.kill()
    const closed = await Promise.race([gone, sleep(5000, null, { ref: false })])
    if (!closed) { app.kill(); await gone }
    if (there) assert.ok(closed, 'closes when asked')
    await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 })
  }
}
await Promise.all([check(['--headless', '--web'], false), process.platform === 'win32' && check(['-hidden'], true)])
console.log('page and window offer each other ok')
