// LX_TEST_EXE=<player> node verify_repair.mjs. Each group gets a fresh library and a real HTTP player.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { access, mkdir, mkdtemp, rename, rm, truncate, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const exe = resolve(process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url)))
const local = 'local:all', love = 'native:favorites', history = 'native:history', later = 'native:queue'
const ids = songs => songs.map(t => t.id)
const count = (s, id) => s.playlists.find(l => l.id === id)?.count
const current = s => s.playback.current_track?.id
const cards = s => s.jobs.filter(j => j.state === 'undo')
const fileId = path => 'path:' + path

async function silence(path, seconds = 20, fmt = 12) {
  const wav = Buffer.alloc(44 + seconds * 16000)
  wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16)
  wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22); wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28)
  wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40)
  await mkdir(dirname(path), { recursive: true })
  if (fmt === 12) return writeFile(path, wav)
  // Keep RIFF and the WAV payload intact, shifting fmt with a legal JUNK chunk.
  const junk = Buffer.alloc(fmt - 12)
  junk.write('JUNK'); junk.writeUInt32LE(junk.length - 8, 4)
  wav.writeUInt32LE(wav.length - 8 + junk.length, 4)
  await writeFile(path, Buffer.concat([wav.subarray(0, 12), junk, wav.subarray(12)]))
}

function device(base, who) {
  async function request(path, body) {
    const url = new URL('/api/' + path, base)
    url.searchParams.set('who', who)
    const res = await fetch(url, {
      signal: AbortSignal.timeout(15000),
      ...(body && { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }),
    })
    assert.ok(res.ok, who + ' ' + path + ' HTTP ' + res.status)
    return res.json()
  }
  const state = () => request('snapshot')
  const queue = () => request('queue')
  async function until(what, test) {
    const deadline = performance.now() + 10000
    let s
    do {
      s = await state()
      if (test(s)) return s
      await sleep(60)
    } while (performance.now() < deadline)
    assert.fail(who + ' ' + what + ' ' + JSON.stringify({
      list: s.active_playlist_id, filter: s.playlist_filter, songs: ids(s.tracks), current: current(s),
      playing: s.playback.playing, queue: s.playback.list, jobs: s.jobs, status: s.status_message,
    }))
  }
  async function ok(cmd, args) {
    const reply = await request('command', { cmd, ...args })
    assert.equal(reply.ok, true, [who, cmd, args?.action?.op, reply.error].join(' '))
    return reply.snapshot
  }
  const action = (op, args) => ({ action: { op, ...args } })
  const lists = (op, args) => ok('lists', action(op, args))
  const edit = (op, args) => ok('queue', action(op, args))
  const ask = (op, args) => request('command', { cmd: 'lists', ...action(op, args) })
  async function removeLocal(track_ids, list_id) {
    const target = { track_ids, list_id }
    const r = await ask('ask-remove', target)
    assert.equal(r.ok, true, r.error)
    assert.ok(r.confirmation, 'every local removal needs its own receipt')
    return lists('remove', { ...target, confirmation: r.confirmation })
  }
  async function rejected(op, args, reason = /[\u4e00-\u9fff]/) {
    const r = await ask(op, args)
    assert.equal(r.ok, false, who + ' ' + op + ' should have failed: ' + r.message)
    assert.match(r.error, reason, op + ' must explain why: ' + r.error)
    return r.snapshot
  }
  async function open(playlist_id) {
    const s = await ok('open-playlist', { playlist_id })
    assert.equal(s.active_playlist_id, playlist_id)
    return s
  }
  async function play(track_id) {
    await ok('play-track', { track_id })
    return until('playing ' + track_id, s => current(s) === track_id && s.playback.playing)
  }
  async function operation() {
    const s = await until('undo card', s => cards(s).length > 0)
    assert.equal(cards(s).length, 1, who + ' must see only its pending operation')
    const [job] = cards(s)
    assert.ok(typeof job.id === 'string' && job.id.length > 0)
    return job.id
  }
  async function undo(operation_id) {
    await lists('undo', { operation_id })
    return until('consumed ' + operation_id, s => !cards(s).some(j => j.id === operation_id))
  }
  async function add(paths) {
    const s = await ok('import-local-paths', { paths })
    assert.equal(s.active_playlist_id, local)
    assert.deepEqual(ids(s.tracks).sort(), paths.map(fileId).sort(), 'all local songs')
    return ids(s.tracks)
  }
  async function makeList(name) {
    const s = await ok('create-playlist', { name })
    const list = s.playlists.find(l => l.name === name)
    assert.ok(list, name)
    return list.id
  }
  return { request, state, queue, until, ok, lists, edit, ask, removeLocal, rejected, open, play, operation, undo, add, makeList }
}

