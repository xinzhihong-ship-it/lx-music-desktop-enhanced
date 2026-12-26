// Custom sources end to end: import, state, order, quality test, playback, another platform, removal.
// Runs without Node.js on the PATH, because the program must not need it.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readdir, rm } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)

// Five minutes of silence, 48 kHz, 16 bit, stereo.
const bytes = 48000 * 4 * 300
const wav = Buffer.alloc(44 + bytes)
wav.write('RIFF', 0); wav.writeUInt32LE(36 + bytes, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16)
wav.writeUInt16LE(1, 20); wav.writeUInt16LE(2, 22); wav.writeUInt32LE(48000, 24); wav.writeUInt32LE(192000, 28)
wav.writeUInt16LE(4, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(bytes, 40)

let base = ''
const asked = []
const script = (name, platforms, extra = '') => `/**\n * @name ${name}\n * @version 1.0.${name.length}\n * @author 检查\n */
const { EVENT_NAMES, on, send, request } = lx
on(EVENT_NAMES.request, ({ source, action, info }) => new Promise((resolve, reject) => {
  if (info.type === '320k') return reject(new Error('no 320k'))
  request('${base}/key', (err, resp) => err ? reject(err) : resolve('${base}/song/' + encodeURIComponent('${name}') + '/' + source + '/' + info.type + '?k=' + resp.body.key))
}))
const one = { type: 'music', actions: ['musicUrl'], qualitys: ['128k', '320k', 'flac', 'hires', 'master'] }
send(EVENT_NAMES.inited, { sources: { ${platforms.map(p => `${p}: one`).join(', ')} } })
${extra}`
const server = createServer((req, res) => {
  asked.push(req.url)
  if (req.url === '/a/index.js') return res.end(script('甲源', ['wy'], `send(EVENT_NAMES.updateAlert, { log: '修好了一些歌', updateUrl: '${base}/new' })`))
  if (req.url === '/b/index.js') return res.end(script('乙源', ['wy', 'tx']))
  if (req.url === '/page.js') return res.end('<!DOCTYPE html><html></html>')
  if (req.url === '/key') { res.setHeader('Content-Type', 'application/json'); return res.end('{"key":7}') }
  if (req.url.startsWith('/song/')) {
    const part = /bytes=(\d+)-(\d*)/.exec(req.headers.range || '')
    res.setHeader('Content-Type', 'audio/wav')
    if (!part) { res.setHeader('Content-Length', wav.length); return res.end(wav) }
    const [from, to] = [Number(part[1]), Math.min(part[2] ? Number(part[2]) : Infinity, wav.length - 1)]
    res.writeHead(206, { 'Content-Range': `bytes ${from}-${to}/${wav.length}`, 'Content-Length': to - from + 1 })
    return res.end(wav.subarray(from, to + 1))
  }
  res.statusCode = 404; res.end()
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
base = `http://127.0.0.1:${server.address().port}`

const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }
for (const key of Object.keys(env)) if (key.toLowerCase() === 'path') env[key] = `${process.env.SystemRoot}\\System32`
async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async () => (await fetch(web + '/api/snapshot')).json()
    const command = async (cmd, args = {}) => (await fetch(web + '/api/command', {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }),
    })).json()
    const ok = async (cmd, args) => {
      const result = await command(cmd, args)
      assert.equal(result.ok, true, `${cmd} ${result.error}`)
      return result
    }
    const until = async (what, test, seconds = 25) => {
      let s
      for (let i = 0; i < seconds * 10; i++) {
        s = await state()
        const found = test(s)
        if (found) return found === true ? s : found
        await sleep(100)
      }
      assert.fail(`${what}: ${s.status_message} ${JSON.stringify(s.sources)} ${JSON.stringify(s.playback)}`)
    }
    await check({ web, state, command, ok, until })
  } finally {
    child.kill()
    await once(child, 'exit')
  }
}
const names = s => s.sources.scripts.map(x => x.name)

