// Where the parts of the player stand, playing whole lists, the list that plays, and the guide for plugins.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)
const run = async check => {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const json = async path => (await fetch(web + path)).json()
    const send = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    const state = () => json('/api/snapshot')
    const ok = async (cmd, args) => { const r = await send(cmd, args); assert.equal(r.ok, true, `${cmd} ${r.error}`); return state() }
    const until = async (what, test) => {
      let s
      for (let i = 0; i < 60; i++) { s = await state(); if (test(s)) return s; await sleep(100) }
      assert.fail(`${what}: ${JSON.stringify([s.playback, s.status_message]).slice(0, 900)}`)
    }
    const tool = async (name, args) => {
      const r = await (await fetch(web + '/mcp', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }) })).json()
      return { error: r.error || r.result?.isError, ...JSON.parse(r.result?.content?.[0]?.text?.match(/^\{[\s\S]*\}$/)?.[0] || '{}') }
    }
    await check({ web, json, send, state, ok, until, tool, layout: (op, args) => ok('layout', { action: { op, ...args } }), wrong: async (cmd, args) => { const r = await send(cmd, args); assert.equal(r.ok, false, cmd); return r.error } })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}
/** Silence of so many seconds. */
const wav = seconds => {
  const data = Buffer.alloc(16000 * seconds), head = Buffer.alloc(44)
  head.write('RIFF', 0); head.writeUInt32LE(36 + data.length, 4); head.write('WAVEfmt ', 8); head.writeUInt32LE(16, 16); head.writeUInt16LE(1, 20); head.writeUInt16LE(1, 22)
  head.writeUInt32LE(8000, 24); head.writeUInt32LE(16000, 28); head.writeUInt16LE(2, 32); head.writeUInt16LE(16, 34); head.write('data', 36); head.writeUInt32LE(data.length, 40)
  return Buffer.concat([head, data])
}
const everywhere = l => [...Object.values(l.slots).flat(), ...Object.keys(l.free)].sort()
const active = s => s.plugins.find(p => p.manifest.group === 'layout' && p.active).manifest