async function run(check) {
  const root = await mkdtemp(join(tmpdir(), 'lx-repair-'))
  const plugins = join(root, 'plugins')
  let child, closed
  try {
    await mkdir(plugins)
    const env = {
      ...process.env, LX_NATIVE_DATA_DIR: root, HOME: root, APPDATA: root, LOCALAPPDATA: root,
      TMPDIR: root, TMP: root, TEMP: root,
      XDG_CONFIG_HOME: root, XDG_CACHE_HOME: root, XDG_DATA_HOME: root, LX_NULL_AUDIO: '1', LX_PROXY: '127.0.0.1:1',
    }
    delete env.LX_UPDATE_SOON
    child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins],
      { env, cwd: root, windowsHide: true, stdio: ['ignore', 'pipe', 'inherit'] })
    closed = new Promise(done => child.once('close', done))
    const base = await new Promise((ready, fail) => {
      const output = createInterface({ input: child.stdout })
      const timer = setTimeout(() => fail(new Error('player did not announce its address')), 15000)
      output.on('line', line => {
        const match = line.match(/http:\/\/127\.0\.0\.1:\d+/)
        if (match) { clearTimeout(timer); ready(match[0]) }
      })
      child.once('error', fail)
      output.once('close', () => { clearTimeout(timer); fail(new Error('player exited before startup')) })
    })
    const a = device(base, 'phone1'), b = device(base, 'phone2')
    const settings = { update: 'off', plugin_update: 'off', source_update: 'off', prepare_next: false, keep_tried: false, retries: 0 }
    const s = await a.ok('options', { action: { op: 'set', settings } })
    for (const [key, value] of Object.entries(settings)) assert.equal(s.options[key], value, key)
    await a.ok('activate-plugin', { plugin_id: 'language.zh-cn' })
    await a.ok('set-volume', { volume: 0 })
    await a.lists('add-first', { on: false })
    async function songs(n) {
      const paths = Array.from({ length: n }, (_, i) => join(root, 'track' + i + '.wav'))
      for (const path of paths) await silence(path)
      return a.add(paths)
    }
    await check({ root, a, b, songs })
  } finally {
    if (child) { child.kill(); await closed }
    await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
  }
}

async function B1_relocate({ root, a }) {
  const old = join(root, 'old'), moved = join(root, 'new'), flat = join(root, 'flat')
  const pair = dir => ['first', 'second'].map(folder => join(dir, folder, '01.wav'))
  const partial = join(root, 'partial')
  const [free, existing] = pair(partial)
  const paths = [...pair(old), existing]
  for (const path of paths) await silence(path)
  await silence(free)
  await silence(join(flat, '01.wav'))
  const [first, second, known] = paths.map(fileId)
  const all = await a.add(paths)
  const own = await a.makeList('保留顺序')
  await a.open(local)
  await a.lists('add', { list_id: love, track_ids: [first, second, known] })
  await a.lists('add', { list_id: own, track_ids: [second, known, first] })
  const before = new Map()
  for (const list of [love, own, local]) {
    const order = ids((await a.open(list)).tracks)
    assert.deepEqual([...order].sort(), [...all].sort())
    before.set(list, order)
  }
  await rename(old, moved)
  await a.open(local)
  await a.until('both names missing', s => s.tracks.filter(t => t.missing).length === 2)
  async function checkLists(changes = new Map()) {
    for (const [list, order] of before) {
      const s = await a.open(list)
      assert.deepEqual(ids(s.tracks), order.map(id => changes.get(id) ?? id), list + ' identities and order')
      assert.ok(s.tracks.every(t => t.liked), list + ' favorites')
      assert.deepEqual(ids(s.tracks.filter(t => t.missing)).sort(), changes.size ? [] : [first, second].sort(), list + ' missing')
    }
  }
  // One target for two songs, an explicit occupied file, then a batch with just one occupied target.
  const conflict = /已在曲库|已存在|冲突|重复|占用/
  for (const [path, why] of [[flat, /同名|重名|无法区分/], [existing, conflict], [partial, conflict]]) {
    await a.rejected('relocate', { track_id: first, path }, why)
    await checkLists()
  }
  const changes = new Map(pair(old).map((path, i) => [fileId(path), fileId(pair(moved)[i])]))
  const r = await a.ask('relocate', { track_id: first, path: moved })
  assert.equal(r.ok, true, r.error)
  assert.match(r.message, /已重新定位.*另外找到了 1 首/)
  assert.deepEqual(ids(r.snapshot.tracks), all.map(id => changes.get(id) ?? id), 'HTTP confirms the completed move')
  await checkLists(changes)
}

