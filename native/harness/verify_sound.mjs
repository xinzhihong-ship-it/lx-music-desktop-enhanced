// Sound effects through the release build: settings, own presets, plugin switches, restarts, and
// a song that goes on playing while everything is changed. What is heard is checked by the unit
// tests in lx-runtime/src/sound.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-sound-'))
await mkdir(join(root, 'plugins'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))

const rate = 44100, seconds = 40
const wav = Buffer.alloc(44 + rate * 4 * seconds)
wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8)
wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(2, 22); wav.writeUInt32LE(rate, 24)
wav.writeUInt32LE(rate * 4, 28); wav.writeUInt16LE(4, 32); wav.writeUInt16LE(16, 34)
wav.write('data', 36); wav.writeUInt32LE(rate * 4 * seconds, 40)
for (let i = 0; i < rate * seconds * 2; i++) wav.writeInt16LE(Math.round(Math.sin(i * 0.03) * 9000), 44 + i * 2)
const tune = join(root, '测试 - 音效.wav')
await writeFile(tune, wav)

async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const post = async (path, body) => (await fetch(base + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const state = async () => (await fetch(base + '/api/snapshot')).json()
    const cmd = async (cmd, args = {}, ok = true) => {
      const r = await post('/api/command', { cmd, ...args })
      assert.equal(r.ok, ok, `${cmd} ${JSON.stringify(args)} ${r.error}`)
      return ok ? r.snapshot : r.error
    }
    const sound = async (op, args = {}, ok) => {
      const r = await cmd('sound', { action: { op, ...args } }, ok)
      return r.sound ?? r
    }
    const mcp = async args => {
      const r = await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_sound', arguments: args } })
      return JSON.parse(r.result.content[0].text)
    }
    await check({ state, cmd, sound, mcp })
  } finally {
    const closed = once(child, 'exit')
    child.kill()
    await closed
  }
}

try {
  await run(async ({ state, cmd, sound, mcp }) => {
    let v = (await state()).sound
    assert.equal(v.engine, 'all')
    assert.equal(v.equalizer.curve, 'flat')
    assert.equal(v.equalizer.curves.length, 10)
    assert.equal(v.rooms.list.length, 13)
    assert.deepEqual([v.rooms.active, v.surround.on, v.pitch.percent, v.pitch.keep], ['', false, 100, true])

    v = await sound('curve', { id: '摇滚' })
    assert.deepEqual(v.equalizer.bands, [7, 6, 2, 1, -3, -4, 2, 1, 4, 5])
    v = await sound('band', { index: 9, gain: 99 })
    assert.equal(v.equalizer.bands[9], 15)
    assert.equal(v.equalizer.curve, '')
    await sound('band', { index: 10, gain: 1 }, false)
    await sound('save-curve', { name: '流行' }, false)
    await sound('save-curve', { name: '  ' }, false)
    v = await sound('save-curve', { name: '我的低频 & <b>' })
    assert.equal(v.equalizer.curve, 'own:我的低频 & <b>')
    await sound('remove-curve', { id: 'pop' }, false)
    // The older command and list still work.
    const old = await cmd('set-eq-preset', { index: 1 })
    assert.equal(old.eq_presets[1], '流行')
    assert.equal(old.playback.active_eq_preset, 1)

    await sound('levels', { dry: 100 }, false)
    v = await sound('room', { id: 's2_r4_bd' })
    assert.deepEqual([v.rooms.dry, v.rooms.wet, v.rooms.changed], [180, 90, false])
    v = await sound('levels', { wet: 9000 })
    assert.deepEqual([v.rooms.dry, v.rooms.wet, v.rooms.changed], [180, 500, true])
    v = await sound('save-room', { name: '大教堂' })
    assert.equal(v.rooms.active, 'own:大教堂')
    v = await sound('surround', { on: true, distance: 0, turn: 200 })
    assert.deepEqual([v.surround.on, v.surround.distance, v.surround.turn], [true, 1, 36])
    v = await sound('pitch', { percent: 10 })
    assert.equal(v.pitch.percent, 50)
    v = await mcp({ op: 'pitch', percent: 120 })
    assert.equal(v.pitch.percent, 120)
    assert.equal((await mcp({ op: 'status' })).rooms.active, 'own:大教堂')
    console.log('settings, own presets, limits and MCP')

    for (const id of ['dsp.equalizer', 'dsp.rooms', 'dsp.surround', 'dsp.pitch']) {
      const off = (await cmd('toggle-plugin', { plugin_id: id })).sound
      const part = off[{ 'dsp.equalizer': 'equalizer', 'dsp.rooms': 'rooms' }[id] ?? id.slice(4)]
      assert.equal(part.enabled, false, id)
    }
    await sound('curve', { id: 'pop' }, false)
    await sound('pitch', { percent: 100 }, false)
    for (const id of ['dsp.equalizer', 'dsp.rooms', 'dsp.surround', 'dsp.pitch']) await cmd('toggle-plugin', { plugin_id: id })
    console.log('each effect is a plugin of its own')

    await cmd('set-muted', { muted: true })
    await cmd('import-local-paths', { paths: [tune] })
    let song
    for (const end = Date.now() + 8000; !song?.id.startsWith('path:');) {
      assert.ok(Date.now() < end, 'import')
      await sleep(100)
      song = (await state()).tracks[0]
    }
    await cmd('play-track', { track_id: song.id })
    const position = async () => {
      const s = await state()
      return s.playback.position_ms
    }
    for (const end = Date.now() + 8000; await position() < 500;) {
      assert.ok(Date.now() < end, 'song did not start: ' + (await state()).status_message)
      await sleep(100)
    }
    const from = await position(), began = Date.now()
    const steps = [['room', { id: 'telephone' }], ['pitch', { percent: 80 }], ['curve', { id: 'subwoofer' }], ['room', { id: '' }], ['surround', { on: false }], ['room', { id: 'feedback_spring' }], ['pitch', { percent: 130 }]]
    for (const [op, args] of steps) {
      await sound(op, args)
      await sleep(250)
    }
    const played = await position() - from, passed = Date.now() - began
    assert.ok(Math.abs(played - passed) < 400, `played ${played} of ${passed} ms`)
    await cmd('seek-ms', { position_ms: 30000 })
    await cmd('set-speed', { speed_percent: 200 })
    await sleep(1000)
    assert.ok(Math.abs(await position() - 32000) < 600, `after the jump: ${await position()}`)
    console.log('plays on through every change')
    await sleep(700)
  })
  await run(async ({ state, sound }) => {
    let v = (await state()).sound
    assert.equal(v.equalizer.curve, 'subwoofer')
    assert.deepEqual([v.rooms.active, v.pitch.percent, v.surround.on], ['feedback_spring', 130, false])
    v = await sound('remove-curve', { id: 'own:我的低频 & <b>' })
    assert.equal(v.equalizer.curves.length, 10)
    v = await sound('reset')
    assert.deepEqual([v.equalizer.curve, v.rooms.active, v.pitch.percent], ['flat', '', 100])
    assert.equal(v.rooms.list.at(-1).name, '大教堂')
    console.log('kept after a restart; reset keeps own presets')
  })
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 })
}
