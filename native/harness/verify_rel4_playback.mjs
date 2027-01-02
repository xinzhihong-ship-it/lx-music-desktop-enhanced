// LX_TEST_EXE=<player> node verify_rel4_playback.mjs [intent|waiting|reports|relocate ...]
// Two HTTP clients share a real player. Only the local WAV files below are used.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { mkdir, mkdtemp, rename, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const exe = resolve(process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url)))
const ids = tracks => tracks.map(t => t.id)
const current = p => p.current_track?.id
const receipt = s => s.jobs.find(j => j.state === 'undo')?.id
const stamp = ({ sound, intent, jump }) => ({ sound, intent, jump })

function silence() {
  const wav = Buffer.alloc(44 + 30 * 16000)
  wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8)
  wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
  wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28); wav.writeUInt16LE(2, 32)
  wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40)
  return wav
}

function device(base, who) {
  async function request(path, body) {
    const url = new URL('/api/' + path, base)
    url.searchParams.set('who', who)
    const r = await fetch(url, {
      signal: AbortSignal.timeout(15000),
      ...(body && { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }),
    })
    assert.equal(r.status, path === 'heard' ? 204 : 200, who + ' ' + path)
    if (r.status !== 204) return r.json()
  }
  const state = () => request('snapshot')
  const queue = () => request('queue')
  const heard = report => request('heard', report)
  const playback = async () => (await state()).playback
  async function until(label, done) {
    let p
    for (const end = performance.now() + 8000; performance.now() < end; await sleep(35)) {
      p = await playback()
      if (done(p)) return p
    }
    assert.fail(who + ' ' + label + ' ' + JSON.stringify([current(p), p.playing, p.position_ms, p.duration_sec, p.browser, p.list]))
  }
  async function command(cmd, fields) {
    const r = await request('command', { cmd, ...fields })
    assert.equal(r.ok, true, [who, cmd, fields?.action?.op, r.error].join(' '))
    return r.snapshot
  }
  const lists = (op, fields) => command('lists', { action: { op, ...fields } })
  const edit = (op, fields) => command('queue', { action: { op, ...fields } })
  const playing = (id, old) => until('new playback', p => current(p) === id && p.playing && p.browser.sound > old)
  async function play(track_id) {
    const old = (await playback()).browser.sound
    await command('play-track', { track_id })
    return playing(track_id, old)
  }
  async function seek(position_ms) {
    const old = (await playback()).browser.jump
    await command('seek-ms', { position_ms })
    return until('seek', p => p.browser.jump > old && p.position_ms >= position_ms)
  }
  async function toggle() {
    const old = await playback()
    await command('toggle-play')
    return until('pause/resume', p => p.playing !== old.playing && p.browser.intent > old.browser.intent)
  }
  async function remove(place, track_id) {
    const op = receipt(await edit('remove', { place, track_id }))
    assert.ok(op, who + ' must own the undo card')
    return op
  }
  async function undo(operation_id) {
    const s = await lists('undo', { operation_id })
    assert.equal(receipt(s), undefined)
    return s.playback
  }
  return { state, queue, heard, playback, until, command, lists, play, playing, seek, toggle, remove, undo }
}