async function H1_playing({ a, songs }) {
  const tracks = await songs(5)
  const own = await a.makeList('播放次序')
  await a.open(local)
  await a.lists('add', { list_id: own, track_ids: tracks })
  for (const list of [local, own]) {
    const order = ids((await a.open(list)).tracks)
    assert.equal(order.length, 5)
    for (const mode of [1, 2]) {
      await a.ok('set-playback-mode', { index: mode })
      for (const at of [0, 2, 4]) {
        const tag = [list, mode === 1 ? 'loop' : 'shuffle', at].join(' ')
        const id = order[at]
        const start = await a.play(id)
        assert.deepEqual([start.playback.list.id, start.playback.list.at, start.playback.active_mode_idx], [list, at, mode], tag)
        if (list === local) await a.removeLocal([id], list)
        else await a.lists('remove', { list_id: list, track_ids: [id] })
        const out = await a.until(tag + ' removed', s => s.tracks.length === 4 && s.playback.list.len === 4)
        assert.deepEqual(ids(out.tracks), order.filter(x => x !== id), tag)
        assert.deepEqual([current(out), out.playback.playing], [id, true], tag)
        await a.undo(await a.operation())
        const back = await a.until(tag + ' restored', s => s.tracks.length === 5 && s.playback.list.len === 5)
        assert.deepEqual(ids(back.tracks), order, tag)
        assert.deepEqual([current(back), back.playback.playing, back.playback.list.at], [id, true, at], tag)
        const q = await a.queue()
        assert.deepEqual([q.now, ids(q.songs)], [at, order], tag)
        await a.ok('next-track')
        const next = await a.until(tag + ' next', s => s.playback.playing && current(s) !== id)
        const index = order.indexOf(current(next))
        assert.ok(index >= 0 && index !== at, tag)
        assert.equal(next.playback.list.at, index, tag)
        assert.equal(next.playback.active_mode_idx, mode, tag)
        if (mode === 1) assert.equal(index, (at + 1) % order.length, tag)
      }
    }
  }
}

async function H2_ownership({ a, b, songs }) {
  const all = await songs(4)
  await b.open(local)
  await a.removeLocal([all[1]])
  const one = await a.operation()
  const onlyA = await b.until('first deletion shared', s => s.tracks.length === 3)
  assert.deepEqual(cards(onlyA), [], 'phone2 cannot see the first undo')
  await b.removeLocal([all[2]])
  const two = await b.operation()
  assert.notEqual(one, two, 'distinct operation ids')
  const both = async expected => {
    for (const phone of [a, b]) {
      const s = await phone.until('shared library', s => s.tracks.length === expected.length)
      assert.deepEqual(ids(s.tracks), expected)
    }
  }
  await both([all[0], all[3]])
  await a.rejected('undo', { operation_id: two })
  await b.rejected('undo', { operation_id: one })
  await both([all[0], all[3]])
  assert.equal(await a.operation(), one, 'rejection keeps the older card')
  assert.equal(await b.operation(), two, 'rejection keeps the newer card')
  await a.undo(one)
  await both([all[0], all[1], all[3]])
  await a.rejected('undo', { operation_id: one })
  assert.equal(await b.operation(), two)
  await b.undo(two)
  await b.rejected('undo', { operation_id: two })
  await both(all)
  await a.removeLocal([all[0]])
  const three = await a.operation()
  assert.ok(three !== one && three !== two, 'no operation id reuse')
  await a.rejected('undo', { operation_id: one })
  await both(all.slice(1))
  assert.equal(await a.operation(), three, 'stale button cannot consume a new operation')
  await a.undo(three)
  await both(all)
  for (const phone of [a, b]) assert.deepEqual(cards(await phone.state()), [])

  // A failed database restore must roll back the entire operation, including
  // the independent local row. The same card can retry once B fixes the cause.
  const list_id = await b.makeList('另一台设备临时删除的歌单')
  await b.open(local)
  await b.lists('add', { list_id, track_ids: [all[0]] })
  await a.removeLocal([all[0]], local)
  const removal = await a.operation()
  await b.ok('delete-playlist', { playlist_id: list_id })
  const deletion = await b.operation()
  await a.rejected('undo', { operation_id: removal }, /歌单已不存在/)
  assert.equal(await a.operation(), removal, 'a failed transaction keeps the receipt')
  assert.deepEqual(ids((await a.state()).tracks), all.slice(1), 'no partial local restore')
  await b.undo(deletion)
  await a.undo(removal)
  assert.deepEqual(ids((await a.open(local)).tracks), all)
  assert.deepEqual(ids((await b.open(list_id)).tracks), [all[0]])
}

