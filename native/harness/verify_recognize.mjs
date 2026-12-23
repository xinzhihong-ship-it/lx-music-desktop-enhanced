// Recognition through the release build: plugin switch, validation, stop, and with --audio a real recording.
// --audio plays LX_RECOGNIZE_FILE, or a built-in sample, and records it. Other sound should be off.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readFile, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-recognize-'))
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
  const act = (op, args = {}, ok = true) => command('recognize', { action: { op, ...args } }, ok)
  const until = async (test, hint, ms) => {
    const end = Date.now() + ms
    let snap
    do {
      snap = await state()
      if (test(snap)) return snap
      await sleep(150)
    } while (Date.now() < end)
    assert.fail(`${hint}: ${JSON.stringify(snap.recognition)}`)
  }

  assert.equal((await state()).recognition.stage, 'idle')
  assert.ok((await state()).layout.sidebar_items.some(i => i.id === 'recognize'))
  await act('confirm', { id: 'none' }, false)
  await act('acrcloud', { enabled: true, host: 'x.example.com', key: 'k' }, false)
  let snap = await act('acrcloud', { enabled: false, host: 'x.example.com', key: 'k', secret: 'hidden-value' })
  assert.equal(snap.recognition.acr_secret_set, true)
  assert.ok(!JSON.stringify(snap).includes('hidden-value'))
  assert.ok(!(await readFile(join(root, 'recognition.json'), 'utf8')).includes('hidden-value'))
  snap = await command('toggle-plugin', { plugin_id: 'integration.recognizer' })
  assert.equal(snap.recognition.enabled, false)
  await act('start', {}, false)
  await command('toggle-plugin', { plugin_id: 'integration.recognizer' })
  const page = await (await fetch(base)).text()
  assert.ok(page.includes('听歌识曲') && !page.includes('/*PAGES*/'))
  console.log('plugin switch, settings and page ok')

  if (process.argv.includes('--audio')) {
    if (process.env.LX_RECOGNIZE_FILE) snap = await command('import-local-paths', { paths: [process.env.LX_RECOGNIZE_FILE] })
    else snap = await state()
    // LX_TEST_DEVICE is part of an output name, such as a virtual cable on a muted computer.
    const device = snap.audio_devices.find(d => process.env.LX_TEST_DEVICE && d.includes(process.env.LX_TEST_DEVICE))
    assert.ok(device || !process.env.LX_TEST_DEVICE, snap.audio_devices.join(' / '))
    if (device) await command('set-audio-device', { device })
    await command('set-volume', { volume: 60 })
    await command('play-track', { track_id: snap.tracks[0].id })
    await until(s => s.playback.playing && s.playback.position_ms > 500, 'playing', 15000)
    await command('seek-ms', { position_ms: Number(process.env.LX_RECOGNIZE_AT || 500) })
    await act('start')
    await act('start', {}, false)
    await until(s => s.recognition.progress > 0.1, 'recording', 6000)
    await act('stop')
    assert.equal((await state()).recognition.stage, 'idle')
    await act('start')
    snap = await until(s => !['listening', 'identifying'].includes(s.recognition.stage), 'finish', 70000)
    const r = snap.recognition
    console.log(r.stage, r.message, r.result && `${r.result.title} - ${r.result.artist} (${r.result.provider_label})`)
    for (const x of r.reports) console.log(' ', x.name, x.matched ? 'matched' : x.error || 'no match')
    assert.notEqual(r.stage, 'failed')
    if (r.result) {
      await act('search', { id: r.result.id })
      snap = await until(s => !s.catalog_loading, 'search', 30000)
      assert.ok(snap.last_search_query.includes(r.result.title))
      await act('clear-history')
      assert.equal((await state()).recognition.history.length, 0)
    }
    console.log('recording, stop and lookup ok')
  }
} finally {
  if (child.exitCode === null) {
    const closed = once(child, 'exit')
    child.kill()
    await closed
  }
  await rm(root, { recursive: true, force: true })
}
