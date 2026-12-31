// Platform accounts through the release build: plugin switch, login codes, cookie errors, secrets,
// Bilibili as a source. Real sign-in needs a phone and is not covered.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readdir, readFile, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-accounts-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins'))
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')],
  { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(base + '/api/snapshot')).json()
  const command = async (cmd, args = {}, ok = true) => {
    const reply = await (await fetch(base + '/api/command', {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }),
    })).json()
    assert.equal(reply.ok, ok, `${cmd} ${reply.error}`)
    return reply.snapshot
  }
  const act = (op, args = {}, ok = true) => command('account', { action: { op, ...args } }, ok)
  const until = async (test, hint, ms, show = s => s.accounts.login) => {
    const end = Date.now() + ms
    let snap
    do {
      snap = await state()
      if (test(snap)) return snap
      await sleep(200)
    } while (Date.now() < end)
    assert.fail(`${hint}: ${snap.status_message} ${JSON.stringify(show(snap))}`)
  }

  let snap = await state()
  assert.equal(snap.accounts.enabled, true)
  assert.ok(snap.layout.sidebar_items.some(i => i.id === 'accounts'))
  snap = await command('toggle-plugin', { plugin_id: 'integration.platform-accounts' })
  assert.equal(snap.accounts.enabled, false)
  await act('scan', { source: 'wy' }, false)
  await command('toggle-plugin', { plugin_id: 'integration.platform-accounts' })
  await act('scan', { source: 'kw' }, false)
  await act('open', { id: 'none', playlist: '1' }, false)
  const page = await (await fetch(base)).text()
  assert.ok(page.includes('平台音乐') && page.includes('coverStyle'))
  console.log('plugin switch, validation and page ok')

  for (const [source, wechat] of [['wy', false], ['tx', false], ['tx', true], ['kg', false], ['bili', false], ['qs', false]]) {
    await act('scan', { source, wechat })
    snap = await until(s => s.accounts.login?.stage === 'waiting', `${source} code`, 15000)
    const { login } = snap.accounts
    assert.equal(login.source, source)
    assert.ok(login.image.startsWith('data:image/png;base64,'), login.image.slice(0, 40))
    await act('cancel')
    assert.equal((await state()).accounts.login, null)
  }
  console.log('login codes ok')

  await act('cookie', { source: 'qs', cookie: 'sessionid=hidden-value-3' })
  await until(s => s.accounts.login?.stage === 'failed' && /登录/.test(s.accounts.login.message), 'rejected Soda cookie', 15000)
  await act('cancel')

  await act('cookie', { source: 'wy', cookie: 'MUSIC_U=hidden-value-1; __csrf=hidden-value-2' })
  snap = await until(s => s.accounts.login?.stage === 'failed', 'rejected cookie', 15000)
  assert.equal(snap.accounts.accounts.length, 0)
  assert.ok(!JSON.stringify(snap).includes('hidden-value'))
  for (const file of await readdir(root)) {
    if (file.endsWith('.json')) assert.ok(!(await readFile(join(root, file), 'utf8')).includes('hidden-value'), file)
  }
  await act('cancel')
  console.log('rejected cookie:', snap.accounts.login.message)

  // Bilibili refuses some networks. That is reported, never counted as a pass. Where the search is answered but no song
  // plays, the player asks in a way its servers no longer take.
  const refused = s => /哔哩哔哩暂时限制/.test(s.status_message || '')
  let skipped = ''
  await command('search-online', { query: '周杰伦 晴天', source: 'bili', search_lists: false })
  snap = await until(s => refused(s) || (!s.catalog_loading && s.tracks.length > 3 && s.tracks[0].platform === 'bili'), 'bili search', 20000, s => s.tracks.length)
  if (refused(snap)) skipped = 'search, playback'
  else {
    assert.ok(snap.tracks[0].cover.startsWith('http'), snap.tracks[0].cover)
    const song = snap.tracks.find(t => t.duration_sec > 60 && t.duration_sec < 600)
    await command('set-volume', { volume: 0 })
    await command('play-track', { track_id: song.id })
    snap = await until(s => refused(s) || (s.playback.playing && s.playback.position_ms > 1500), 'bili playback', 30000, s => s.playback)
    assert.ok(!refused(snap), `bili playback: ${snap.status_message}`)
    const at = Math.min(60000, snap.playback.duration_sec * 500)
    await command('seek-ms', { position_ms: at })
    await until(s => s.playback.playing && s.playback.position_ms > at + 800, 'bili seek', 10000, s => s.playback)
    console.log('bili search, playback and seek ok:', song.title)
  }
  console.log(skipped ? `accounts passed, NOT CHECKED because Bilibili refused this network: ${skipped}` : 'accounts passed')
} finally {
  child.kill()
  await once(child, 'exit').catch(() => {})
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