async function H3_impact({ a, songs }) {
  const all = await songs(3)
  const [played, waiting, shared] = all
  const names = ['春分', '夏至', '秋分', '冬至', '小寒', '立春']
  const lists = []
  for (const name of names) lists.push(await a.makeList(name))
  await a.open(local)
  for (const list_id of lists) await a.lists('add', { list_id, track_ids: [shared] })
  await a.play(played)
  await a.ok('toggle-play')
  await a.until('history only', s => !s.playback.playing && count(s, history) === 1)
  await a.lists('queue', { track_ids: [waiting] })
  const preview = async (track_ids, labels) => {
    const r = await a.ask('ask-remove', { list_id: local, track_ids })
    assert.equal(r.ok, true, r.error)
    assert.match(r.message, /设备里的文件会保留。$/)
    for (const label of [...names, '下一首播放', '最近播放']) {
      assert.equal(r.message.includes(label), labels.includes(label), label + ' in ' + r.message)
    }
    assert.deepEqual(ids(r.snapshot.tracks), all, 'asking leaves all records alone')
    assert.ok(r.confirmation)
    return r.confirmation
  }
  await preview([waiting], ['下一首播放'])
  await preview([played], ['最近播放'])
  await preview([shared], names)
  const confirmation = await preview(all, [...names, '下一首播放', '最近播放'])
  const affected = [later, history, ...lists]
  const counts = s => affected.map(id => count(s, id))
  assert.deepEqual(counts(await a.state()), affected.map(() => 1))
  await a.lists('remove', { list_id: local, track_ids: all, confirmation })
  const out = await a.until('cleared affected lists', s => s.tracks.length === 0 && counts(s).every(n => n === 0))
  assert.deepEqual(out.recent, [])
  for (const id of all) await access(id.slice('path:'.length))
  await a.undo(await a.operation())
  const back = await a.until('all affected lists restored', s => counts(s).every(n => n === 1))
  assert.deepEqual(ids(back.tracks), all)
  assert.deepEqual(ids(back.recent), [played])
  assert.deepEqual(ids((await a.queue()).later), [waiting])

  // Use an actual non-local record visible on the device. No playback or platform request is needed.
  const online = { id: 'wy_71', name: '远方', source: 'wy', singer: '歌手', interval: '03:10', meta: { songId: 71, albumName: '测试' } }
  const imported = await a.request('import-list', { type: 'playListPart_v2', data: { name: '异地', list: [online] } })
  assert.equal(imported.ok, true, imported.error)
  const list = imported.snapshot.playlists.find(l => l.name === '异地')
  assert.ok(list)
  const remote = 'id:' + online.id
  await a.open(local)
  await a.lists('add', { list_id: list.id, track_ids: [shared] })
  const mixed = ids((await a.open(list.id)).tracks)
  assert.deepEqual([...mixed].sort(), [remote, shared].sort())
  for (const track_ids of [[remote], [shared, remote]]) {
    for (const op of ['ask-remove', 'remove']) {
      const s = await a.rejected(op, { list_id: local, track_ids }, /本地/)
      assert.deepEqual(ids(s.tracks), mixed, 'non-local selection leaves the entire list intact')
    }
  }
  assert.deepEqual(ids((await a.open(local)).tracks), all, 'no partial local removal')
  assert.deepEqual(ids((await a.open(list.id)).tracks), mixed, 'no partial playlist removal')
}

