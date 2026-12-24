// Playlists found by a search: their dates, the orders to show them in, and what is remembered.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-found-'))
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
  const send = async (cmd, args = {}, ok = true) => {
    const r = await (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    assert.equal(r.ok, ok, `${cmd} ${JSON.stringify(args)} ${r.error}`)
    return r.ok ? r.snapshot : r.error
  }
  const order = (order, ok) => send('search', { action: { op: 'order', order } }, ok)
  const day = l => Math.max(l.created, l.updated)
  const settled = async (hint, test) => {
    let s
    for (let i = 0; i < 160; i++) {
      s = await state()
      if (!s.catalog_loading && !s.search.loading_more && test(s.search_songlists, s)) return s
      await sleep(150)
    }
    assert.fail(`${hint}: ${s.search.error} ${s.search_songlists.length} lists, ${s.search_songlists.filter(day).length} with a date`)
  }
  const sorted = (lists, of) => lists.every((l, i) => !i || of(l) <= of(lists[i - 1]))

  let s = await state()
  assert.deepEqual(s.search.orders.map(o => o.id), ['', 'new', 'old', 'plays', 'songs'])
  assert.match(await order('?', false), /没有这种排序/)
  for (const [source, name] of [['wy', '网易云'], ['tx', 'QQ'], ['kg', '酷狗'], ['kw', '酷我'], ['mg', '咪咕'], ['qs', '汽水'], ['all', '聚合']]) {
    await send('search-online', { query: '周杰伦', source, search_lists: true })
    s = await settled(name + ' dates', lists => lists.length && lists.filter(day).length > lists.length * .8)
    const [lists, days] = [s.search_songlists, s.search_songlists.filter(day).length]
    assert.ok(lists.every(l => !day(l) || day(l) > 1e9 && day(l) < Date.now() / 1000 + 2e5), name + ' dates make sense')
    // Several pages are put in order together.
    await order('new')
    s = await settled(name + ' by date', (all, s) => (all.length > lists.length || !s.search.more || all.length >= 150) && all.filter(day).length > all.length * .8)
    const all = s.search_songlists
    assert.ok(sorted(all.filter(day), day) && !all.slice(all.filter(day).length).some(day), name + ' newest first, without a date last')
    s = await order('播放量从高到低')
    assert.ok(sorted(s.search_songlists, l => l.play_count), name + ' most played first')
    s = await order('songs')
    assert.ok(sorted(s.search_songlists, l => l.track_count), name + ' most songs first')
    s = await order('')
    // Of several platforms the pages differ a little from one time to the next.
    assert.deepEqual(s.search_songlists.slice(0, 5).map(l => l.id), lists.slice(0, 5).map(l => l.id), name + ' order of the platform')
    console.log(`${name}: ${days} of ${lists.length} with a date, ${all.length} put in order`)
  }

  // Songs are not touched by it, and the order stays for the next start.
  await order('new')
  await send('search-online', { query: '周杰伦', source: 'kw', search_lists: false })
  s = await settled('songs', (_, s) => s.tracks.length)
  assert.equal(s.search_songlists.length, 0)
  child.kill()
  await once(child, 'exit')
  ;[child, base] = await start()
  s = await state()
  assert.equal(s.search.order, 'new')
  const mcp = async args => JSON.parse((await (await fetch(base + '/mcp', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_search_music', arguments: args } }) })).json()).result.content[0].text)
  assert.equal((await mcp({ order: 'old' })).search.order, 'old')
  await mcp({ query: '周杰伦', source: 'tx', search_lists: true, order: 'plays' })
  s = await settled('by MCP', lists => lists.length > 30)
  assert.ok(sorted(s.search_songlists, l => l.play_count))
  console.log('remembered, songs untouched, MCP ok')
} finally {
  child.kill()
  await sleep(300)
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