async function run(test) {
  const root = await mkdtemp(join(process.env.LX_TEST_ROOT || tmpdir(), 'lx-playback-'))
  let child, closed
  try {
    const plugins = join(root, 'plugins'), old = join(root, 'old')
    await mkdir(plugins)
    await mkdir(old)
    const wav = silence()
    const paths = Array.from({ length: 5 }, (_, i) => join(i === 1 || i === 2 ? old : root, 'track' + i + '.wav'))
    for (const path of paths) await writeFile(path, wav)
    const env = {
      ...process.env, LX_NATIVE_DATA_DIR: root, LX_DOCKER: '1', LX_NULL_AUDIO: '1', LX_PROXY: '127.0.0.1:1',
      HOME: root, LOCALAPPDATA: root, APPDATA: root, XDG_CONFIG_HOME: root, XDG_CACHE_HOME: root,
      XDG_DATA_HOME: root, TMPDIR: root, TMP: root, TEMP: root,
    }
    delete env.LX_UPDATE_SOON
    child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins],
      { cwd: root, env, windowsHide: true, stdio: ['ignore', 'pipe', 'inherit'] })
    closed = new Promise(resolve => child.once('close', resolve))
    const base = await new Promise((resolve, reject) => {
      const output = createInterface({ input: child.stdout })
      const timer = setTimeout(() => reject(new Error('startup timeout')), 15000)
      output.on('line', line => {
        const address = line.match(/http:\/\/127\.0\.0\.1:\d+/)?.[0]
        if (address) { clearTimeout(timer); resolve(address) }
      })
      child.once('error', reject)
      output.once('close', () => { clearTimeout(timer); reject(new Error('player closed during startup')) })
    })
    const a = device(base, 'phone1'), b = device(base, 'phone2')
    const settings = { update: 'off', plugin_update: 'off', source_update: 'off', prepare_next: false, keep_tried: false, retries: 0 }
    await a.command('options', { action: { op: 'set', settings } })
    await a.command('set-volume', { volume: 0 })
    await a.command('set-playback-mode', { index: 1 })
    const tracks = ids((await a.command('import-local-paths', { paths })).tracks)
    assert.deepEqual([...tracks].sort(), paths.map(p => 'path:' + p).sort())
    assert.deepEqual(ids((await b.command('open-playlist', { playlist_id: 'local:all' })).tracks), tracks)
    await test({ a, b, tracks, old, root })
  } finally {
    if (child) { child.kill(); await closed }
    await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
  }
}

async function intent({ a, b, tracks }) {
  for (const action of ['seek-pause', 'pause', 'resume', 'seek', 'next']) {
    const start = await a.play(tracks[1])
    const op = await a.remove(1, tracks[1])
    const replacement = await b.playing(tracks[2], start.browser.sound)
    assert.equal(receipt(await b.state()), undefined)
    if (action.startsWith('seek')) await b.seek(9000)
    if (action.includes('pause') || action === 'resume') await b.toggle()
    if (action === 'resume') await b.toggle()
    if (action === 'next') {
      await b.command('next-track')
      await b.playing(tracks[3], replacement.browser.sound)
    }
    const before = await b.playback()
    await a.undo(op)
    for (const d of [a, b]) {
      const p = await d.playback(), q = await d.queue()
      const at = action === 'next' ? 3 : 2
      assert.deepEqual([ids(q.songs), q.now, p.list.at, current(p)], [tracks, at, at, tracks[at]], action)
      assert.deepEqual(stamp(p.browser), stamp(before.browser), action + ' must not restart or seek')
      assert.equal(p.playing, before.playing, action)
      if (action.startsWith('seek')) assert.ok(p.position_ms >= 9000 && p.position_ms < 11000, action)
      if (action === 'seek-pause') assert.equal(p.position_ms, before.position_ms)
    }
  }
}

async function waiting({ a, b, tracks }) {
  const pending = [tracks[4], tracks[0]]
  for (const change of ['none', 'pause', 'waiting-list', 'unrelated-undo']) {
    const favorite = { list_id: 'native:favorites', track_id: tracks[3] }
    if (change === 'unrelated-undo') await b.lists('put', { ...favorite, on: true })
    await a.play(tracks[1])
    const start = await a.seek(5000)
    await a.lists('queue', { track_ids: pending })
    assert.deepEqual(ids((await b.queue()).later), pending)
    const op = await a.remove(1, tracks[1])
    const interlude = await b.playing(pending[0], start.browser.sound)
    assert.deepEqual(ids((await b.queue()).later), pending.slice(1))
    if (change === 'pause') { await b.seek(9000); await b.toggle() }
    if (change === 'waiting-list') await b.lists('queue', { track_ids: [tracks[3]] })
    if (change === 'unrelated-undo') {
      const other = receipt(await b.lists('put', { ...favorite, on: false }))
      assert.ok(other)
      await b.undo(other)
      assert.equal((await b.state()).tracks.find(t => t.id === tracks[3]).liked, true)
      assert.deepEqual(ids((await b.queue()).later), pending.slice(1))
    }
    await a.undo(op)
    const resume = change === 'none' || change === 'unrelated-undo'
    const later = resume ? pending : change === 'pause' ? pending.slice(1) : [pending[1], tracks[3]]
    let p = resume
      ? await b.until('restored song and position', p => current(p) === tracks[1] && p.playing && p.position_ms >= 5000 && p.browser.sound > interlude.browser.sound)
      : await b.playback()
    assert.equal(current(p), resume ? tracks[1] : pending[0])
    if (change === 'pause') assert.deepEqual([p.playing, p.position_ms], [false, 9000])
    for (const d of [a, b]) {
      const q = await d.queue()
      assert.deepEqual([ids(q.songs), q.now, ids(q.later)], [tracks, resume ? 1 : null, later], change)
      assert.equal((await d.playback()).queue_count, later.length)
    }
    // Each waiting song once, then the original successor of the removed song.
    for (const id of [...later, tracks[2]]) {
      await b.command('next-track')
      p = await a.playing(id, p.browser.sound)
    }
    assert.deepEqual((await a.queue()).later, [])
  }
}