async function R2_confirmation({ a, b, songs }) {
  const all = await songs(2), [first, second] = all
  const selection = { list_id: local, track_ids: [first] }
  const mix = await b.makeList('mix2')
  await b.open(local)
  const preview = async () => {
    const r = await a.ask('ask-remove', selection)
    assert.equal(r.ok, true, r.error)
    assert.ok(typeof r.confirmation === 'string' && r.confirmation.length)
    assert.ok(!JSON.stringify(r.snapshot).includes(r.confirmation))
    return r
  }
  const changed = /歌单已变化/
  const none = await preview()
  assert.equal(none.message, 'ok')
  await b.lists('add', { list_id: mix, track_ids: [first] })
  await a.rejected('remove', { ...selection, confirmation: none.confirmation }, changed)
  assert.deepEqual(ids((await a.state()).tracks), all)
  assert.deepEqual(ids((await b.open(mix)).tracks), [first])
  const listed = await preview()
  assert.match(listed.message, /mix2/)
  await b.ok('delete-playlist', { playlist_id: mix })
  const replacement = await b.makeList('mix2')
  await b.open(local)
  await b.lists('add', { list_id: replacement, track_ids: [first] })
  await a.rejected('remove', { ...selection, confirmation: listed.confirmation }, changed)
  assert.deepEqual(ids((await b.open(replacement)).tracks), [first])
  // A remove-and-restore can even reuse the same primary keys.
  const original = await preview()
  await b.lists('remove', { list_id: replacement, track_ids: [first] })
  await b.undo(await b.operation())
  await a.rejected('remove', { ...selection, confirmation: original.confirmation }, changed)
  await a.rejected('remove', { ...selection, track_ids: [second], confirmation: (await preview()).confirmation }, changed)
  const old = await preview(), { confirmation } = await preview()
  assert.notEqual(old.confirmation, confirmation)
  await a.rejected('remove', { ...selection, confirmation: old.confirmation }, changed)
  await b.rejected('remove', { ...selection, confirmation }, changed)
  await a.rejected('remove', { ...selection, list_id: replacement, confirmation }, changed)
  await a.rejected('remove', selection, /本地/)
  assert.deepEqual(ids((await a.state()).tracks), all)
  await a.lists('remove', { ...selection, confirmation })
  assert.deepEqual(ids((await a.state()).tracks), [second])
  assert.deepEqual(ids((await b.open(replacement)).tracks), [])
  await a.undo(await a.operation())
  await a.rejected('remove', { ...selection, confirmation }, changed)
  assert.deepEqual(ids((await a.state()).tracks), all)
  assert.deepEqual(ids((await b.open(replacement)).tracks), [first])
  await access(first.slice('path:'.length))
}

// Run the same queue decisions against the native decoder with a silent
// local output. The browser command/report tests live in verify_rel4_playback.
async function R3_R5_nativeQueue({ a, b, songs }) {
  const tracks = await songs(4)
  await b.open(local)
  await a.ok('set-playback-mode', { index: 1 })
  const [first, second, third, fourth] = tracks
  await a.play(first)
  const remove = async () => {
    await a.edit('remove', { place: 0, track_id: first })
    return a.operation()
  }
  const at = (id, playing) => s => current(s) === id && s.playback.playing === playing && !s.playback.loading
  const old = await remove()
  await b.until('native second playing', at(second, true))
  await b.ok('seek-ms', { position_ms: 9000 })
  await b.until('native seek', s => at(second, true)(s) && s.playback.position_ms >= 9000)
  await b.ok('toggle-play')
  await b.until('native second paused', at(second, false))
  // The first acknowledged pause can still include a partial output buffer.
  // Compare settled decoder reports across two 200 ms reporting intervals.
  await sleep(320)
  const paused = await b.state()
  await sleep(260)
  const frozen = await b.state()
  assert.ok(at(second, false)(paused) && at(second, false)(frozen))
  assert.equal(frozen.playback.position_ms, paused.playback.position_ms, 'native pause settled before undo')
  await a.undo(old)
  await sleep(320)
  const kept = await b.state()
  assert.ok(at(second, false)(kept))
  assert.equal(kept.playback.position_ms, paused.playback.position_ms, 'undo must preserve native position')
  assert.ok(kept.playback.position_ms >= 8900 && kept.playback.position_ms < 11000)
  assert.deepEqual([ids((await a.queue()).songs), kept.playback.list.at], [tracks, 1])
  await a.play(first)
  await a.lists('queue', { track_ids: [fourth, third] })
  const next = await remove()
  await b.until('native waiting head playing', at(fourth, true))
  assert.deepEqual(ids((await b.queue()).later), [third])
  await a.undo(next)
  await b.until('native original restored', at(first, true))
  const q = await b.queue()
  assert.deepEqual([ids(q.songs), q.now, ids(q.later)], [tracks, 0, [fourth, third]])
  console.log('native preserved pause at', kept.playback.position_ms, 'ms and restored waiting head')
}

async function R4_relocatedUndo({ root, a, b, songs }) {
  const [first, second] = await songs(2)
  await a.lists('add', { list_id: love, track_ids: [first, second] })
  await a.open(love)
  await a.lists('put', { list_id: love, track_id: first, on: false })
  const receipt = await a.operation()
  const path = join(root, 'renamed.wav')
  await rename(first.slice('path:'.length), path)
  await b.open(local)
  await b.until('original file missing', s => s.tracks.some(t => t.id === first && t.missing))
  await b.lists('relocate', { track_id: first, path })
  await a.undo(receipt)
  for (const device of [a, b]) {
    for (const list of [love, local]) {
      const s = await device.open(list)
      assert.deepEqual(ids(s.tracks), [fileId(path), second])
      assert.ok(s.tracks.every(t => t.liked && !t.missing))
    }
  }
}

