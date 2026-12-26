// The key of a song: found by listening, with the place where it changes, corrected by hand, moved by
// the pitch, and handed to Auto-Tune. The files for Auto-Tune go to an empty home folder.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { existsSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const root = await mkdtemp(join(tmpdir(), 'lx-key-'))
for (const dir of ['plugins', 'home', 'music']) await mkdir(join(root, dir))
const rate = 22050, seconds = 90
const wav = Buffer.alloc(44 + rate * 2 * seconds)
wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8)
wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22); wav.writeUInt32LE(rate, 24)
wav.writeUInt32LE(rate * 2, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34)
wav.write('data', 36); wav.writeUInt32LE(rate * 2 * seconds, 40)
// I IV V I in G, from 0:50 on in A.
const chords = [[0, 4, 7], [5, 9, 12], [7, 11, 14], [0, 4, 7]]
for (let i = 0; i < rate * seconds; i++) {
  const t = i / rate, root = t < 50 ? 7 : 9
  const v = chords[Math.floor(t / 2) % 4].reduce((sum, n) => sum + Math.sin(2 * Math.PI * 261.63 * 2 ** ((root + n) / 12) * t), 0)
  wav.writeInt16LE(Math.round(v * 5000), 44 + i * 2)
}
const tune = join(root, 'music', '转调.wav')
await writeFile(tune, wav)

