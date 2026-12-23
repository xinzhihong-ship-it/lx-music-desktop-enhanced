// Comments of all five platforms, the lean state for browsers and the lyric fields of the open API.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, writeFile, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-comments-'))
const plugins = join(root, 'plugins')
await mkdir(plugins)
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async (have = '') => (await fetch(`${base}/api/snapshot${have && '?have=' + have}`)).json()
  const send = async (cmd, args = {}) => (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const command = async (cmd, args) => {
    const r = await send(cmd, args)
    assert.equal(r.ok, true, `${cmd} ${r.error}`)
    return r
  }
  const until = async (test, hint) => {
    for (let i = 0; i < 200; i++) {
      const s = await state()
      if (test(s)) return s
      await sleep(150)
    }
    const s = await state(); assert.fail(`${hint}: ${s.status_message} ${s.catalog_loading} ${s.last_search_source} ${s.tracks[0]?.id}`)
  }
  const talk = (op, args = {}) => command('comments', { action: { op, ...args } })

  // Nothing is asked before the comments are opened.
  let s = await state()
  assert.equal(s.comments.enabled, true)
  assert.equal(s.comments.open, false)
  assert.equal((await talk('open')).snapshot.comments.available, false, 'the built-in sample has none')
  await talk('close')

  for (const source of ['wy', 'tx', 'kg', 'kw', 'mg']) {
    await command('search-online', { query: '晴天 周杰伦', source })
    s = await until(s => !s.catalog_loading && s.last_search_source === source && s.tracks[0]?.id.startsWith('id:'), source + ' search')
    await talk('open', { track_id: s.tracks[0].id })
    const done = s => !s.comments.hot.loading && !s.comments.new.loading
    s = await until(done, source + ' comments')
    const { hot, new: fresh, title, platform } = s.comments
    assert.equal(hot.error + fresh.error, '', source)
    assert.ok(hot.list.length && fresh.list.length, `${source} has comments`)
    assert.ok(fresh.list.some(c => c.time > 1.2e12) && hot.list.every(c => c.user || c.text), source + ' fields')
    assert.ok(hot.list[0].likes > 0, source + ' likes')
    const first = hot.list.map(c => c.text)
    await talk('more', { hot: true })
    s = await until(done, source + ' more')
    assert.ok(s.comments.hot.list.length > first.length && s.comments.hot.list.length > 20, source + ' second page')
    assert.deepEqual(s.comments.hot.list.slice(0, first.length).map(c => c.text), first)
    console.log(`${platform}「${title}」 hot ${hot.total}, new ${fresh.total}`)
  }

  // A browser gets only what changed.
  const full = await state('x:0')
  assert.deepEqual(full.same, [])
  const have = Object.entries(full.stamps).map(e => e.join(':')).join(',')
  let lean = await state(have)
  assert.ok(lean.same.includes('tracks') && lean.same.includes('comments.hot.list') && lean.same.includes('plugins'))
  assert.equal(lean.tracks.length + lean.plugins.length + lean.comments.hot.list.length, 0)
  await command('toggle-like', { track_id: full.tracks[0].id })
  lean = await state(have)
  assert.ok(!lean.same.includes('tracks') && lean.tracks[0].liked && lean.same.includes('plugins'))
  await talk('close')
  assert.equal((await state()).comments.open, false)

  // Local lyrics come at once, although the missing cover is looked up on the network.
  const song = join(root, '无封面.wav')
  const wav = Buffer.alloc(44 + 8000 * 2 * 20)
  wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20)
  wav.writeUInt16LE(1, 22); wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40)
  await writeFile(song, wav)
  await writeFile(song.replace('.wav', '.lrc'), '[00:01.000]你好\n[00:03.000]再见\n')
  await writeFile(song.replace('.wav', '.lxlyric'), '[00:01.000]<0,300>你<300,400>好\n[00:03.000]<0,200>再<200,200>见\n')
  await command('import-local-paths', { paths: [song] })
  s = await until(s => s.tracks.length === 1 && s.tracks[0].id.startsWith('path:'), 'import')
  const start = Date.now()
  await command('play-track', { track_id: s.tracks[0].id })
  s = await until(s => s.lyrics_lines.length === 2, 'local lyrics')
  assert.ok(Date.now() - start < 1500, `lyrics took ${Date.now() - start} ms`)
  assert.equal(s.lyrics_lines[0].words.length, 2)
  const api = await (await fetch(base + '/status?filter=lxlyric,picUrl,name')).json()
  assert.equal(api.lxlyric, '[00:01.000]<0,300>你<300,400>好\n[00:03.000]<0,200>再<200,200>见')
  assert.equal(api.picUrl, '')
  // The position goes on between two reports of the player.
  s = await until(s => s.playback.playing && s.playback.position_ms > 0, 'playing')
  const places = []
  for (let i = 0; i < 12; i++) { places.push((await state()).playback.position_ms); await sleep(30) }
  assert.ok(new Set(places).size > 8 && places.at(-1) > places[0], places.join(' '))

  const local = await command('comments', { action: { op: 'open' } })
  assert.equal(local.snapshot.comments.available, false)

  await command('toggle-plugin', { plugin_id: 'integration.song-comments' })
  s = await until(s => !s.comments.enabled && !s.comments.open, 'plugin off')
  assert.match((await send('comments', { action: { op: 'open' } })).error, /停用/)

  const mcp = await (await fetch(base + '/mcp', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_comments', arguments: { op: 'status' } } }) })).json()
  assert.equal(JSON.parse(mcp.result.content[0].text).enabled, false)
  console.log('comments, lean state and lyrics verified')
} finally {
  child.kill()
  await once(child, 'exit').catch(() => {})
  await rm(root, { recursive: true, force: true }).catch(() => {})
}