async function R8_corruptAudio({ root, a }) {
  const path = join(root, 'broken.wav')
  await writeFile(path, Buffer.from('RIFF'))
  const [id] = await a.add([path])
  await a.ok('play-track', { track_id: id })
  const stopped = await a.until('error on a truncated file', s => s.jobs.some(j => j.id.startsWith('trouble')))
  const card = stopped.jobs.find(j => j.id.startsWith('trouble'))
  assert.equal(card.detail, '音频文件可能已损坏或不完整，请重新导入完整文件')
  assert.doesNotMatch([card.title, card.detail, stopped.status_message].join(' '), /end of stream|unexpected eof|decode error/i)
  assert.deepEqual([current(stopped), stopped.playback.playing, stopped.playback.loading], [id, false, false])
}

async function stoppedOnTrack1(a, id, missing, label, at = 1) {
  const trouble = s => s.jobs.find(j => j.id.startsWith('trouble'))
  const stopped = await a.until(label, s => trouble(s) || (current(s) !== id && s.playback.playing && !s.playback.loading))
  function check(s) {
    const card = trouble(s)
    const detail = label + ' ' + JSON.stringify({ current: current(s), playing: s.playback.playing, loading: s.playback.loading, card })
    assert.deepEqual([current(s), s.playback.playing, s.playback.loading, s.playback.list.at], [id, false, false, at], detail)
    assert.equal(card?.id, missing ? 'trouble-file' : 'trouble', detail)
    assert.equal(card.state, 'ask', detail)
    assert.match(card.title, /track1.*放不了/, detail)
    if (missing) assert.match(card.detail, /找不到文件.*track1\.wav/, detail)
    else assert.equal(card.detail, '音频文件可能已损坏或不完整，请重新导入完整文件', detail)
    assert.doesNotMatch([card.title, card.detail, s.status_message].join(' '), /os error|No such file|cannot find|end of stream|unexpected eof|decode error|已换下一首/i)
  }
  check(stopped)
  await sleep(320)
  check(await a.state())
  console.log(label, trouble(stopped).detail)
}

async function R9_undoBadAudio({ root, a, songs }, kind, ms) {
  const order = await songs(3)
  const [, id, next] = order
  const path = join(root, 'track1.wav')
  assert.equal(id, fileId(path))
  await a.ok('set-playback-mode', { index: 1 })
  await a.ok('set-auto-skip-on-error', { enabled: true })
  // Remove immediately on selection for the zero-position case, before the
  // decoder starts its clock. Check the saved position in the undo response.
  const start = await a.ok('play-track', { track_id: id })
  assert.equal(current(start), id)
  assert.ok(start.playback.loading || start.playback.playing)
  if (ms) {
    await a.until('track1 playing', s => current(s) === id && s.playback.playing && !s.playback.loading)
    await a.ok('seek-ms', { position_ms: ms })
    await a.until('track1 seek', s => current(s) === id && s.playback.playing && s.playback.position_ms >= ms)
  }
  await a.edit('remove', { place: 1, track_id: id })
  const receipt = await a.operation()
  await a.until('track2 after removal', s => current(s) === next && s.playback.playing && !s.playback.loading)
  assert.deepEqual(ids((await a.queue()).songs), [order[0], next])
  const missing = kind === 'missing'
  if (missing) await rename(path, join(root, 'moved.wav'))
  else await writeFile(path, 'RIFF')
  const restored = await a.lists('undo', { operation_id: receipt })
  const position = restored.playback.position_ms
  const label = 'undo ' + kind + ' at ' + position + ' ms'
  console.log(label, 'current', current(restored))
  assert.equal(current(restored), id, label)
  assert.ok(ms ? position >= ms && position < ms + 1000 : position === 0, label + ' expected ' + ms + ' ms')
  assert.deepEqual(cards(restored), [], label)
  const q = await a.queue()
  assert.deepEqual([q.now, ids(q.songs)], [1, order], label)
  await stoppedOnTrack1(a, id, missing, label)
  await a.ok('toggle-play')
  await stoppedOnTrack1(a, id, missing, label + ' retry')
}
R9_undoBadAudio.cases = [['missing', 0], ['missing', 4310], ['corrupt', 0], ['corrupt', 4310]]

