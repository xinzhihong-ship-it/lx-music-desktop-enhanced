// New versions of custom sources: at once when the server of a script refuses it, now and then by itself, and when
// the user asks. What the user changed is never replaced by itself.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const root = await mkdtemp(join(tmpdir(), 'lx-renew-')), plugins = join(root, 'plugins')
await mkdir(plugins)
const wav = Buffer.alloc(44 + 192000 * 60)
wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(2, 22)
wav.writeUInt32LE(48000, 24); wav.writeUInt32LE(192000, 28); wav.writeUInt16LE(4, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40)

let base = '', offered = 1, needed = 1, body = null, asked = 0
const script = v => `/**\n * @name 会变的源\n * @version ${v}\n * @author 检查\n */
const { EVENT_NAMES, on, send, request } = lx
on(EVENT_NAMES.request, ({ info }) => new Promise((resolve, reject) => request('${base}/link?v=${v}', (err, resp) => err ? reject(err) : resp.body.url ? resolve(resp.body.url) : reject(new Error(resp.body.msg)))))
send(EVENT_NAMES.inited, { sources: { wy: { type: 'music', actions: ['musicUrl'], qualitys: ['128k'] } } })
`
const server = createServer((req, res) => {
  const url = new URL(req.url, base)
  if (url.pathname === '/s.js') { asked++; return res.end(body ?? script(offered)) }
  if (url.pathname === '/link') { res.setHeader('Content-Type', 'application/json'); return res.end(JSON.stringify(+url.searchParams.get('v') >= needed ? { url: base + '/song.wav' } : { msg: '音源脚本协议版本过低，请更新脚本，访问 a.example 获取' })) }
  if (url.pathname === '/song.wav') {
    const part = /bytes=(\d+)-(\d*)/.exec(req.headers.range || ''); res.setHeader('Content-Type', 'audio/wav')
    if (!part) { res.setHeader('Content-Length', wav.length); return res.end(wav) }
    const from = +part[1], to = Math.min(part[2] ? +part[2] : Infinity, wav.length - 1)
    res.writeHead(206, { 'Content-Range': `bytes ${from}-${to}/${wav.length}`, 'Content-Length': to - from + 1 }); return res.end(wav.subarray(from, to + 1))
  }
  res.statusCode = 404; res.end()
}).listen(0, '127.0.0.1')
await once(server, 'listening'); base = `http://127.0.0.1:${server.address().port}`

async function run(more, check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1', ...more }, windowsHide: true })
  try {
    const web = String((await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) }))[0]).match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async () => (await fetch(web + '/api/snapshot')).json()
    const command = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    const ok = async (cmd, args) => { const r = await command(cmd, args); assert.equal(r.ok, true, `${cmd} ${r.error}`); return r }
    const until = async (what, test, seconds = 20) => {
      let s
      for (let i = 0; i < seconds * 10; i++) { s = await state(); const got = test(s); if (got) return got === true ? s : got; await sleep(100) }
      assert.fail(`${what}: ${s.status_message} ${JSON.stringify(s.sources.scripts)} ${JSON.stringify(s.playback).slice(0, 500)}`)
    }
    const act = (op, args = {}) => ok('sources', { action: { op, ...args } })
    await check({ web, state, command, ok, until, act, source: async () => (await state()).sources.scripts[0] })
  } finally { child.kill(); await once(child, 'exit') }
}
const versions = v => s => s.sources.scripts.find(x => x.version === String(v) && !x.note)