async function reports({ a, b, tracks }) {
  const old = stamp((await a.play(tracks[0])).browser)
  const fresh = stamp((await b.seek(9000)).browser)
  assert.equal(old.sound, fresh.sound)
  assert.equal(old.intent, fresh.intent)
  assert.ok(old.jump < fresh.jump)
  // Follow each stale report with a valid position marker in the same FIFO.
  // The marker omits the duration, so a corrupt value cannot be covered up.
  let position = 12
  async function ignore(bad, good, kind) {
    await a.heard({ ...bad, position: 1, duration: 71, sounding: true, ...kind })
    position += 2
    await b.heard({ ...good, position, sounding: false })
    const p = await b.until('worker acknowledged current jump', p => p.browser.sound !== good.sound || p.position_ms >= position * 1000)
    assert.deepEqual([stamp(p.browser), p.duration_sec, current(p), p.playing], [good, 30, tracks[0], true], JSON.stringify(kind))
  }
  await ignore(old, fresh, { ended: true })
  await ignore(old, fresh, { failed: true })
  await ignore(old, fresh, {})
  await ignore({ sound: old.sound, jump: old.jump }, fresh, { ended: true })
  await ignore({ sound: fresh.sound, intent: fresh.intent }, fresh, { failed: true })
  const stopped = await b.toggle()
  const paused = stamp(stopped.browser)
  // The paused page may have observed the decision before its media loaded.
  await a.heard({ ...paused, position: 0, duration: 1, sounding: false })
  const on = await b.toggle()
  assert.ok(on.position_ms >= stopped.position_ms, 'pause acknowledgement must not rewind playback')
  assert.equal(on.duration_sec, 30)
  const resumed = stamp(on.browser)
  await ignore(paused, resumed, { failed: true })
  await ignore(fresh, resumed, { ended: true })
  await ignore({ ...resumed, sound: old.sound - 1 }, resumed, { duration: 1 })
  await a.heard({ ...resumed, position: 30, ended: true })
  const next = await b.playing(tracks[1], resumed.sound)
  await b.command('set-auto-skip-on-error', { enabled: false })
  const sought = await b.seek(5000)
  await a.heard({ ...stamp(sought.browser), failed: true })
  const samples = await b.until('current failure retries as samples', p => p.browser.sound > next.browser.sound && current(p) === tracks[1])
  assert.equal(samples.browser.jump, 0)
  await a.heard({ sound: samples.browser.sound, failed: true })
  await b.until('second failure stops cleanly', p => !p.playing && !p.loading && p.browser.sound === 0)
  await a.play(tracks[2])
}

async function relocate({ a, b, tracks, old, root }) {
  const moved = join(root, 'moved')
  const removed = tracks.find(id => id.includes(old))
  await a.play(tracks.find(id => !id.includes(old)))
  const op = await a.remove(tracks.indexOf(removed), removed)
  await rename(old, moved)
  await b.lists('relocate', { track_id: removed, path: moved })
  await a.undo(op)
  const expected = tracks.map(id => id.replace(old, moved))
  assert.deepEqual(ids((await b.queue()).songs), expected, 'both removed and remaining paths follow the move')
  assert.deepEqual(ids((await a.state()).tracks), expected)
}

const tests = { intent, waiting, reports, relocate }
const names = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(tests)
for (const name of names) {
  assert.ok(Object.hasOwn(tests, name), name)
  try {
    await run(tests[name])
    console.log('PASS', name)
  } catch (error) {
    console.error('FAIL', name, error)
    process.exitCode = 1
  }
}