async function R10_truncatedWav({ root, a }, size, fmt = 12, source = 'local') {
  const paths = [0, 1, 2].map(i => join(root, 'track' + i + '.wav'))
  const intact = size === 'intact'
  const continuous = size === 'continuous'
  for (const path of paths) await silence(path, (intact && path === paths[1]) || (continuous && path === paths[0]) ? 1 : 24, path === paths[1] ? fmt : 12)
  if (!intact) await truncate(paths[1], continuous ? 16044 : size)
  const order = await a.add(paths)
  assert.deepEqual(order, paths.map(fileId))
  const [, id, next] = order
  await a.ok('set-playback-mode', { index: 1 })
  const enabled = fmt === 12
  const mode = await a.ok('set-auto-skip-on-error', { enabled })
  assert.equal(mode.playback.auto_skip_on_error, enabled)
  if (continuous) {
    await a.ok('play-all')
    await a.until('start of continuous playback', s => current(s) === order[0] && s.playback.playing)
    const after = await a.until('continuous playback skips the truncated file', s => current(s) === next && s.playback.playing)
    assert.ok(!after.jobs.some(j => j.id.startsWith('trouble')))
    return
  }
  const waiting = source === 'waiting'
  if (waiting) {
    await a.play(order[0])
    await a.lists('queue', { track_ids: [id, next] })
    await a.edit('play-later', { track_id: id })
    assert.deepEqual(ids((await a.queue()).later), [next])
  } else {
    await a.ok('play-track', { track_id: id })
  }
  if (!intact) return stoppedOnTrack1(a, id, false, source + ' truncated to ' + size + ' bytes', waiting ? null : 1)

  // An intact short song must reach the next song on its own.
  const playing = s => {
    assert.ok(!s.jobs.some(j => j.id.startsWith('trouble')), 'complete WAV must not raise an error')
    return s.playback.playing && !s.playback.loading
  }
  await a.until('complete short WAV plays', s => playing(s) && current(s) === id && s.playback.position_ms >= 400)
  await a.until('complete short WAV ends naturally', s => playing(s) && current(s) === next)
}
R10_truncatedWav.cases = [[4], [44], [16044], ['intact'], ['continuous']]

// Put the start, middle and end of fmt at the limit of the quality probe.
// The truncated copy declares 24 s but contains 0.5 s after the data header.
async function R11_waveBoundary(ctx, fmt, source, kind) {
  return R10_truncatedWav(ctx, kind === 'intact' ? kind : fmt + 32 + 8000, fmt, source)
}
R11_waveBoundary.cases = [131048, 131056, 131068].flatMap(fmt =>
  ['local', 'waiting'].flatMap(source => ['truncated', 'intact'].map(kind => [fmt, source, kind])))

async function H4_undo({ a, songs }) {
  const order = await songs(5)
  const at = 2, id = order[at]
  await a.lists('add', { list_id: love, track_ids: order })
  const liked = ids((await a.open(love)).tracks)
  assert.deepEqual(liked, order)
  await a.open(local)
  await a.ok('set-playback-mode', { index: 1 })
  await a.play(id)
  await a.ok('seek-ms', { position_ms: 6000 })
  await a.until('past the beginning', s => s.playback.playing && !s.playback.loading && s.playback.position_ms >= 6000)
  async function restored(label) {
    const s = await a.until(label, s => s.playback.playing && !s.playback.loading && current(s) === id && s.playback.list.len === order.length)
    assert.deepEqual([s.playback.list.at, s.playback.current_track.liked, ids(s.tracks)], [at, true, order], label)
    const q = await a.queue()
    assert.deepEqual([q.now, ids(q.songs)], [at, order], label)
    assert.ok(q.songs.every(t => t.liked), label)
    const position = (await a.state()).playback.position_ms
    assert.ok(position >= 5000, label + ' restarted the track at ' + position + ' ms')
  }
  await a.ok('toggle-like', { track_id: id })
  const off = await a.until('unliked', s => !s.playback.current_track?.liked && count(s, love) === 4)
  assert.equal(off.tracks[at].liked, false)
  assert.deepEqual(ids((await a.open(love)).tracks), liked.filter(x => x !== id))
  await a.undo(await a.operation())
  assert.deepEqual(ids((await a.open(love)).tracks), liked, 'undo restores the favorite in place')
  await a.open(local)
  await restored('undo unlike')

  // Removing a song before the cursor shifts it. Removing the playing song also changes what sounds.
  for (const place of [0, at]) {
    await a.edit('remove', { place, track_id: order[place] })
    const shifted = place === at ? order[at + 1] : id
    const left = order.filter((_, i) => i !== place)
    const s = await a.until('removed from play queue', s => s.playback.playing && current(s) === shifted && s.playback.list.len === left.length)
    assert.deepEqual(ids(s.tracks), order, 'source unaffected')
    const q = await a.queue()
    assert.deepEqual([q.now, ids(q.songs)], [left.indexOf(shifted), left])
    await a.undo(await a.operation())
    await restored('undo queue removal at ' + place)
  }
  await a.lists('queue', { track_ids: [order[4], order[0], order[3]] })
  const pending = ids((await a.queue()).later)
  assert.equal(pending.length, 3)
  await a.edit('remove-later', { track_id: pending[1] })
  assert.deepEqual(ids((await a.queue()).later), [pending[0], pending[2]])
  await a.undo(await a.operation())
  assert.deepEqual(ids((await a.queue()).later), pending, 'undo restores the middle waiting song')
  await restored('undo remove-later')
  await a.ok('next-track')
  await a.until('first waiting song still comes first', s => s.playback.playing && current(s) === pending[0])
  assert.deepEqual(ids((await a.queue()).later), pending.slice(1))
}

