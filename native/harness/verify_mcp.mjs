// MCP follows successful user actions. Readers, invalid targets and a refused or failed change leave it alone.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdir, mkdtemp, rename, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-mcp-')), plugins = join(root, 'plugins')
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const local = 'local:all', liked = 'native:favorites', trial = 'native:default'
const phone = 'phone1', reader = 'reader2'
let child
try {
  await mkdir(plugins)
  const silence = Buffer.alloc(44 + 16000)
  silence.write('RIFF'); silence.writeUInt32LE(silence.length - 8, 4); silence.write('WAVEfmt ', 8)
  silence.writeUInt32LE(16, 16); silence.writeUInt16LE(1, 20); silence.writeUInt16LE(1, 22)
  silence.writeUInt32LE(8000, 24); silence.writeUInt32LE(16000, 28); silence.writeUInt16LE(2, 32)
  silence.writeUInt16LE(16, 34); silence.write('data', 36); silence.writeUInt32LE(silence.length - 44, 40)
  const paths = ['first.wav', 'second.wav'].map(name => join(root, name))
  for (const path of paths) await writeFile(path, silence)
  child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], {
    env: { ...process.env, LX_NATIVE_DATA_DIR: root, HOME: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true
  })
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const web = String(line).match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const get = async who => (await fetch(web + '/api/snapshot?who=' + who)).json()
  const post = async (path, body) => (await fetch(web + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
  const command = async (who, cmd, args, success = true) => {
    const r = await post('/api/command?who=' + who, { cmd, ...args })
    assert.equal(r.ok, success, r.error || cmd)
    return r.snapshot
  }
  const rpc = async (method, params = {}) => (await post('/mcp', { jsonrpc: '2.0', id: 1, method, params })).result
  const call = async (name, args, error) => {
    const r = await rpc('tools/call', { name, arguments: args })
    const text = r.content[0].text
    assert.equal(!!r.isError, !!error, `${name} ${JSON.stringify(args)}: ${text.slice(0, 180)}`)
    if (error) return assert.match(text, error)
    return JSON.parse(text)
  }
  const lists = (args, error) => call('lx_lists', args, error)
  const current = async (who, list) => {
    const r = await lists({ op: 'status' })
    assert.deepEqual([r.who, r.on_screen], [who, list])
  }
  const undo = r => r.jobs.find(j => j.state === 'undo')?.id
  const counts = r => [liked, trial].map(id => r.playlists.find(l => l.id === id).count)
  const properties = (await rpc('tools/list')).tools.find(t => t.name === 'lx_lists').inputSchema.properties
  for (const key of ['who', 'expected_list_id', 'list_id', 'operation_id', 'confirmation']) assert.ok(properties[key], key)
  assert.ok(properties.op.enum.includes('open') && properties.op.enum.includes('undo'))

  const imported = await command('', 'import-local-paths', { paths })
  const [first, second] = imported.tracks.map(t => t.id)
  assert.ok(first && second && first !== second)
  for (const list_id of [liked, trial]) await command('', 'lists', { action: { op: 'add', list_id, track_ids: [first, second] } })
  await command(phone, 'open-playlist', { playlist_id: liked })
  await current(phone, liked)
  assert.equal((await get(reader)).active_playlist_id, local)
  await current(phone, liked)
  const state = await call('lx_get_state', { who: '' })
  assert.deepEqual([state.who, state.active_playlist.id, state.screens.sort()], ['', local, ['', phone, reader].sort()])
  assert.equal((await lists({ op: 'status', who: reader })).on_screen, local)
  assert.equal(JSON.parse((await rpc('resources/read', { uri: 'lx://state' })).contents[0].text).active_playlist_id, liked)

  // Both a successful preflight and a rejected follow-up must be harmless.
  const remove = { who: reader, op: 'remove', track_ids: [first] }
  await command(reader, 'lists', { action: { op: 'ask-remove', track_ids: [first] } })
  await current(phone, liked)
  await lists(remove, /user_agreed/)
  await current(phone, liked)
  await command(reader, 'play-track', { track_id: 'gone' }, false)
  await current(phone, liked)
  await call('lx_play_control', { who: reader, action: 'play_track', track_id: 'gone' }, /歌曲/)
  await call('lx_switch_plugin', { who: reader, plugin_id: 'unknown.plugin' }, /插件/)
  await call('lx_apply_preset', { who: reader, preset_id: 'unknown.preset' }, /预设/)
  await current(phone, liked)
  await lists({ who: reader, op: 'clear', list_id: trial }, /user_agreed/)
  await lists({ ...remove, list_id: 'native:missing', user_agreed: true }, /list_id/)
  await lists({ ...remove, list_id: trial, expected_list_id: liked, user_agreed: true }, /expected_list_id/)
  await lists({ op: 'place', who: reader, list_id: trial, track_ids: [first], position: 1 }, /list_id/)
  for (const who of ['bad id', 'x'.repeat(33), null, 7, 'unknown']) await lists({ op: 'local', who }, /who/)
  for (const list_id of [null, '', 2, 'native:missing']) await lists({ op: 'open', who: reader, list_id }, /list_id/)
  await call('lx_play_queue', { who: reader, op: 'play-all', list_id: 123 }, /list_id/)
  await current(phone, liked)
  assert.deepEqual(counts(await get('')), [2, 2])
  assert.ok(!(await call('lx_get_state', {})).screens.includes('unknown'))

  // A source guard and a destination are separate. Both devices remove a song from a named list.
  await lists({ op: 'open', who: reader, list_id: trial, expected_list_id: local })
  await current(reader, trial)
  assert.equal((await get(phone)).active_playlist_id, liked)
  const a = await lists({ ...remove, who: phone, list_id: trial, expected_list_id: liked })
  assert.deepEqual(counts(a), [2, 1])
  await current(phone, liked)
  const b = await lists({ ...remove, track_ids: [second], list_id: liked, expected_list_id: trial })
  assert.deepEqual(counts(b), [1, 1])
  const one = undo(a), two = undo(b)
  assert.ok(one && two && one !== two)
  assert.equal(undo(await call('lx_get_state', { who: phone })), one)
  await lists({ op: 'undo', who: phone }, /operation_id/)
  await lists({ op: 'undo', who: phone, operation_id: two }, /operation_id/)
  await lists({ op: 'undo', operation_id: one }, /operation_id/)
  await current(reader, trial)
  assert.deepEqual(counts(await lists({ op: 'undo', who: phone, operation_id: one })), [1, 2])
  await lists({ op: 'undo', who: phone, operation_id: one }, /operation_id/)
  assert.deepEqual(counts(await lists({ op: 'undo', who: reader, operation_id: two })), [2, 2])

  // Confirm the actual question, never a second preview during a destructive call.
  const mix = (await command(phone, 'create-playlist', { name: 'mix2' })).playlists.find(l => l.name === 'mix2').id
  await command(phone, 'open-playlist', { playlist_id: liked })
  const question = { ...remove, op: 'ask-remove', list_id: local }
  const preview = await lists(question)
  assert.ok(preview.confirmation)
  assert.doesNotMatch(preview.message, /mix2/)
  await current(phone, liked)
  await lists({ op: 'add', who: phone, list_id: mix, track_ids: [first] })
  const agree = { ...remove, list_id: local, user_agreed: true }
  await lists(agree, /confirmation/)
  await lists({ ...agree, confirmation: preview.confirmation }, /歌单已变化/)
  await current(phone, liked)
  assert.deepEqual(counts(await get(phone)), [2, 2])
  assert.equal((await get(phone)).playlists.find(l => l.id === mix).count, 1)
  const fresh = await lists(question)
  assert.match(fresh.message, /mix2/)
  assert.notEqual(fresh.confirmation, preview.confirmation)
  const approved = { ...agree, confirmation: fresh.confirmation }
  await lists({ ...approved, user_agreed: false }, /user_agreed/)
  await lists({ ...approved, who: phone }, /歌单已变化/)
  const taken = await lists(approved)
  assert.deepEqual(counts(taken), [1, 1])
  assert.equal(taken.playlists.find(l => l.id === mix).count, 0)
  assert.deepEqual(counts(await lists({ op: 'undo', who: reader, operation_id: undo(taken) })), [2, 2])
  await lists(approved, /歌单已变化/)
  console.log('MCP local confirmation race, issuer and replay ok')

  // A batch of new readers cannot evict the last user or the window. An evicted id cannot act or undo.
  const stale = undo(await lists({ ...remove, list_id: trial }))
  assert.ok(stale)
  await call('lx_play_control', { action: 'volume', volume: 35, who: phone, expected_list_id: liked })
  for (let i = 0; i < 15; i++) await get('guest' + i)
  await current(phone, liked)
  await lists({ op: 'local', who: reader }, /who/)
  assert.ok(!undo(await get(reader)))
  await lists({ op: 'undo', who: reader, operation_id: stale }, /operation_id/)
  await current(phone, liked)
  assert.equal((await lists({ op: 'status', who: '' })).on_screen, local)

  // A failed background search does not take the screen. A successful one returns the final result.
  const path = join(root, 'moved.wav')
  await rename(paths[0], path)
  const track_id = imported.tracks.find(t => t.id.endsWith('first.wav')).id
  const relocate = { op: 'relocate', who: '', track_id, expected_list_id: local }
  await lists({ ...relocate, path: join(root, 'absent.wav') }, /文件/)
  await current(phone, liked)
  const moved = await lists({ ...relocate, path })
  assert.match(moved.message, /已重新定位/)
  await current('', local)
  assert.ok((await get('')).tracks.some(t => t.id.endsWith('moved.wav')))
  console.log('MCP screens, list guards, undo and relocation ok')
} finally {
  if (child?.pid && child.exitCode === null && child.signalCode === null) {
    child.kill()
    await once(child, 'exit')
  }
  await rm(root, { recursive: true, force: true, maxRetries: 5 })
}
