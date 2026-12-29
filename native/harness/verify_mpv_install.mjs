// Without an MPV one is offered and fetched: from a server on this computer that breaks off, lies and
// is slow. What arrives has to be the right file, and the engine changes by itself when it is there.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { existsSync, readdirSync } from 'node:fs'
import { copyFile, link, mkdtemp, mkdir, readFile, rm } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { crc32, deflateRawSync } from 'node:zlib'

const here = path => fileURLToPath(new URL(path, import.meta.url))
const built = process.env.LX_TEST_EXE || here('./target/release/lx-harness.exe')
const own = here('./target/release/bin/mpv.exe')
if (process.platform !== 'win32' || !existsSync(own)) {
  console.log('skipped: needs target/release/bin/mpv.exe')
  process.exit()
}
/** An archive with these files, the way mpv packs its own. */
function zip(files) {
  const parts = [], list = []
  let at = 0
  for (const [name, data] of files) {
    const packed = deflateRawSync(data, { level: 1 }), head = Buffer.alloc(26)
    head.writeUInt16LE(20, 0); head.writeUInt16LE(8, 4); head.writeUInt32LE(crc32(data), 10)
    head.writeUInt32LE(packed.length, 14); head.writeUInt32LE(data.length, 18); head.writeUInt16LE(name.length, 22)
    const place = Buffer.alloc(14)
    place.writeUInt32LE(at, 10)
    list.push(Buffer.from('PK\x01\x02\x14\0', 'latin1'), head, place, Buffer.from(name))
    parts.push(Buffer.from('PK\x03\x04', 'latin1'), head, Buffer.from(name), packed)
    at += 30 + name.length + packed.length
  }
  const all = Buffer.concat(list), end = Buffer.alloc(22)
  end.write('PK\x05\x06', 'latin1'); end.writeUInt16LE(files.length, 8); end.writeUInt16LE(files.length, 10)
  end.writeUInt32LE(all.length, 12); end.writeUInt32LE(at, 16)
  return Buffer.concat([...parts, all, end])
}

