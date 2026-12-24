// Lyrics for a song: files, text, the shift of each song, and a search on the real platforms.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-')), plugins = join(root, 'plugins'), music = join(root, 'music')
await mkdir(plugins)
await mkdir(music)
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const wav = seconds => {
  const bytes = 16000 * seconds, b = Buffer.alloc(44 + bytes)
  b.write('RIFF', 0); b.writeUInt32LE(36 + bytes, 4); b.write('WAVEfmt ', 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22)
  b.writeUInt32LE(8000, 24); b.writeUInt32LE(16000, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write('data', 36); b.writeUInt32LE(bytes, 40)
  return b
}
const one = join(music, '周杰伦 - 晴天.wav'), two = join(music, 'b.wav')
await writeFile(one, wav(269))
await writeFile(two, wav(30))
await writeFile(join(music, '周杰伦 - 晴天.lrc'), '[00:01.00]自带歌词')
await writeFile(join(music, 'b.lrc'), '[00:01.00]第二首')
await writeFile(join(root, 'other.lrc'), '[00:01.00]<0,500>另<500,500>一份\n[00:03.00]第二行')
await writeFile(join(root, 'other.tlrc'), '[00:01.00]another')
await writeFile(join(root, 'plain.txt'), '没有时间')
// As many Chinese players write it.
await writeFile(join(root, 'gbk.lrc'), Buffer.concat([Buffer.from('[00:01.00]'), Buffer.from([0xb8, 0xe8, 0xb4, 0xca])]))

async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const post = async (path, body) => (await fetch(base + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const state = async () => (await fetch(base + '/api/snapshot')).json()
    const raw = (cmd, args = {}) => post('/api/command', { cmd, ...args })
    const cmd = async (name, args) => { const r = await raw(name, args); assert.equal(r.ok, true, `${name} ${r.error}`); return r.snapshot }
    const until = async (what, test, seconds = 40) => {
      let s
      for (const end = Date.now() + seconds * 1000; Date.now() < end;) { s = await state(); if (test(s)) return s; await sleep(60) }
      assert.fail(`${what}: ${s.status_message} ${JSON.stringify(s.lyric_finder).slice(0, 400)} ${JSON.stringify(s.lyrics_lines).slice(0, 200)}`)
    }
    await cmd('set-volume', { volume: 0 })
    const first = text => until(text, s => s.lyrics_lines[0]?.text === text)
    const find = (op, args = {}) => cmd('lyric-finder', { action: { op, ...args } })
    const refused = async (op, args, why) => { const r = await raw('lyric-finder', { action: { op, ...args } }); assert.equal(r.ok, false, op); assert.match(r.error, why) }
    await check({ post, state, raw, cmd, until, first, find, refused, play: async path => cmd('play-track', { track_id: 'path:' + path }) })
  } finally {
    const closed = once(child, 'exit')
    child.kill()
    await closed
  }
}

try {
  await run(async ({ post, state, raw, cmd, until, first, find, refused, play }) => {
    await cmd('import-local-paths', { paths: [one, two] })
    await play(one)
    await first('自带歌词')

    // A file and its translation, then text, then the usual lyrics again.
    await find('import', { path: join(root, 'other.lrc') })
    let s = await first('另一份')
    assert.equal(s.lyrics_lines[0].translation, 'another')
    assert.equal(s.lyrics_lines[0].words.length, 2)
    assert.equal(s.lyric_finder.chosen, 'other.lrc')
    await find('import', { path: join(root, 'gbk.lrc') })
    await first('歌词')
    await refused('import', { path: join(root, 'plain.txt') }, /时间/)
    await refused('import', { path: join(root, 'none.lrc') }, /无法读取/)
    await refused('write', { text: '没有时间' }, /时间/)
    await first('歌词')
    await find('write', { text: '[00:01.00]手写\n[00:02.00]两行' })
    s = await first('手写')
    assert.equal(s.lyric_finder.chosen, '自己填写的歌词')
    console.log('files and text')

    // Every song has its own shift.
    // Exactly there, a step of any size, and the usual one as a choice of the user.
    s = await cmd('adjust-lyric-offset', { to_ms: -1230 })
    assert.equal(s.playback.lyric_offset_ms, -1230)
    s = await cmd('adjust-lyric-offset', { delta_ms: 50 })
    assert.equal(s.playback.lyric_offset_ms, -1180)
    assert.equal(s.options.lyric_step, 500)
    s = await cmd('options', { action: { op: 'set', settings: { lyric_step: 250 } } })
    assert.equal(s.options.lyric_step, 250)
    await cmd('adjust-lyric-offset', { reset: true })
    await cmd('adjust-lyric-offset', { delta_ms: 1500, reset: false })
    await play(two)
    s = await first('第二首')
    assert.deepEqual([s.playback.lyric_offset_ms, s.lyric_finder.chosen], [0, ''])
    await cmd('adjust-lyric-offset', { delta_ms: -300, reset: false })
    await play(one)
    s = await first('手写')
    assert.equal(s.playback.lyric_offset_ms, 1500)

    s = await cmd('options', { action: { op: 'set', settings: { lyric_size: 999, lyric_align: 'center', lyric_view: 'nonsense', lyric_words: false } } })
    assert.deepEqual([s.options.lyric_size, s.options.lyric_align, s.options.lyric_view, s.options.lyric_words], [200, 'center', 'scroll', false])
  })
  await run(async ({ post, state, raw, cmd, until, first, find, refused, play }) => {
    await cmd('import-local-paths', { paths: [one, two] })
    await play(two)
    let s = await first('第二首')
    assert.equal(s.playback.lyric_offset_ms, -300)
    await play(one)
    s = await first('手写')
    assert.equal(s.playback.lyric_offset_ms, 1500)
    s = await find('restore')
    assert.equal(s.playback.lyric_offset_ms, 0)
    s = await first('自带歌词')
    assert.equal(s.lyric_finder.chosen, '')
    console.log('shift of each song, after a restart too')

    // The real platforms.
    await find('open')
    s = await until('found songs', s => s.lyric_finder.open && !s.lyric_finder.loading)
    let d = s.lyric_finder
    assert.ok(d.found.length > 10, `${d.text} ${d.found.length} ${d.failed}`)
    assert.ok(/晴天/.test(d.text) && /晴天/.test(d.found[0].title) && !d.found[0].doubtful, JSON.stringify(d.found[0]))
    const from = d.found.findIndex(f => f.doubtful)
    assert.ok(from < 0 || d.found.slice(0, 3).every(f => /晴天/.test(f.title)))
    console.log('found', d.found.length, 'songs on', new Set(d.found.map(f => f.source)).size, 'platforms', d.failed.length ? 'without ' + d.failed : '')
    await refused('preview', { id: 'kw_none' }, /先搜索/)
    await refused('search', { source: 'xx' }, /没有这个平台/)

    await find('search', { text: '晴天 周杰伦', source: 'kg' })
    d = (await until('one platform', s => !s.lyric_finder.loading)).lyric_finder
    assert.ok(d.found.length && d.found.every(f => f.source === 'kg'), d.failed.join())
    const id = d.found.find(f => !f.doubtful)?.id || d.found[0].id
    await find('preview', { id })
    d = (await until('preview', s => !s.lyric_finder.preview.loading)).lyric_finder
    assert.equal(d.preview.error, '')
    assert.ok(d.preview.id === id && d.preview.lines.length > 2, JSON.stringify([d.found.slice(0, 3), d.preview]).slice(0, 900))
    await find('use', { id })
    s = await until('used', s => s.lyrics_lines.length === d.preview.lines.length)
    assert.match(s.lyric_finder.chosen, /^酷狗音乐 · /)

    // Without a look at it first, through MCP.
    const mcp = async args => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_lyrics', arguments: args } })).result.content[0].text)
    await mcp({ op: 'search', text: '晴天 周杰伦', source: 'kw' })
    let m
    for (let i = 0; i < 200; i++) { m = await mcp({ op: 'status' }); if (!m.finder.loading) break; await sleep(100) }
    assert.ok(m.finder.found.length, m.finder.failed.join())
    await mcp({ op: 'use', id: m.finder.found[0].id })
    s = await until('used by MCP', s => /^酷我音乐/.test(s.lyric_finder.chosen) && s.lyrics_lines.length > 20)

    // A search belongs to its song, and nothing is left of it without the plugin.
    await play(two)
    s = await first('第二首')
    assert.ok(!s.lyric_finder.open && !s.lyric_finder.found.length)
    await cmd('toggle-plugin', { plugin_id: 'lyrics.finder' })
    await refused('open', {}, /停用/)
    assert.equal((await play(one)).lyric_finder.chosen, '')
    console.log('chosen on two platforms, plugin off')
  })
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
}
