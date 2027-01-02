// Keyboard shortcuts end to end: changing, conflicts, what they do, restart, MCP.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)
const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }

async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const post = async(path, body) => (await fetch(web + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const command = (cmd, args = {}) => post('/api/command', { cmd, ...args })
    const keys = (op, args = {}) => command('hotkeys', { action: { op, ...args } })
    const ok = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return r.snapshot }
    const fails = async(promise, text) => { const r = await promise; assert.equal(r.ok, false); assert.match(r.error, text) }
    const state = async() => (await fetch(web + '/api/snapshot')).json()
    const mcp = async args => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_hotkeys', arguments: args } })).result.content[0].text)
    await check({ web, state, command, keys, ok, fails, mcp })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}
const of = (s, action) => s.hotkeys.list.find(h => h.action === action)
// Ten seconds of silence.
const wav = Buffer.alloc(44 + 160000)
wav.write('RIFF', 0); wav.writeUInt32LE(160036, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(160000, 40)

// The keys of the window are with Command on a Mac, as in every program there.
const usual = key => process.platform === 'darwin' ? key.replace('ctrl+', 'win+') : key
try {
  const music = join(root, 'music')
  await mkdir(music)
  for (const n of ['a', 'b', 'c']) await writeFile(join(music, n + '.wav'), wav)

  await run(async({ state, command, keys, ok, fails, mcp }) => {
    let s = await state()
    assert.deepEqual([s.hotkeys.local_on, s.hotkeys.global_on, s.hotkeys.media, s.hotkeys.list.length], [true, false, true, 21])
    assert.deepEqual([of(s, 'next').local, of(s, 'next').global], [usual('ctrl+right'), 'ctrl+alt+right'])

    // One key, one action.
    s = await ok(keys('set', { scope: 'local', action: 'mute', key: 'Mod+ArrowRight' }))
    assert.deepEqual([of(s, 'next').local, of(s, 'mute').local], ['', usual('ctrl+right')])
    assert.match(s.status_message, /下一首.*静音/)
    s = await ok(keys('set', { scope: 'local', action: 'mute' }))
    assert.equal(of(s, 'mute').local, '')
    await fails(keys('set', { scope: 'global', action: 'mute', key: 'm' }), /Ctrl|⌃/)
    await fails(keys('set', { scope: 'global', action: 'mute', key: 'ctrl+?' }), /无效/)
    await fails(keys('set', { scope: 'global', action: 'x', key: 'ctrl+m' }), /没有/)
    s = await ok(keys('set', { scope: 'global', action: 'volume-up', key: 'ctrl+shift+f9' }))
    s = await ok(keys('enable', { scope: 'global', on: true }))
    s = await ok(keys('taken', { actions: ['volume-up'] }))
    assert.equal(of(s, 'volume-up').taken, true)

    // What they do.
    await ok(command('set-volume', { volume: 50 }))
    s = await ok(keys('press', { action: 'volume-up' }))
    assert.equal(s.playback.volume, 54)
    for (let i = 0; i < 20; i++) s = await ok(keys('press', { action: 'volume-down' }))
    assert.equal(s.playback.volume, 0)
    assert.equal((await ok(keys('press', { action: 'mute' }))).playback.muted, true)
    assert.equal((await ok(keys('press', { action: 'mute' }))).playback.muted, false)
    await fails(keys('press', { action: 'close' }), /窗口/)
    s = await ok(keys('press', { action: 'lyric-lock' }))
    assert.equal(s.desktop_lyric.locked, true)

    await ok(command('import-local-paths', { paths: [music] }))
    for (let i = 0; i < 100 && (s = await state()).tracks.length !== 3; i++) await sleep(50)
    assert.equal(s.tracks.length, 3)
    await ok(command('play-track', { track_id: s.tracks[0].id }))
    for (let i = 0; i < 100 && !((s = await state()).playback.playing && s.playback.position_ms > 200); i++) await sleep(50)
    const first = s.playback.current_track.id
    s = await ok(keys('press', { action: 'seek-forward' }))
    assert.ok(s.playback.position_ms >= 5000 && s.playback.position_ms < 7500, String(s.playback.position_ms))
    s = await ok(keys('press', { action: 'seek-back' }))
    assert.ok(s.playback.position_ms < 2500, String(s.playback.position_ms))
    // Back-to-back seeks can finish on the audio thread after the next key
    // was pressed. An older report cannot change the next key's starting point.
    for (let round = 0; round < 12; round++) {
      await ok(command('seek-ms', { position_ms: 300 }))
      s = await ok(keys('press', { action: 'seek-forward' }))
      assert.ok(s.playback.position_ms >= 5000 && s.playback.position_ms < 7500, 'forward ' + s.playback.position_ms)
      s = await ok(keys('press', { action: 'seek-back' }))
      assert.ok(s.playback.position_ms < 2500, 'back ' + s.playback.position_ms)
    }
    await ok(keys('press', { action: 'love' }))
    s = await ok(keys('press', { action: 'love' }))
    const liked = () => s.playlists.find(l => l.name === '我喜欢').count
    assert.equal(liked(), 1)
    s = await ok(keys('press', { action: 'unlove' }))
    assert.equal(liked(), 0)
    s = await ok(keys('press', { action: 'dislike' }))
    assert.equal(s.disliked_count, 1)
    const now = s.playback.current_track.id
    assert.notEqual(now, first)

    const seen = await mcp({ op: 'set', scope: 'local', action: 'love', key: 'ctrl+d' })
    assert.equal(seen.hotkeys.list.find(h => h.action === 'love').local, 'ctrl+d')
  })
  await run(async({ state, command, keys, ok, fails }) => {
    let s = await state()
    assert.deepEqual([of(s, 'love').local, of(s, 'next').local, of(s, 'prev').local, of(s, 'volume-up').global, s.hotkeys.global_on], ['ctrl+d', '', usual('ctrl+left'), 'ctrl+shift+f9', true])
    s = await ok(keys('reset'))
    assert.deepEqual([of(s, 'love').local, of(s, 'next').local, s.hotkeys.global_on], ['', usual('ctrl+right'), false])
    await ok(command('toggle-plugin', { plugin_id: 'integration.tray-hotkeys' }))
    await fails(keys('press', { action: 'mute' }), /停用/)
  })
  console.log('hotkeys ok')
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 })
}