let id
await run({}, async ({ ok, until, act, state, source, command }) => {
  await ok('import-lx-source-online', { url: base + '/s.js' })
  id = (await until('import', s => s.sources.scripts.find(x => x.phase === 'ready'))).id
  await ok('set-volume', { volume: 0 })
  await ok('options', { action: { op: 'set', settings: { retries: 0 } } })
  await ok('search-online', { query: '海阔天空 Beyond', source: 'wy', search_lists: false })
  const list = await until('search', s => !s.catalog_loading && s.tracks[0]?.platform === 'wy' && s)

  // Its server refuses the old script, and the address has a new one: it is put in place and the song starts.
  offered = 2; needed = 2
  await ok('play-track', { track_id: list.tracks[0].id })
  await until('new version by itself', versions(2))
  await until('the song goes on', s => s.playback.playing && s.playback.position_ms > 300)
  assert.equal((await source()).id, id); assert.equal((await state()).sources.scripts.length, 1)
  assert.ok((await readdir(join(plugins, '.removed'))).some(f => f.startsWith('last-')))
  console.log('refused, renewed, plays ok')

  // Refused, and nothing new there: the user hears what to do.
  needed = 3
  await ok('play-track', { track_id: list.tracks[0].id })
  let s = await until('refused', s => s.sources.scripts[0].note && s)
  assert.match(s.sources.scripts[0].note, /太旧/)
  // It was looked at a moment ago, so the author is not asked again by itself.
  const times = asked
  await act('check', { id }); s = await until('nothing new', s => s.sources.scripts[0].remedy === 'address' && s)
  assert.equal(asked, times + 1); assert.match(s.sources.scripts[0].note, /还没有新版本/)

  // Only told when the user wants it so, and put in place with a click.
  await ok('options', { action: { op: 'set', settings: { source_update: 'tell' } } })
  offered = 3
  await act('check'); s = await until('found', s => s.sources.scripts[0].remedy === 'update' && s)
  assert.match(s.sources.scripts[0].note, /有新版本 3$/); assert.equal(s.sources.scripts[0].version, '2')
  await act('update', { id }); await until('put in place', versions(3))
  await until('the song goes on', s => s.playback.playing && s.playback.position_ms > 300)
  await ok('options', { action: { op: 'set', settings: { source_update: 'auto' } } })

  // A page instead of a script, another script, an older one.
  body = '<!DOCTYPE html>'; await act('update', { id }); await until('a page', s => /不是音源脚本/.test(s.status_message))
  body = script(9).replace('会变的源', '别的源'); await act('check', { id }); await until('another', s => /另一个音源/.test(s.sources.scripts[0].note))
  body = script(1); await act('check', { id }); await until('older', s => /已经是最新/.test(s.status_message) && !s.sources.scripts[0].note)
  body = null; assert.equal((await source()).version, '3')
  assert.equal((await command('sources', { action: { op: 'address', id, url: 'file:///x' } })).ok, false)
  console.log('asked, told, wrong answers ok')
})

// After the start it looks by itself, but leaves alone what the user changed.
offered = 4
await run({ LX_UPDATE_SOON: '1' }, async ({ until }) => { await until('by itself after the start', versions(4)) })
const file = join(plugins, 'sources', (await readdir(join(plugins, 'sources'))).find(f => f.endsWith('.js')))
await writeFile(file, await readFile(file, 'utf8') + '\n// mine\n'); offered = 5
await run({ LX_UPDATE_SOON: '1' }, async ({ until, act, command, ok, web, state }) => {
  const s = await until('told only', s => s.sources.scripts[0].remedy === 'update' && s)
  assert.match(s.sources.scripts[0].note, /你改过/); assert.match(await readFile(file, 'utf8'), /\/\/ mine/)
  await act('update', { id }); await until('the user agreed', versions(5))
  assert.match(await readFile(join(plugins, '.removed', 'last-' + file.split(/[\\/]/).at(-1) + '.bak'), 'utf8'), /\/\/ mine/)

  // From a file: no address until the user gives one, which is kept.
  await ok('remove-user-plugin', { plugin_id: id })
  const local = join(root, 'mine.js'); await writeFile(local, script(5)); await ok('import-lx-source-script', { path: local })
  const own = (await until('from a file', s => s.sources.scripts[0])).id
  assert.equal((await command('sources', { action: { op: 'check', id: own } })).ok, false)
  offered = 6
  await act('address', { id: own, url: base + '/s.js' }); await until('found there', s => s.sources.scripts[0].remedy === 'update' && s)
  await act('update', { id: own }); const now = await until('put in place', versions(6))
  assert.deepEqual([now.id, now.url], [own, base + '/s.js'])
  console.log('by itself, own changes, own address ok')
})
server.close(); await rm(root, { recursive: true, force: true })