try {
  await run(async ({ web, json, send, state, ok, until, tool, layout, wrong }) => {
    // Every part has exactly one place, whatever is asked.
    let s = await state()
    const parts = everywhere(s.layout)
    assert.equal(parts.length, 18)
    assert.deepEqual([active(s).id, s.layout.slots.home, s.layout.slots.hidden], ['layout.cover', ['charts', 'lists', 'recent', 'songs'], ['speed', 'lyrics', 'layout', 'sound', 'sleep', 'mcp']])
    assert.deepEqual([s.layout.slots.left, s.layout.slots.right], [['controls', 'mode'], ['quality', 'output', 'volume', 'queue', 'more']])
    // The older layout is as it was: nothing of what came later shows by itself.
    s = await ok('activate-plugin', { plugin_id: 'layout.apple-music' })
    assert.deepEqual([s.layout.cover_tint, s.layout.icons, s.layout.list_header, s.layout.list_covers, s.layout.slots.hidden], [0, '', 'plain', false, ['more', 'lists']])
    assert.deepEqual(s.layout.slots.right, ['quality', 'lyrics', 'volume', 'queue', 'layout'])
    s = await layout('move', { part: 'volume', zone: 'quick-right', place: 1 })
    assert.deepEqual(s.layout.slots['quick-right'], ['sleep', 'volume', 'output', 'mcp'])
    assert.deepEqual(s.layout.slots.right, ['quality', 'lyrics', 'queue', 'layout'])
    s = await layout('move', { part: 'queue', zone: 'free', x: 0.25, y: 3 })
    assert.deepEqual(s.layout.free, { queue: [0.25, 1] })
    s = await layout('move', { part: 'mcp', zone: 'hidden' })
    s = await layout('move', { part: 'charts', zone: 'home', place: 0 })
    assert.deepEqual(s.layout.slots.home, ['charts', 'recent', 'songs'])
    assert.deepEqual(everywhere(s.layout), parts)
    for (const [part, zone] of [['volume', 'home'], ['recent', 'left'], ['nothing', 'left'], ['volume', 'nowhere'], ['songs', 'free']]) assert.ok(await wrong('layout', { action: { op: 'move', part, zone } }))
    s = await layout('set', { layout: { transport_position: 'bottom', sidebar_width: 9999, slots: { left: ['volume', 'volume', 'wrong'] } } })
    assert.deepEqual([s.layout.transport_position, s.layout.sidebar_width, s.layout.slots.left[0]], ['bottom', 320, 'volume'])
    assert.deepEqual(everywhere(s.layout), parts)
    await wrong('layout', { action: { op: 'set', layout: { transport_position: 'middle' } } })
    // Where the lists of the sidebar begin. What the player writes itself is no news for the user.
    s = await layout('set', { layout: { lists_shift: -40 } })
    assert.equal(s.layout.lists_shift, -40)
    await sleep(1200)
    assert.ok(!/插件文件已更新/.test((await state()).status_message || ''), 'no notice about its own file')
    s = await layout('set', { layout: { lists_shift: 99999 } })
    assert.equal(s.layout.lists_shift, 2000)
    s = await layout('set', { layout: { font_weight: 500 } })
    assert.deepEqual([s.layout.font_weight, s.layout.lists_shift], [500, 2000])
    // Everything the page can change it can take back.
    const undone = (await readFile(new URL('./crates/lx-shell-web/src/desk.js', import.meta.url), 'utf8')).match(/const before = \{([^}]+)\}/)[1].split(',').map(n => n.trim())
    for (const n of ['font_weight', 'font_size', 'lists_shift', 'cover_tint', 'icons', 'list_header', 'list_covers', 'row_parts']) assert.ok(undone.includes(n), n)
    s = await layout('set', { layout: { font_weight: 9000 } })
    assert.equal(s.layout.font_weight, 600)
    // Kept in a file of the plugin, and as a preset of its own.
    assert.equal(active(s).id, 'layout.apple-music')
    const kept = JSON.parse(await readFile(join(plugins, 'overrides', 'layout-apple-music.plugin.json'), 'utf8'))
    assert.equal(kept.config.transport_position, 'bottom')
    s = await layout('save', { name: ' 我的布局 ' })
    const own = active(s)
    assert.match(own.id, /^user\.layout\.my-[a-z][a-z0-9]{7}$/); assert.deepEqual([own.name, s.layout.transport_position], ['我的布局', 'bottom'])
    s = await layout('move', { part: 'speed', zone: 'side' })
    assert.equal(active(await layout('save', { name: '我的布局' })).id, own.id, 'the same name is the same preset')
    s = await ok('activate-plugin', { plugin_id: 'layout.apple-music' })
    assert.deepEqual(s.layout.slots.side, [])
    s = await layout('reset')
    assert.deepEqual([s.layout.transport_position, s.layout.free, s.layout.slots.home[0]], ['top', {}, 'recent'])
    s = await ok('activate-plugin', { plugin_id: own.id })
    assert.deepEqual(s.layout.slots.side, ['speed'])

    // Playing a whole list. The list on screen goes on being one thing, what plays another.
    const files = []
    for (let i = 1; i <= 5; i++) { files.push(join(root, `歌 ${i}.wav`)); await writeFile(files.at(-1), wav(20)) }
    await ok('set-volume', { volume: 0 })
    s = await ok('create-playlist', { name: '一起听' })
    const list = s.playlists.find(p => p.name === '一起听')
    await ok('lists', { action: { op: 'add-files', list_id: list.id, paths: files } })
    s = await ok('open-playlist', { playlist_id: list.id })
    assert.equal(s.tracks.length, 5)
    const ids = s.tracks.map(t => t.id)
    await ok('set-playback-mode', { index: 3 })
    await ok('play-all')
    s = await until('playing', s => s.playback.playing && s.playback.current_track?.id === ids[0])
    assert.equal(s.playback.active_mode_idx, 1, 'one song again and again is not all of them')
    assert.deepEqual([s.playback.list.len, s.playback.list.at], [5, 0])
    let q = await json('/api/queue')
    assert.deepEqual([q.title, q.total, q.first, q.now, q.songs.map(t => t.id), q.later], ['一起听', 5, 0, 0, ids, []])
    q = await json('/api/queue?first=3&count=2')
    assert.deepEqual([q.first, q.songs.map(t => t.id)], [3, ids.slice(3)])
    await ok('add-to-play-queue', { track_id: ids[4] })
    assert.deepEqual((await json('/api/queue')).later.map(t => t.id), [ids[4]])
    const queue = (op, args) => ({ action: { op, ...args } })
    // The songs that go first, in another order.
    await ok('add-to-play-queue', { track_id: ids[3] })
    await ok('add-to-play-queue', { track_id: ids[1] })
    const later = async () => (await json('/api/queue')).later.map(t => ids.indexOf(t.id))
    const [one, two, three] = await later()
    let rev = (await state()).playback.list.rev
    s = await ok('queue', queue('move-later', { track_id: ids[three], to: 0 }))
    assert.deepEqual(await later(), [three, one, two])
    assert.notEqual((await state()).playback.list.rev, rev, 'other pages see it')
    await ok('queue', queue('move-later', { track_id: ids[three], to: 99 }))
    assert.deepEqual(await later(), [one, two, three])
    await ok('queue', queue('clear-later'))
    await ok('queue', queue('play', { place: 2, track_id: ids[2] }))
    await until('the third', s => s.playback.playing && s.playback.current_track?.id === ids[2] && s.playback.list.at === 2)
    // Moving songs of the list: the one that plays keeps playing, the playlist stays as it is.
    const order = async () => { const q = await json('/api/queue'); return [q.now, q.songs.map(t => ids.indexOf(t.id))] }
    rev = (await state()).playback.list.rev
    await ok('queue', queue('move', { place: 4, track_id: ids[4], to: 0 }))
    assert.deepEqual(await order(), [3, [4, 0, 1, 2, 3]])
    assert.notEqual((await state()).playback.list.rev, rev)
    await ok('queue', queue('move', { place: 3, track_id: ids[2], to: 1 }))
    assert.deepEqual(await order(), [1, [4, 2, 0, 1, 3]])
    assert.match(await wrong('queue', queue('move', { place: 0, track_id: ids[1], to: 2 })), /已经变了/)
    await ok('next-track')
    await until('the one that follows now', s => s.playback.playing && s.playback.current_track?.id === ids[0] && s.playback.list.at === 2)
    assert.deepEqual((await state()).tracks.map(t => t.id), ids)
    for (const [place, id, to] of [[0, 4, 99], [0, 2, 2]]) await ok('queue', queue('move', { place, track_id: ids[id], to }))
    assert.deepEqual(await order(), [0, [0, 1, 2, 3, 4]])
    await ok('queue', queue('play', { place: 2, track_id: ids[2] }))
    await until('the third again', s => s.playback.playing && s.playback.list.at === 2)
    assert.match(await wrong('queue', queue('remove', { place: 1, track_id: ids[3] })), /已经变了/)
    await ok('queue', queue('remove', { place: 3, track_id: ids[3] }))
    q = await json('/api/queue')
    assert.deepEqual([q.title, q.now, q.songs.map(t => t.id)], ['一起听', 2, ids.filter(i => i !== ids[3])])
    s = await state()
    assert.equal(s.tracks.length, 5, 'the playlist keeps the song')
    await ok('next-track')
    await until('without the removed one', s => s.playback.current_track?.id === ids[4])
    await ok('play-all', { shuffle: true })
    s = await until('shuffled', s => s.playback.playing && s.playback.active_mode_idx === 2)
    await ok('play-all')
    assert.equal((await state()).playback.active_mode_idx, 1)

    // The assistant can do the same.
    let r = await tool('lx_layout', { op: 'move', part: 'mcp', zone: 'left', place: 0 })
    assert.equal(r.layout.slots.left[0], 'mcp')
    assert.ok(r.presets.some(p => p.name === '我的布局' && p.active) && r.parts.length === 18)
    r = await tool('lx_play_queue', { op: 'play', place: 1, track_id: ids[1] })
    assert.equal(r.queue.total, 5)
    assert.ok((await tool('lx_play_queue', { op: 'play', place: 99, track_id: 'x' })).error)

    // The page and the guide belong to this program.
    const page = await (await fetch(web)).text()
    for (const text of ['function placeParts', 'data-zone="quick-left"', 'id="queuePanel"']) assert.ok(page.includes(text), text)
    s = await state()
    assert.ok((await json('/api/snapshot?have=x:0')).page_id > 0)
    const guide = await (await fetch(web + '/api/plugin-guide')).text()
    assert.equal(guide, await readFile(join(plugins, '插件开发说明.md'), 'utf8'))
    // Every manifest in the guide is one the program takes, and all of them are used.
    const shown = [...guide.matchAll(/```json\n([\s\S]*?)```/g)].map(m => JSON.parse(m[1])).filter(m => m.config && Object.keys(m.config).length)
    assert.deepEqual(shown.map(m => m.group), ['theme', 'layout', 'language', 'font', 'integration'])
    const folder = { theme: 'themes', layout: 'layouts', language: 'languages', font: 'fonts', integration: 'scripts' }
    for (const m of shown) {
      await mkdir(join(plugins, folder[m.group]), { recursive: true })
      if (m.config.script_file) await writeFile(join(plugins, m.config.script_file), [...guide.slice(0, guide.indexOf(m.id)).matchAll(/```js\n([\s\S]*?)```/g)].at(-1)[1])
      await writeFile(join(plugins, folder[m.group], m.id.split('.').at(-1) + '.plugin.json'), JSON.stringify(m))
    }
    await ok('reload-user-plugins')
    for (const m of shown) s = await ok(m.group === 'integration' ? 'toggle-plugin' : 'activate-plugin', { plugin_id: m.id })
    assert.deepEqual([s.theme.accent, s.layout.free, s.layout.slots.center, s.language.base, s.theme.font], ['#3FBF7F', { volume: [0.98, 0.8] }, ['controls'], 'en-us', 'LXGW WenKai'])
    s = await until('the script', s => s.scripts.some(x => x.id === 'user.integration.now-playing' && x.state === 'running'))
    assert.deepEqual(s.scripts.find(x => x.id === 'user.integration.now-playing').actions, ['下一首'])
    const source = join(root, '我的音源.js')
    await writeFile(source, [...guide.matchAll(/```js\n([\s\S]*?)```/g)][0][1])
    await ok('import-lx-source-script', { path: source })
    s = await until('the source', s => s.sources.scripts.some(x => x.name === '我的音源' && x.phase === 'ready'))
    // Taking away the layout in use leaves one that works.
    s = await ok('activate-plugin', { plugin_id: own.id })
    s = await ok('remove-user-plugin', { plugin_id: own.id })
    assert.ok(active(s).id.length && everywhere(s.layout).length === 18)
    await ok('activate-plugin', { plugin_id: 'user.layout.mini' })
  })
  await run(async ({ state }) => {
    const s = await state()
    assert.deepEqual([active(s).id, s.layout.slots.center], ['user.layout.mini', ['controls']], 'kept over a restart')
  })
  console.log('desk ok')
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
