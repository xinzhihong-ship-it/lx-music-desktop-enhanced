// The playlist square of all five platforms: categories, orders, pages, opening a list.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-plaza-'))
await mkdir(join(root, 'plugins'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const start = async () => {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  return [child, line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]]
}
let [child, base] = await start()
try {
  const state = async () => (await fetch(`${base}/api/snapshot`)).json()
  const send = async (cmd, args = {}) => (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const plaza = async (op, args = {}) => {
    const r = await send('plaza', { action: { op, ...args } })
    assert.equal(r.ok, true, `${op} ${JSON.stringify(args)} ${r.error}`)
    return r.snapshot.plaza
  }
  const settled = async (hint, test = v => !v.loading && v.groups.length) => {
    for (let i = 0; i < 200; i++) {
      const v = (await state()).plaza
      if (test(v)) return v
      await sleep(150)
    }
    const v = (await state()).plaza
    assert.fail(`${hint}: ${v.error} ${v.lists.length} lists, ${v.groups.length} groups, loading ${v.loading}`)
  }

  let v = (await state()).plaza
  assert.deepEqual([v.sources.length, v.lists.length, v.loading], [6, 0, false], 'nothing is asked before the page is opened')
  for (const { id: source, name } of v.sources) {
    v = await plaza('open', { source })
    assert.equal(v.lists.length, 0)
    v = await settled(name)
    assert.equal(v.error, '', name)
    assert.ok(v.lists.length >= 15 && v.lists.every(l => l.source === source && l.id > 0 && l.name), name)
    assert.ok(v.lists.filter(l => l.cover.startsWith('http')).length > v.lists.length / 2, name + ' covers')
    assert.ok(v.hot.length > 4 && v.groups.length > 3 && v.groups.every(g => g.tags.length), name + ' categories')
    const first = v.lists.map(l => l.id)
    await plaza('more')
    v = await settled(name + ' second page')
    assert.ok(v.lists.length > first.length, name + ' second page')
    assert.deepEqual(v.lists.slice(0, first.length).map(l => l.id), first)
    assert.equal(new Set(v.lists.map(l => l.id)).size, v.lists.length)
    if (v.sorts.length > 1) {
      const other = v.sorts.find(s => s.id !== v.sort)
      await plaza('open', { sort: other.name })
      v = await settled(name + ' order')
      assert.equal(v.sort, other.id)
      assert.notDeepEqual(v.lists.map(l => l.id).slice(0, first.length), first, name + ' order')
    }
    const tag = v.groups[1].tags[0]
    await plaza('open', { tag: tag.name })
    v = await settled(`${name} ${tag.name}`)
    assert.equal(v.tag.name, tag.name)
    assert.ok(v.lists.length, `${name} ${tag.name}`)
    assert.match((await send('plaza', { action: { op: 'open', tag: '没有这个分类' } })).error, /没有/)
    const list = v.lists[0]
    await send('open-songlist', { source, name: list.name, playlist_id: list.id })
    let s
    for (let i = 0; i < 120 && (s = await state(), s.active_playlist_id !== `songlist:${source}:${list.id}`); i++) await sleep(150)
    assert.ok(s.tracks.length, `${name} opens ${list.name}: ${s.status_message}`)
    await plaza('open', { tag: '', order: 'new' })
    v = await settled(name + ' by date', v => !v.loading && v.lists.length > first.length && v.lists.filter(l => l.created || l.updated).length > v.lists.length / 2)
    const days = v.lists.map(l => Math.max(l.created, l.updated)).filter(Boolean)
    assert.ok(days.every((d, i) => d > 1e9 && d < Date.now() / 1000 + 2e5 && (!i || d <= days[i - 1])), name + ' newest first')
    v = await plaza('open', { order: '播放量从高到低' })
    assert.ok(v.lists.every((l, i) => !i || l.play_count <= v.lists[i - 1].play_count), name + ' most played first')
    await plaza('open', { order: '' })
    console.log(`${name}: ${v.hot.length} hot, ${v.groups.reduce((n, g) => n + g.tags.length, 0)} categories, 「${tag.name}」 ${v.lists.length} lists, 「${list.name}」 ${s.tracks.length} songs`)
  }

  // A platform that is off has no square; the last place is remembered.
  assert.match((await send('plaza', { action: { op: 'open', source: 'bili' } })).error, /没有歌单广场/)
  await plaza('open', { source: 'wy', tag: '华语' })
  v = await settled('NetEase')
  await send('toggle-plugin', { plugin_id: 'source.netease-public' })
  v = (await state()).plaza
  assert.deepEqual([v.sources.length, v.source, v.lists.length], [5, '', 0])
  assert.match((await send('plaza', { action: { op: 'open', source: 'wy' } })).error, /停用/)
  await send('toggle-plugin', { plugin_id: 'source.netease-public' })
  child.kill()
  await once(child, 'exit')
  ;[child, base] = await start()
  const mcp = async args => JSON.parse((await (await fetch(base + '/mcp', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_playlist_square', arguments: args } }) })).json()).result.content[0].text)
  v = await mcp({ op: 'open' })
  assert.deepEqual([v.source, v.tag.name], ['wy', '华语'])
  await settled('after a restart', v => v.lists.length > 0)
  console.log('playlist square verified')
} finally {
  child.kill()
  await sleep(300)
  await rm(root, { recursive: true, force: true, maxRetries: 5 }).catch(() => {})
}