async function H5_badSong({ root, a }) {
  const paths = ['start.wav', 'lost.wav', 'end.wav'].map(name => join(root, name))
  await silence(paths[0], 3)
  for (const path of paths.slice(1)) await silence(path)
  const order = await a.add(paths)
  assert.deepEqual(order, paths.map(fileId))
  const [first, bad, last] = order
  await a.ok('set-playback-mode', { index: 1 })
  const enabled = await a.ok('set-auto-skip-on-error', { enabled: true })
  assert.equal(enabled.playback.auto_skip_on_error, true)
  await rename(paths[1], join(root, 'elsewhere.wav'))
  await a.open(local)
  await a.until('missing in local library', s => s.tracks[1]?.missing)

  // Leave the player in continuous mode so a manual choice must override it.
  await a.ok('play-all')
  await a.until('first file sounding', s => current(s) === first && s.playback.playing)
  const next = await a.until('natural end skips the missing file', s => current(s) === last && s.playback.playing)
  assert.equal(next.playback.list.at, 2)
  assert.ok(!next.jobs.some(j => j.id.startsWith('trouble')))

  async function stoppedOnBad(label) {
    const stopped = await a.until(label, s => s.jobs.some(j => j.id === 'trouble-file'))
    assert.deepEqual([current(stopped), stopped.playback.playing, stopped.playback.loading], [bad, false, false], label)
    const error = stopped.jobs.find(j => j.id === 'trouble-file')
    assert.match(error.title, /lost.*放不了/)
    assert.match(error.detail, /找不到文件.*lost\.wav/)
    assert.doesNotMatch([error.title, error.detail, stopped.status_message].join(' '), /os error|No such file|cannot find|已换下一首/i)
  }
  await a.lists('queue', { track_ids: [bad] })
  assert.deepEqual(ids((await a.queue()).later), [bad])
  await a.edit('play-later', { track_id: bad })
  await stoppedOnBad('manual waiting-song choice')
  assert.deepEqual(ids((await a.queue()).later), [], 'manual choice consumed once')
  await a.play(first)
  await a.ok('next-track')
  await stoppedOnBad('manual next')
}

async function H6_history({ a, b, songs }) {
  const all = await songs(3)
  const empty = await b.open(history)
  assert.deepEqual([count(empty, history), ids(empty.tracks)], [0, []])
  const keyword = 'track0'
  await b.ok('filter-current-playlist', { keyword })
  const filtered = await b.state()
  assert.deepEqual([filtered.playlist_filter, ids(filtered.tracks)], [keyword, []])
  for (const i of [0, 1]) {
    const s = await a.play(all[i])
    assert.deepEqual([s.active_playlist_id, s.playlist_filter], [local, ''])
    const seen = await b.until('history on the other device', s => count(s, history) === i + 1 && s.tracks.length > 0)
    assert.deepEqual([seen.active_playlist_id, seen.playlist_filter, ids(seen.tracks)], [history, keyword, [all[0]]])
    assert.equal(current(seen), all[i])
  }
  const full = await b.ok('filter-current-playlist', { keyword: '' })
  assert.deepEqual(ids(full.tracks), [all[1], all[0]], 'newest first without reopening history')
}

const checks = [B1_relocate, H1_playing, H2_ownership, H3_impact, H4_undo, H5_badSong, H6_history, R2_confirmation, R3_R5_nativeQueue, R4_relocatedUndo, R8_corruptAudio, R9_undoBadAudio, R10_truncatedWav, R11_waveBoundary]
const only = process.argv.slice(2)
for (const name of only) assert.ok(checks.some(check => check.name === name), 'Unknown test ' + name)
for (const check of checks) {
  if (only.length && !only.includes(check.name)) continue
  for (const args of check.cases ?? [[]]) {
    try {
      await run(ctx => check(ctx, ...args))
      console.log(check.name, ...args, 'ok')
    } catch (error) {
      console.error(check.name, ...args, error)
      process.exitCode = 1
    }
  }
}
