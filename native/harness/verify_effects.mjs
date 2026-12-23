// End-to-end check of the VST3 rack through the release build.
// LX_VST3_TEST_FOLDER: absolute folder with stereo effects. Without it only the empty rack is checked.
import assert from 'node:assert/strict'
import { spawn, execFileSync } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-effects-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const folder = process.env.LX_VST3_TEST_FOLDER
const plugins = join(root, 'plugins')
await mkdir(plugins)
// Windows restores CommonProgramFiles for child processes, so the system folder is scanned as well.
const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }
const helpers = () => process.platform === 'win32'
  ? (execFileSync('tasklist', ['/FI', 'IMAGENAME eq lx-vst3-host.exe', '/NH']).toString().match(/lx-vst3-host/g) || []).length : 0

async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async () => (await fetch(base + '/api/snapshot')).json()
    const command = async (cmd, args = {}, ok = true) => {
      const reply = await (await fetch(base + '/api/command', {
        method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }),
      })).json()
      assert.equal(reply.ok, ok, `${cmd} ${reply.error}`)
      return reply.snapshot ?? reply
    }
    const until = async (test, hint, ms = 30000) => {
      const end = Date.now() + ms
      let snap
      do {
        snap = await state()
        if (test(snap)) return snap
        await sleep(120)
      } while (Date.now() < end)
      assert.fail(`${hint}: ${JSON.stringify({ ...snap.effects, plugins: undefined })} ${snap.status_message}`)
    }
    const effect = (op, args = {}, ok = true) => command('vst3', { action: { op, ...args } }, ok)
    await check({ base, state, command, until, effect })
  } finally {
    if (child.exitCode === null) {
      const closed = once(child, 'exit')
      child.kill()
      await closed
    }
  }
}

await run(async ({ base, state, effect, command }) => {
  const { effects } = await state()
  assert.equal(effects.enabled, true)
  assert.equal(effects.supported, true)
  await effect('add', { path: 'C:/Windows/System32/user32.dll' }, false)
  await effect('add-folder', { path: 'relative' }, false)
  const evil = await fetch(base + '/api/command', { method: 'POST', headers: { Origin: 'https://evil.test' }, body: '{"cmd":"toggle-play"}' })
  assert.equal(evil.status, 403)
  const off = await command('toggle-plugin', { plugin_id: 'dsp.vst3-bridge' })
  assert.equal(off.effects.enabled, false)
  await effect('scan', {}, false)
  await command('toggle-plugin', { plugin_id: 'dsp.vst3-bridge' })
  console.log('empty rack, plugin switch and request origin ok')
})

if (folder) {
  const before = helpers()
  let ids
  await run(async ({ state, effect, command, until }) => {
    await effect('add-folder', { path: folder })
    let snap = await until(s => !s.effects.scanning && s.effects.plugins.length, 'scan', 180000)
    const usable = snap.effects.plugins.filter(p => !p.error)
    console.log(`scan found ${usable.length} usable, ${snap.effects.plugins.length - usable.length} failed`)
    assert.ok(usable.length)
    const pick = usable.find(p => /Pro-L/.test(p.name)) || usable[0]
    const second = usable.find(p => p !== pick) || pick
    snap = await effect('add', { path: pick.path })
    snap = await effect('add', { path: second.path })
    ids = snap.effects.slots.map(s => s.id)
    snap = await effect('move', { id: ids[1], delta: -1 })
    ids.reverse()
    assert.deepEqual(snap.effects.slots.map(s => s.id), ids)

    if (process.argv.includes('--audio')) {
      await command('set-volume', { volume: 0 })
      await command('play-track', { track_id: snap.tracks[0].id })
      await until(s => s.effects.active && s.playback.playing && s.playback.position_ms > 1500, 'effects while playing')
      snap = await state()
      console.log(`playing through ${snap.effects.slots.map(s => s.name).join(' > ')}, latency ${snap.effects.latency_ms.toFixed(1)} ms`)
      await command('seek-ms', { position_ms: 9000 })
      await until(s => s.playback.position_ms > 9200 && s.playback.position_ms < 11000, 'seek')
      await effect('enable', { id: ids[0], enabled: false })
      await until(s => s.effects.active && !s.effects.loading, 'bypass one')
      await effect('enable', { id: ids[1], enabled: false })
      await until(s => !s.effects.active && s.playback.playing, 'direct path')
      assert.equal(helpers(), before, 'helper stops with an empty chain')
      await effect('enable', { id: ids[1], enabled: true })
      await command('seek-ms', { position_ms: 1000 })
      await until(s => s.effects.active && s.playback.playing, 'reload')
      assert.equal(before, 0, 'close other VST3 helpers before the crash test')
      execFileSync('taskkill', ['/F', '/IM', 'lx-vst3-host.exe'])
      snap = await until(s => s.effects.error, 'crash notice')
      const at = snap.playback.position_ms
      await until(s => s.playback.playing && s.playback.position_ms > at + 800, 'playback survives a plugin crash')
      await effect('enable', { id: ids[0], enabled: true })
      await until(s => s.effects.active, 'recover')
      await until(s => s.playback.current_track.id === snap.tracks[1].id && s.playback.playing, 'natural end advances')
      console.log('seek, bypass, crash fallback, recovery and next track ok')
    }
  })
  await sleep(600)
  assert.equal(helpers(), before, 'helper exits with the player')
  await run(async ({ state, effect }) => {
    const { effects } = await state()
    assert.deepEqual(effects.slots.map(s => s.id), ids)
    for (const id of ids) await effect('remove', { id })
    assert.equal((await state()).effects.slots.length, 0)
    console.log('chain survives a restart')
  })
}
if (process.env.LX_KEEP) console.log(root, await readdir(root))
else await rm(root, { recursive: true, force: true })
