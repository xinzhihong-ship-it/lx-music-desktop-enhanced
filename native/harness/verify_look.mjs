// The look with covers: who gets it after an update and what they keep, the way back, the colour of a cover, and the page.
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
const roots = []
/** A player whose folder holds these files of an older one. */
async function player(files, check) {
  const root = await mkdtemp(join(tmpdir(), 'lx-check-')), plugins = join(root, 'plugins')
  roots.push(root)
  await mkdir(join(plugins, 'overrides'), { recursive: true })
  for (const [name, value] of Object.entries(files)) await writeFile(join(plugins, name), JSON.stringify(value))
  const start = async check => {
    const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
    try {
      const web = String((await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0]).match(/http:\/\/127\.0\.0\.1:\d+/)[0]
      const state = async () => (await fetch(web + '/api/snapshot')).json()
      const send = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
      const ok = async (cmd, args) => { const r = await send(cmd, args); assert.equal(r.ok, true, `${cmd} ${r.error}`); return state() }
      return await check({ web, root, plugins, state, send, ok, set: layout => ok('layout', { action: { op: 'set', layout } }) })
    } finally {
      child.kill()
      if (child.exitCode === null) await once(child, 'exit')
    }
  }
  await check(start)
}
const used = s => s.plugins.find(p => p.manifest.group === 'layout' && p.active).manifest.id
const choices = async plugins => JSON.parse(await readFile(join(plugins, 'active-plugins.json'), 'utf8'))
const old = (id, config) => ({ id, name: '旧的', version: '1.0.0', group: 'layout', runtime: 'native-builtin', author: 'LX Official', description: '', provides: ['ui.layout'], permissions: [{ kind: 'pure' }], platforms: [], config: { sidebar_width: 224, footer_height: 56, row_height: 58, density: 'apple', ...config } })