await run(async ({ web, state, command, ok, until }) => {
  assert.deepEqual((await state()).sources.scripts, [])
  assert.equal((await command('import-lx-source-online', { url: 'file:///x' })).ok, false)
  await ok('import-lx-source-online', { url: base + '/page.js' })
  await until('web page refused', s => s.status_message?.includes('网页'))
  await ok('import-lx-source-online', { url: base + '/a/index.js' })
  const a = await until('first script ready', s => s.sources.scripts.find(x => x.name === '甲源' && x.phase === 'ready'))
  assert.deepEqual(a.platforms.map(p => p.platform), ['wy'])
  assert.deepEqual(a.platforms[0].qualities, ['母带', 'Hi-Res', '无损', '320K', '128K'])
  assert.equal(a.update, '修好了一些歌')
  assert.equal(a.running && a.memory_kb >= 0, true)
  await ok('import-lx-source-online', { url: base + '/a/index.js' })
  await until('same script refused', s => s.status_message?.includes('相同'))
  await ok('import-lx-source-online', { url: base + '/b/index.js' })
  const b = await until('second script ready', s => s.sources.scripts.find(x => x.name === '乙源' && x.phase === 'ready'))
  assert.notEqual(a.id, b.id)
  assert.equal((await state()).playback.active_lx_source, b.id)
  console.log('import, state, update notice and equal file names ok')

  assert.deepEqual(names(await state()), ['甲源', '乙源'])
  await ok('sources', { action: { op: 'move', id: b.id, delta: -1 } })
  assert.deepEqual(names(await state()), ['乙源', '甲源'])
  await ok('sources', { action: { op: 'alerts', id: a.id, enabled: false } })
  await ok('set-active-lx-source', { source_id: 'auto' })

  assert.equal((await command('sources', { action: { op: 'test', words: {} } })).ok, false)
  await ok('sources', { action: { op: 'test', scripts: [a.id, b.id], words: { wy: '海阔天空 Beyond', tx: '海阔天空 Beyond' } } })
  const t = await until('quality test', s => !s.sources.test.running && s.sources.test, 60)
  assert.deepEqual(t.blocks.map(x => [x.script, x.platform]), [['甲源', 'wy'], ['甲源', 'tx'], ['乙源', 'wy'], ['乙源', 'tx']])
  const row = (block, level) => block.rows.find(r => r.level === level)
  assert.match(t.blocks[0].song, /海阔天空/)
  assert.deepEqual(row(t.blocks[0], '无损'), { level: '无损', kind: 'pass', got: 'FLAC 无损', detail: 'WAV · 48kHz · 16bit · 54.9MB' })
  assert.deepEqual([row(t.blocks[0], '超清母带').kind, row(t.blocks[0], '超清母带').got], ['less', 'FLAC 无损'])
  assert.deepEqual([row(t.blocks[0], '极高').kind, row(t.blocks[0], '极高').detail], ['failed', 'no 320k'])
  assert.equal(t.blocks[1].rows[0].kind, 'unsupported')
  assert.equal(t.blocks[3].best, 'FLAC 无损')
  console.log('quality test ok')

  await ok('set-volume', { volume: 0 })
  await ok('set-preferred-quality', { quality: 'master' })
  await ok('search-online', { query: '海阔天空 Beyond', source: 'wy', search_lists: false })
  let s = await until('search', s => !s.catalog_loading && s.tracks.length && s.tracks[0].platform === 'wy' && s)
  asked.length = 0
  await ok('play-track', { track_id: s.tracks[0].id })
  s = await until('playback', s => s.playback.playing && !s.playback.loading && s.playback.position_ms > 300 && s)
  // The song itself has no more than FLAC, so nothing better was asked for.
  assert.deepEqual([s.playback.quality, s.playback.quality_lowered], ['无损', false], s.playback.quality_detail)
  assert.match(s.playback.quality_detail, /16bit.*没有臻品母带/)
  assert.match(asked.find(u => u.startsWith('/song/')), new RegExp(encodeURIComponent('乙源') + '/wy/'))
  console.log('plays through the first script,', s.playback.quality_detail)

  // Kuwo has no script: the same song of another platform takes its place.
  await ok('search-online', { query: '海阔天空 Beyond', source: 'kw', search_lists: false })
  s = await until('search', s => !s.catalog_loading && s.tracks.length && s.tracks[0].platform === 'kw' && s)
  await ok('play-track', { track_id: s.tracks[0].id })
  s = await until('other platform', s => s.playback.playing && !s.playback.loading && s.playback.current_track?.platform === 'kw' && s, 40)
  assert.match(s.status_message, /已换用/)
  console.log(s.status_message)

  const mcp = await (await fetch(web + '/mcp', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_sources', arguments: { op: 'status' } } }) })).json()
  assert.match(JSON.stringify(mcp), /乙源/)
  await ok('create-user-plugin', { group_id: 'source', slug: 'mine', name: '我的音源' })
  await ok('sources', { action: { op: 'start', id: 'user.source.mine' } })
  await until('template works', s => s.sources.scripts.find(x => x.name === '我的音源' && x.phase === 'ready'))
  await ok('remove-user-plugin', { plugin_id: 'user.source.mine' })
  assert.deepEqual(names(await state()), ['乙源', '甲源'])
  assert.equal((await readdir(join(plugins, '.removed'))).length, 2)
  // An official plugin goes without leaving a file behind, and the imported sources stay for when it is back.
  await ok('remove-user-plugin', { plugin_id: 'source.lx-sandbox' })
  assert.equal((await readdir(join(plugins, '.removed'))).length, 2)
  assert.ok(!(await state()).plugins.some(p => p.manifest.id === 'source.lx-sandbox'))
  await ok('market', { action: { op: 'install', id: 'source.lx-sandbox' } })
  await until('official one is back', s => s.plugins.some(p => p.manifest.id === 'source.lx-sandbox') && names(s).length === 2)
  console.log('MCP, template and removal ok')
})
await run(async ({ state }) => {
  const s = await state()
  assert.deepEqual(names(s), ['乙源', '甲源'])
  assert.equal(s.sources.scripts[1].alerts, false)
  // Nothing starts before it is needed.
  assert.equal(s.sources.scripts.every(x => x.phase === 'unknown' && !x.running), true)
  assert.equal(s.sources.test.words.wy, '海阔天空 Beyond')
  console.log('order, notice and words survive a restart')
})
server.close()
console.log('sources: all checks passed')
await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