const root = await mkdtemp(join(tmpdir(), 'lx-mpv-get-'))
const exe = join(root, 'player.exe')
await link(built, exe).catch(() => copyFile(built, exe))
const good = zip([['mpv.exe', await readFile(own)], ['notes/read.txt', Buffer.from('hello')]]), bad = zip([['mpv.exe', Buffer.from('MZ no program at all')]])
const sum = data => createHash('sha256').update(data).digest('hex')
/** How the server behaves now, and what it was asked. */
let way = '', asked = []
const server = createServer(async (request, answer) => {
  asked.push(`${request.url} ${request.headers.range || ''}`.trim())
  if (request.url === '/start') return answer.writeHead(302, { Location: `http://127.0.0.1:${server.address().port}/file` }).end()
  if (way === 'gone') return answer.writeHead(503).end()
  const from = +(request.headers.range?.match(/\d+/)?.[0] || 0), data = way === 'broken' ? bad : good
  answer.writeHead(from ? 206 : 200, { 'Content-Length': data.length - from, ...from && { 'Content-Range': `bytes ${from}-${data.length - 1}/${data.length}` } })
  if (way === 'lies') return answer.end(Buffer.alloc(data.length))
  const half = data.length >> 1
  if (way === 'breaks' && !from) return answer.write(data.subarray(0, half), () => setTimeout(() => answer.destroy(), 50))
  if (way === 'slow') {
    for (let at = from; at < data.length && !answer.destroyed; at += 1 << 20) { answer.write(data.subarray(at, at + (1 << 20))); await sleep(150) }
    return answer.end()
  }
  answer.end(data.subarray(from))
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')

async function run(name, file, check) {
  const data = join(root, name)
  await mkdir(join(data, 'plugins'), { recursive: true })
  const env = { SystemRoot: process.env.SystemRoot, TEMP: process.env.TEMP, TMP: process.env.TMP, PATH: join(process.env.SystemRoot, 'System32'), USERPROFILE: root, LX_NATIVE_DATA_DIR: data, APPDATA: data, LX_NULL_AUDIO: '1', LX_MPV_PACKAGE: file && `http://127.0.0.1:${server.address().port}/start|${file.length}|${sum(file)}` }
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(data, 'plugins')], { env, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async () => (await fetch(base + '/api/snapshot')).json()
    const command = async (cmd, args = {}) => (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    const engine = s => s.plugins.find(p => p.manifest.group === 'audio-engine' && p.active).manifest.id
    const until = async (what, test) => {
      let s
      for (let i = 0; i < 600; i++) { s = await state(); if (test(s)) return s; await sleep(30) }
      assert.fail(`${what}: ${s.status_message} ${JSON.stringify(s.mpv)}`)
    }
    const install = async (more = { then_use: true }) => { asked = []; const r = await command('mpv', { action: { op: 'install', ...more } }); assert.equal(r.ok, true, r.error); return r }
    /** What is left of a download in the data folder. */
    const files = () => readdirSync(data).filter(f => /^mpv/.test(f))
    await check({ state, command, engine, until, install, files })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}

const MPV = 'audio.mpv-adapter'
try {
  await run('data', good, async ({ state, engine, until, install, files }) => {
    let s = await state()
    assert.equal(s.mpv.found, false)
    assert.equal(s.mpv.megabytes, Math.ceil(good.length / 1e6))
    assert.match(s.mpv.offer, /官方/)
    const before = engine(s)
    assert.notEqual(before, MPV)

    way = 'lies'
    await install()
    s = await until('a wrong file', s => s.mpv.failed)
    assert.match(s.mpv.note, /校验/)
    assert.equal(engine(s), before)
    assert.deepEqual(files(), [])

    way = 'gone'
    await install()
    // The card of the task follows a moment later.
    s = await until('no server', s => s.mpv.failed && s.jobs[0]?.state !== 'running')
    assert.equal(s.jobs[0].state, 'failed')
    assert.match(s.mpv.note, /503.*代理/)
    console.log('a wrong or missing file is refused')

    way = 'slow'
    await install()
    s = await until('some of it', s => s.mpv.percent > 3 && s.mpv.percent < 90)
    assert.ok(s.mpv.installing)
    const [job] = s.jobs
    assert.deepEqual([job.id, job.state, job.percent], ['mpv', 'running', s.mpv.percent])
    s = await until('a speed', s => /\d+\.\d \/ \d+\.\d MB · .+\/s · 还要 \d+ /.test(s.jobs[0]?.detail))
    assert.equal(engine(s), before, 'the old engine plays on')
  })
  // The first one was closed in the middle: it goes on there.
  await run('data', good, async ({ state, command, engine, until, install, files }) => {
    assert.equal(files().length, 1)
    way = 'slow'
    await install()
    await until('goes on', s => s.mpv.installing && s.mpv.percent > 3)
    assert.match(asked[1], /bytes=\d{6,}-/)
    const r = await command('mpv', { action: { op: 'stop' } })
    assert.equal(r.ok, true)
    let s = await until('stopped', s => !s.mpv.installing && !s.jobs.length)
    assert.equal(s.mpv.failed, false)
    assert.deepEqual(files(), [])
    console.log('stops, and goes on where it was')

    way = 'breaks'
    await install()
    s = await until('MPV in use', s => s.mpv.found && engine(s) === MPV)
    assert.equal(s.playback.engine_note, '')
    assert.equal(s.jobs[0]?.state, 'done')
    assert.deepEqual(asked.filter(a => a.startsWith('/file')), ['/file', `/file bytes=${good.length >> 1}-`])
    assert.deepEqual(files(), ['mpv'])
    assert.ok(existsSync(join(root, 'data', 'mpv', 'notes', 'read.txt')))
    console.log('a broken connection is taken up again, then the engine changes')
  })
  await run('data', good, async ({ state, engine }) => {
    const s = await state()
    assert.ok(s.mpv.found && engine(s) === MPV && !s.playback.engine_note)
    console.log('it is still there after a restart')
  })
  await run('other', bad, async ({ engine, until, install, files }) => {
    way = 'broken'
    await install()
    const s = await until('no program', s => s.mpv.failed)
    assert.match(s.mpv.note, /无法启动/)
    assert.notEqual(engine(s), MPV)
    assert.deepEqual(files(), [])
    console.log('a program that does not start is not kept')
  })
  await run('third', good, async ({ engine, state, until, install, command }) => {
    way = 'slow'
    await install()
    await command('activate-plugin', { plugin_id: 'audio.web-stream' })
    const s = await until('installed', s => s.mpv.found)
    await sleep(300)
    assert.equal(engine(await state()), 'audio.web-stream', s.status_message)
    console.log('another choice made meanwhile stays')
  })
} finally {
  server.close()
  server.closeAllConnections()
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
}