try {
  // A new player has it from the start, without a word about it.
  await player({}, async start => {
    await start(async ({ state, ok, plugins }) => {
      const s = await state()
      assert.deepEqual([used(s), s.layout.cover_tint, s.layout.icons, s.layout.list_header, s.layout.list_covers], ['layout.cover', 60, 'quiet', 'cover', true])
      assert.ok(!/新外观/.test(s.status_message || ''))
      await ok('activate-plugin', { plugin_id: 'layout.classic-bottom' })
      assert.equal((await choices(plugins)).look, 1)
    })
    await start(async ({ state }) => assert.equal(used(await state()), 'layout.classic-bottom', 'what is chosen later stays'))
  })

  // An older one that was never changed gets it once.
  await player({ 'active-plugins.json': { preset: 'preset.official-original', changes: {} } }, async start => {
    await start(async ({ state, ok, plugins }) => {
      const s = await state()
      assert.equal(used(s), 'layout.cover')
      assert.match(s.status_message, /新外观/)
      assert.ok(!existsSync(join(plugins, 'overrides', 'layout-cover.plugin.json')), 'nothing of its own to keep')
      assert.equal((await choices(plugins)).look, 1)
      const back = await ok('activate-plugin', { plugin_id: 'layout.apple-music' })
      assert.deepEqual([back.layout.cover_tint, back.layout.slots.home, back.layout.slots['quick-right']], [0, ['recent', 'charts', 'songs'], ['sleep', 'output', 'mcp']])
    })
    await start(async ({ state }) => {
      const s = await state()
      assert.deepEqual([used(s), /新外观/.test(s.status_message || '')], ['layout.apple-music', false], 'who goes back stays there')
    })
  })

  // What the user had set comes along, and the old file is not touched.
  const own = old('layout.apple-music', { sidebar_width: 280, font_size: 18, font_weight: 500, transport_position: 'bottom', lists_shift: 40, free: { volume: [0.5, 0.5] }, slots: { side: ['sleep'], home: ['songs', 'recent', 'charts'] } })
  const full = old('layout.apple-music', { ...own.config, slots: { left: ['controls', 'mode', 'speed'], center: ['now'], right: ['quality', 'lyrics', 'queue', 'layout'], 'quick-left': ['sound'], 'quick-right': ['output', 'mcp'], side: ['sleep'], home: ['songs', 'recent', 'charts'], hidden: [] } })
  for (const saved of [own, full]) await player({ 'active-plugins.json': { preset: 'preset.apple-light', changes: {} }, 'overrides/layout-apple-music.plugin.json': saved }, start => start(async ({ state, ok, plugins }) => {
    const s = await state(), l = s.layout
    assert.deepEqual([used(s), l.cover_tint, l.sidebar_width, l.font_size, l.font_weight, l.transport_position, l.lists_shift], ['layout.cover', 60, 280, 18, 500, 'bottom', 40])
    assert.deepEqual([l.slots.side, l.slots.home, l.free, l.slots['quick-left'], l.slots['quick-right']], [['sleep'], ['songs', 'recent', 'charts', 'lists'], { volume: [0.5, 0.5] }, [], []])
    assert.deepEqual(l.slots.left, ['controls', 'mode', 'speed'])
    assert.deepEqual(l.slots.right, ['quality', 'lyrics', 'queue', 'layout', 'output'])
    assert.equal(JSON.parse(await readFile(join(plugins, 'overrides', 'layout-cover.plugin.json'), 'utf8')).config.layout_version, 1)
    assert.deepEqual(JSON.parse(await readFile(join(plugins, 'overrides', 'layout-apple-music.plugin.json'), 'utf8')), saved)
    const back = (await ok('activate-plugin', { plugin_id: 'layout.apple-music' })).layout
    assert.deepEqual([back.sidebar_width, back.cover_tint, back.slots.side, back.slots.hidden], [280, 0, ['sleep'], ['more', 'lists']])
    assert.deepEqual([back.slots.left, back.slots.right, back.slots['quick-left'], back.slots['quick-right']], [full.config.slots.left, full.config.slots.right, ['sound'], ['output', 'mcp']])
  }))

  // Cover overrides from before the shorter bar: only the untouched bar becomes shorter.
  const cover = config => ({ 'active-plugins.json': { preset: 'preset.official-original', look: 1, changes: {} }, 'overrides/layout-cover.plugin.json': old('layout.cover', config) })
  const originalBar = { right: ['quality', 'lyrics', 'sleep', 'output', 'volume', 'queue', 'layout'], hidden: ['sound', 'mcp'] }
  await player(cover({ slots: originalBar }), start => start(async ({ state }) => {
    const { slots } = (await state()).layout
    assert.deepEqual([slots.left, slots.right], [['controls', 'mode'], ['quality', 'output', 'volume', 'queue', 'more']])
  }))
  await player(cover(own.config), async start => {
    const check = l => assert.deepEqual([l.slots.left, l.slots.right, l.slots.side, l.free], [full.config.slots.left, full.config.slots.right, ['sleep'], own.config.free])
    await start(async ({ state, set }) => { check((await state()).layout); check((await set({ font_size: 17 })).layout) })
    await start(async ({ state }) => check((await state()).layout))
  })
  await player(cover({ ...own.config, layout_version: 1 }), start => start(async ({ state }) => {
    const { slots } = (await state()).layout
    assert.deepEqual([slots.left, slots.right, slots.side], [['controls', 'mode'], ['quality', 'output', 'queue', 'more'], ['sleep']])
  }))

  // Where the new layout cannot be saved the old look stays, with all that was set, and the next start tries again.
  await player({ 'active-plugins.json': { preset: 'preset.apple-light', changes: {} }, 'overrides/layout-apple-music.plugin.json': own }, async start => {
    const taken = plugins => join(plugins, 'overrides', 'layout-cover.plugin.json')
    let at
    await start(async ({ plugins, state }) => { at = plugins; await state() })
    await rm(taken(at)); await mkdir(taken(at))
    await writeFile(join(at, 'active-plugins.json'), JSON.stringify({ preset: 'preset.apple-light', changes: {} }))
    await start(async ({ state }) => {
      const s = await state()
      assert.deepEqual([used(s), s.layout.sidebar_width, s.layout.cover_tint, /新外观/.test(s.status_message || ''), (await choices(at)).look], ['layout.apple-music', 280, 0, false, 0])
    })
    // Whoever then chooses a layout has it at the next start too.
    await start(async ({ ok }) => { await ok('activate-plugin', { plugin_id: 'layout.apple-music' }); assert.equal((await choices(at)).look, 1) })
    await start(async ({ state }) => assert.equal(used(await state()), 'layout.apple-music'))
    await writeFile(join(at, 'active-plugins.json'), JSON.stringify({ preset: 'preset.apple-light', changes: {} }))
    await rm(taken(at), { recursive: true })
    await start(async ({ state }) => {
      const s = await state()
      assert.deepEqual([used(s), s.layout.sidebar_width, s.layout.cover_tint, (await choices(at)).look], ['layout.cover', 280, 60, 1])
    })
  })

  // A file written by hand may hold no colour at all.
  await player({ 'active-plugins.json': { preset: 'preset.apple-light', look: 1, changes: { 'layout.apple-music': true } }, 'overrides/layout-apple-music.plugin.json': { ...own, config: { ...own.config, lyric_back: 'white', lyric_ink: '#12', icons: 'red', cover_tint: 250 } } }, start => start(async ({ state }) => {
    const l = (await state()).layout
    assert.deepEqual([l.lyric_back, l.lyric_ink, l.icons, l.cover_tint, l.sidebar_width], ['', '', '', 100, 280])
  }))

  // So does another layout that was in use.
  await player({ 'active-plugins.json': { preset: 'preset.official-original', changes: { 'layout.zen-compact': true } } }, start => start(async ({ state }) => {
    const s = await state()
    assert.deepEqual([used(s), s.layout.row_height, s.layout.density, s.layout.slots.hidden.includes('charts'), s.layout.slots.home[0]], ['layout.cover', 42, 'compact', true, 'lists'])
  }))

  // Every field is checked, and the colour of a cover is only asked for pictures.
  await player({}, start => start(async ({ web, send, set, ok }) => {
    let s = await set({ cover_tint: 500, icons: '#3366FF', row_parts: ['time', 'x', 'album'] })
    assert.deepEqual([s.layout.cover_tint, s.layout.icons, s.layout.row_parts], [100, '#3366FF', ['album', 'time']])
    for (const layout of [{ icons: 'red' }, { icons: '#12' }, { list_header: 'x' }, { cover_tint: -1 }]) assert.equal((await send('layout', { action: { op: 'set', layout } })).ok, false, JSON.stringify(layout))
    s = await ok('layout', { action: { op: 'reset' } })
    assert.deepEqual([s.layout.cover_tint, s.layout.icons, s.layout.row_parts.length], [60, 'quiet', 4])
    for (const cover of ['', 'file:C:/Windows/win.ini', 'http://127.0.0.1:1/x.png', 'nothing']) assert.equal(await (await fetch(`${web}/api/tone?cover=${encodeURIComponent(cover)}`)).json(), null, cover)
  }))
  // The lyrics page follows the cover until a colour is chosen. The choice stays, goes back in one step, and the assistant can make it.
  await player({}, async start => {
    await start(async ({ web, send, set, ok, state }) => {
      const now = s => [s.layout.lyric_back, s.layout.lyric_ink]
      assert.deepEqual(now(await state()), ['', ''])
      for (const layout of [{ lyric_back: 'white' }, { lyric_ink: '#12' }]) assert.equal((await send('layout', { action: { op: 'set', layout } })).ok, false, JSON.stringify(layout))
      assert.deepEqual(now(await set({ lyric_back: '#26304A', lyric_ink: '#FFD27A' })), ['#26304A', '#FFD27A'])
      assert.deepEqual(now(await set({ lyric_back: '', lyric_ink: '' })), ['', ''])
      const call = { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_layout', arguments: { op: 'set', layout: { lyric_back: '#F4EFE6' } } } }
      await (await fetch(web + '/mcp', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(call) })).text()
      assert.deepEqual(now(await state()), ['#F4EFE6', ''])
      const page = await (await fetch(web)).text()
      assert.ok(page.includes('lyricInk') && page.includes('--on'))
      assert.ok(page.includes('.stage:not(.lyr-mode)'), 'the colour of covers must not hide the one of the lyrics page')
    })
    await start(async ({ state }) => assert.equal((await state()).layout.lyric_back, '#F4EFE6', 'kept over a restart'))
  })
  console.log('look ok')
} finally {
  await sleep(200)
  for (const root of roots) await rm(root, { recursive: true, force: true, maxRetries: 5 }).catch(() => {})
}
