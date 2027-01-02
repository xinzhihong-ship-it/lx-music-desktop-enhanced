// Search page: popular words, suggestions, and results page after page on the real platforms.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
await mkdir(join(root, 'plugins'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const post = async (path, body) => (await fetch(base + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
  const state = async () => (await fetch(base + '/api/snapshot')).json()
  const cmd = async (cmd, args = {}) => {
    const r = await post('/api/command', { cmd, ...args })
    assert.equal(r.ok, true, `${cmd} ${r.error}`)
    return r.snapshot
  }
  const search = (op, args = {}) => cmd('search', { action: { op, ...args } })
  const until = async (test, hint) => {
    for (const end = Date.now() + 40000; ;) {
      const s = await state()
      if (test(s)) return s
      if (Date.now() > end) assert.fail(`${hint}: ${s.status_message} ${JSON.stringify(s.search).slice(0, 300)}`)
      await sleep(150)
    }
  }
  const platforms = ['wy', 'tx', 'kg', 'kw', 'mg']

  for (const source of platforms) {
    await search('hot', { source })
    const { search: v } = await until(s => s.search.hot.length === 1 && s.search.hot[0].source === source, source + ' hot')
    assert.ok(v.hot[0].words.length > 5 && v.hot[0].words.length <= 30)
  }
  await search('hot', { source: 'all' })
  assert.deepEqual((await until(s => !s.search.hot_loading, 'all hot')).search.hot.map(h => h.source), platforms)
  // A platform without words of its own borrows them.
  await search('hot', { source: 'bili' })
  assert.deepEqual((await state()).search.hot.map(h => h.source), ['kw'])
  console.log('popular words of every platform')

  for (const source of platforms) {
    await search('tips', { source, text: '' })
    await search('tips', { source, text: ' 周杰 ' })
    const { search: v } = await until(s => s.search.tips_for === '周杰', source + ' tips')
    assert.equal(v.tips_for, '周杰')
    assert.ok(v.tips.length <= 10 && v.tips.some(w => w.includes('周杰')), v.tips.join())
  }
  // Only the last word counts, and an address goes nowhere.
  await search('tips', { source: 'kw', text: '周' })
  await search('tips', { source: 'kw', text: '邓紫棋' })
  assert.ok((await until(s => s.search.tips_for === '邓紫棋', 'last tips')).search.tips.every(w => /邓紫棋|g\.?e\.?m/i.test(w)))
  assert.deepEqual((await search('tips', { source: 'kw', text: 'https://music.163.com/playlist?id=1' })).search.tips, [])
  console.log('suggestions of every platform')

  for (const source of [...platforms, 'all']) {
    await cmd('search-online', { source, query: '周杰伦' })
    let s = await until(s => !s.catalog_loading, source + ' songs')
    if (source === 'tx' && /暂时限制了搜索|（2001）/.test(s.status_message + s.search.error)) {
      // QQ stops answering a network that searched a lot. Said openly, since nothing was checked here.
      console.log('tx NOT CHECKED, QQ refuses this network for now:', s.search.error || s.status_message, s.tracks.length)
      continue
    }
    const first = s.tracks.map(t => t.id)
    assert.ok(first.length > 10 && s.search.more, `${source} ${s.status_message} ${first.length} ${s.search.more}`)
    for (let page = 2; page <= 3; page++) {
      const before = s.tracks.length
      await search('more')
      s = await until(s => !s.search.loading_more, source + ' more songs')
      assert.equal(s.search.error, '', source)
      assert.ok(s.tracks.length > before, `${source} page ${page}`)
    }
    assert.deepEqual(s.tracks.slice(0, first.length).map(t => t.id), first)
    assert.equal(new Set(s.tracks.map(t => t.id)).size, s.tracks.length, source + ' repeats songs')
    await cmd('search-online', { source, query: '钢琴', search_lists: true })
    s = await until(s => !s.catalog_loading, source + ' playlists')
    const cards = s.search_songlists.length
    assert.ok(cards > 5 && s.search.more, `${source} ${s.status_message} ${cards}`)
    await search('more')
    s = await until(s => !s.search.loading_more, source + ' more playlists')
    assert.ok(s.search_songlists.length > cards, source)
    console.log(source, 'songs', first.length, '->', 'playlists', cards, '->', s.search_songlists.length)
  }

  // Nothing found, and pages that belong to a list no longer shown.
  await cmd('search-online', { source: 'kw', query: 'qzxjvkwpqzzxqjx' })
  let s = await until(s => !s.catalog_loading, 'no match')
  assert.ok(s.search.error && !s.search.more && !s.tracks.length, JSON.stringify(s.search))
  await cmd('search-online', { source: 'kw', query: '林俊杰' })
  await until(s => s.search.more, 'songs')
  await search('more')
  await cmd('open-playlist', { playlist_id: 'native:favorites' })
  s = await until(s => !s.search.loading_more, 'late page')
  assert.ok(s.active_playlist_id === 'native:favorites' && !s.search.more && !s.tracks.length)
  const absent = await post('/api/command', { cmd: 'open-playlist', playlist_id: 'native:missing-list' })
  assert.equal(absent.ok, false)
  assert.equal((await state()).active_playlist_id, 'native:favorites')

  for (const plugin_id of ['library.hot-search', 'library.search-tips']) await cmd('toggle-plugin', { plugin_id })
  await search('tips', { source: 'kw', text: '周杰伦' })
  s = await state()
  assert.ok(!s.search.hot.length && !s.search.tips.length && !s.search.tips_for)
  assert.equal((await post('/api/command', { cmd: 'search', action: { op: 'hot', source: 'kw' } })).ok, false)
  for (const plugin_id of ['library.hot-search', 'library.search-tips']) await cmd('toggle-plugin', { plugin_id })

  const mcp = async (name, args) => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } })).result.content[0].text)
  await mcp('lx_search_words', { op: 'hot', source: 'wy' })
  await until(s => s.search.hot[0]?.source === 'wy', 'MCP hot')
  await mcp('lx_search_music', { query: '陈奕迅', source: 'kw' })
  s = await until(s => s.search.more, 'MCP search')
  await mcp('lx_search_music', { more: true })
  assert.ok((await until(n => n.tracks.length > s.tracks.length, 'MCP more')).tracks.length)
  console.log('plugins off, late answers and MCP')
} finally {
  const closed = once(child, 'exit')
  child.kill()
  await closed
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
}