async function run(check) {
  const home = join(root, 'home')
  const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: join(home, 'Roaming'), LOCALAPPDATA: join(home, 'Local'), USERPROFILE: home, HOME: home }
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const post = async (path, body) => (await fetch(base + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const state = async () => (await fetch(base + '/api/snapshot')).json()
    const command = async (cmd, args = {}) => { const r = await post('/api/command', { cmd, ...args }); assert.equal(r.ok, true, r.error); return r.snapshot }
    const key = async (op, args = {}) => (await command('song-key', { action: { op, ...args } })).song_key
    const refused = async (op, args = {}) => { const r = await post('/api/command', { cmd: 'song-key', action: { op, ...args } }); assert.equal(r.ok, false, op); return r.error }
    const until = async (what, test, seconds = 30) => {
      let s
      for (let i = 0; i < seconds * 20; i++) { s = await state(); if (test(s)) return s; await sleep(50) }
      assert.fail(`${what}: ${s.status_message} ${JSON.stringify(s.song_key)}`)
    }
    const mcp = async args => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_song_key', arguments: args } })).result.content[0].text)
    await check({ state, command, key, refused, until, mcp })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}
const names = d => d.segments.map(s => s.name)
const told = async () => {
  const data = process.platform === 'darwin' ? join('Library', 'Application Support') : 'Roaming'
  const file = join(root, 'home', data, 'Antares', 'Auto-Key', 'Auto-Key.handoff')
  if (!existsSync(file)) return ''
  const text = await readFile(file, 'utf8')
  return [...text.matchAll(/val="(\d+)"/g)].map(m => m[1]).join()
}
const hears = async want => { for (let i = 0; i < 60; i++) { if (await told() === want) return; await sleep(50) } assert.equal(await told(), want) }

try {
  await run(async ({ state, command, key, refused, until, mcp }) => {
    await command('set-volume', { volume: 0 })
    await command('import-local-paths', { paths: [tune] })
    let s = await until('song', s => s.tracks.some(t => t.title.includes('转调')))
    await command('play-track', { track_id: s.tracks.find(t => t.title.includes('转调')).id })
    s = await until('key', s => s.song_key.segments.length > 0)
    let d = s.song_key
    assert.deepEqual(names(d), ['1=G 大调', '1=A 大调'])
    assert.deepEqual(d.segments.map(x => x.camelot), ['9B', '11B'])
    assert.ok(Math.abs(d.segments[1].at_ms - 50000) <= 6000, String(d.segments[1].at_ms))
    assert.equal(d.origin, 'analysis')
    console.log('two keys found, the second from', d.segments[1].at_ms / 1000)

    // Auto-Tune follows the song and the pitch.
    assert.equal(await told(), '')
    await key('set', { hand_over: true })
    await hears('7,0')
    await command('seek-ms', { position_ms: 70000 })
    await hears('9,0')
    s = await command('sound', { action: { op: 'pitch', percent: 112 } })
    s = await until('pitch', s => s.song_key.shift === 2)
    assert.deepEqual(names(s.song_key), ['1=A 大调', '1=B 大调'])
    assert.equal(s.song_key.segments[0].note, 7)
    await hears('11,0')
    await command('sound', { action: { op: 'pitch', percent: 100 } })
    await command('set-speed', { speed_percent: 150 })
    await sleep(300)
    assert.equal((await state()).song_key.shift, 0, 'the speed keeps the pitch')
    await command('set-speed', { speed_percent: 100 })
    console.log('Auto-Tune is told')

    // By hand.
    await key('open')
    d = await key('select', { index: 0 })
    d = await key('note', { note: 4, minor: true })
    assert.deepEqual([names(d), d.origin], [['Em 小调', '1=A 大调'], 'user'])
    d = await key('split', { at_ms: 20000 })
    assert.equal(d.selected, 1)
    d = await key('note', { note: 0, minor: false })
    d = await key('move', { at_ms: 21000 })
    assert.deepEqual(d.segments.map(x => [x.at_ms, x.note]).slice(0, 2), [[0, 4], [21000, 0]])
    assert.match(await refused('split', { at_ms: 21000 }), /开头/)
    assert.match(await refused('note', { note: 12, minor: false }), /11/)
    await refused('select', { index: 9 })
    await refused('move', { at_ms: 900000 })
    d = await key('remove', { index: 0 })
    assert.deepEqual([d.segments[0].at_ms, d.segments[0].note, d.segments.length], [0, 0, 2])
    // One key for all of it. The segments stay as they are.
    await key('restore')
    const parts = names((await until('analysed again', s => s.song_key.origin === 'analysis' && s.song_key.segments.length === 2)).song_key)
    d = await key('whole', { on: true })
    assert.ok(d.whole && d.segments.length === 1 && d.segments[0].at_ms === 0 && parts.includes(d.segments[0].name), JSON.stringify(d))
    assert.match(await refused('split', { at_ms: 20000 }), /整首/)
    d = await key('note', { note: 10, minor: true })
    assert.deepEqual([names(d), d.origin], [['Bbm 小调'], 'user'])
    await hears('10,1')
    await command('seek-ms', { position_ms: 5000 })
    await sleep(400)
    assert.equal(await told(), '10,1', 'the same everywhere')
    d = await key('whole', { on: false })
    assert.deepEqual([names(d), d.origin, d.own, d.auto], [['Bbm 小调'], 'user', true, false], 'set by hand stays by hand')
    d = await key('whole', { on: true })
    assert.deepEqual(names(d), ['Bbm 小调'], 'the own choice is kept')
    assert.deepEqual([d.own, d.auto], [true, false])
    d = await key('use', { own: false })
    assert.ok(parts.includes(names(d)[0]) && d.origin === 'analysis' && d.own && d.auto, JSON.stringify(d))
    d = await key('use', { own: true })
    assert.deepEqual([names(d), d.origin], [['Bbm 小调'], 'user'], 'back to the own choice')
    await key('restore')
    s = await until('the found one', s => s.song_key.origin === 'analysis' && s.song_key.segments.length === 1)
    assert.ok(parts.includes(s.song_key.segments[0].name))
    d = await key('whole', { on: false })
    assert.deepEqual([names(d), d.origin, d.own], [parts, 'analysis', false])
    // Switched to by hand, what was found is the beginning. All of it from the segments of the user.
    d = await key('use', { own: true })
    assert.deepEqual([names(d), d.origin, d.own, d.auto], [parts, 'user', true, false])
    await key('select', { index: 0 })
    await key('note', { note: 1, minor: false })
    await key('select', { index: 1 })
    await key('note', { note: 3, minor: false })
    d = await key('whole', { on: true })
    assert.deepEqual([names(d), d.origin], [['1=Db 大调'], 'user'])
    await hears('1,0')
    d = await key('use', { own: false })
    assert.ok(parts.includes(names(d)[0]) && d.origin === 'analysis')
    await key('restore')
    await key('whole', { on: false })
    await command('seek-ms', { position_ms: 70000 })
    await key('open')
    await key('select', { index: 0 })
    d = await key('note', { note: 0, minor: false })
    assert.equal(d.segments.length, 2)
    console.log('one key for the whole song')
    const seen = await mcp({ op: 'status' })
    assert.equal(seen.now.name, '1=A 大调')
  })
  await run(async ({ state, command, key, until }) => {
    let s = await until('kept', s => s.song_key.segments.length === 2)
    assert.deepEqual([s.song_key.origin, s.song_key.segments[0].note, s.song_key.hand_over], ['user', 0, true])
    // Played again it is still by hand, nobody listens, and Auto-Tune gets it.
    await command('play-track', { track_id: s.tracks.find(t => t.title.includes('转调')).id })
    await command('seek-ms', { position_ms: 5000 })
    await hears('0,0')
    await sleep(2500)
    s = await state()
    assert.deepEqual([s.song_key.origin, s.song_key.busy, s.song_key.auto, s.song_key.segments[0].note], ['user', false, false, 0])
    // Both stay, and one of them counts. Listening again takes nothing away.
    assert.equal((await key('use', { own: false })).segments[0].note, 7)
    assert.equal((await key('use', { own: true })).segments[0].note, 0)
    await key('listen')
    s = await until('heard once more', s => s.song_key.auto && s.song_key.segments.length === 2)
    assert.deepEqual([names(s.song_key), s.song_key.own], [['1=G 大调', '1=A 大调'], true])
    assert.equal((await key('use', { own: true })).segments[0].note, 0)
    await key('restore')
    s = await until('heard again', s => s.song_key.origin === 'analysis')
    assert.deepEqual(names(s.song_key), ['1=G 大调', '1=A 大调'])
    s = await command('toggle-plugin', { plugin_id: 'audio.song-key' })
    assert.deepEqual([s.song_key.enabled, s.song_key.segments.length], [false, 0])
    console.log('own keys last, and go again')
  })
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
}
