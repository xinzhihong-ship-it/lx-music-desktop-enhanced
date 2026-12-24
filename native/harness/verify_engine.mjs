// Programs that plugins run and playback engines that plugins bring: nothing starts before the user has agreed,
// a changed script has to be allowed again, and a song is played, moved, paused and followed by the next one.
// LX_MPV=<path of an mpv> also plays with the example of the player and a real MPV, silently.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { existsSync } from 'node:fs'
import { networkInterfaces, tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL(`./target/release/lx-harness${process.platform === 'win32' ? '.exe' : ''}`, import.meta.url))
const root = await mkdtemp(join(tmpdir(), 'lx-engine-')), plugins = join(root, 'plugins'), music = join(root, 'music')
await mkdir(join(plugins, 'scripts'), { recursive: true }); await mkdir(music)
const wav = seconds => {
  const data = Buffer.alloc(16000 * seconds), head = Buffer.alloc(44)
  head.write('RIFF', 0); head.writeUInt32LE(36 + data.length, 4); head.write('WAVEfmt ', 8); head.writeUInt32LE(16, 16); head.writeUInt16LE(1, 20); head.writeUInt16LE(1, 22)
  head.writeUInt32LE(8000, 24); head.writeUInt32LE(16000, 28); head.writeUInt16LE(2, 32); head.writeUInt16LE(16, 34); head.write('data', 36); head.writeUInt32LE(data.length, 40)
  return Buffer.concat([head, data])
}
for (const n of [1, 2]) await writeFile(join(music, `歌 ${n}.wav`), wav(20))
const heard = join(root, 'heard.txt'), begun = join(root, 'begun.txt')
// Stands in for a player: a line for each order, a line for what happens.
await writeFile(join(root, 'player.mjs'), `
import { appendFileSync } from 'node:fs'
import { createInterface } from 'node:readline'
appendFileSync(${JSON.stringify(begun)}, 'x')
for await (const line of createInterface({ input: process.stdin })) {
  appendFileSync(${JSON.stringify(heard)}, line + '\\n')
  const { op } = JSON.parse(line)
  if (op === 'load') console.log(JSON.stringify({ position: 0, duration: 20 }))
  if (op === 'crash') process.exit(3)
}`)
const script = extra => `${extra}
let player
const open = () => {
  if (player) return
  player = lx.program(${JSON.stringify(process.execPath)}, [${JSON.stringify(join(root, 'player.mjs'))}])
  player.on('output', line => lx.playing(JSON.parse(line)))
  player.on('exit', (code, why) => { player = null; lx.playing({ error: why || '程序退出了 ' + code }) })
}
const pass = op => value => player.send({ op, value })
lx.engine({ load(song) { open(); player.send({ op: 'load', path: song.path, position: song.position, song: song.song }) }, pause: pass('pause'), seek: pass('seek'), volume: pass('volume'), speed: pass('speed'), stop: pass('stop') })
lx.action('放完', () => lx.playing({ ended: true }))
lx.action('崩溃', () => player.send({ op: 'crash' }))
lx.provide('统计.次数', ({ name }) => ({ name, times: 3 }), { about: '听过几次' })
lx.provide('mcp', async ({ city }) => { await lx.run({ cmd: 'set-volume', volume: 33 }); return { city, mood: 'calm' } }, { when: { tool: 'weather_song' }, about: 'mood of a city' })
lx.action('别的程序', () => lx.program('mpv', []))
`
const manifest = { id: 'user.engine.mine', name: '我的引擎', version: '1.0.0', author: '我', description: '用自己的程序播放', group: 'audio-engine', runtime: 'sandboxed-script', permissions: [{ kind: 'programs', scope: [process.execPath] }], provides: ['audio.decode.all'], config: { script_file: 'scripts/mine.js' } }
const code = join(plugins, 'scripts', 'mine.js')
await writeFile(join(plugins, 'scripts', 'mine.plugin.json'), JSON.stringify(manifest)); await writeFile(code, script(''))

const run = async check => {
  const child = spawn(exe, ['--headless', '--web', '--bind', '0.0.0.0:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1', ...process.env.LX_MPV && { LX_MPV_PATH: process.env.LX_MPV } }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) }), port = line.toString().match(/http:\/\/[\d.]+:(\d+)/)[1], web = `http://127.0.0.1:${port}`
    const send = async (cmd, args = {}, at = web) => (await fetch(at + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    const state = async () => (await fetch(web + '/api/snapshot')).json()
    const until = async (what, test, seconds = 10) => {
      let s
      for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(60)) { s = await state(); if (await test(s)) return s }
      assert.fail(`${what}: ${JSON.stringify([s.playback, s.status_message, s.scripts]).slice(0, 1500)}`)
    }
    const ok = async (cmd, args) => { const r = await send(cmd, args); assert.equal(r.ok, true, `${cmd} ${r.error}`); return r }
    await check({ port, send, state, until, ok })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}
const id = manifest.id, rec = (s, i = id) => s.plugins.find(p => p.manifest.id === i)
const orders = async op => existsSync(heard) ? (await readFile(heard, 'utf8')).trim().split('\n').map(l => JSON.parse(l)).filter(o => !op || o.op === op) : []
const act = name => ({ action: { op: 'act', id, name } })
try {
  await run(async ({ port, send, state, until, ok }) => {
    let s = await until('the plugin', rec)
    assert.deepEqual(rec(s).asks, [process.execPath])
    await ok('import-local-paths', { paths: [music] })
    const songs = (await until('songs', s => s.tracks.length === 2)).tracks
    await ok('set-volume', { volume: 40 })

    // Chosen without a yes: the song does not play, the reason is told, nothing starts.
    await ok('activate-plugin', { plugin_id: id })
    await until('the script', s => s.scripts.some(x => x.id === id && x.state === 'running'))
    await send('play-track', { track_id: songs[0].id })
    s = await until('the reason', s => s.scripts.find(x => x.id === id).log.some(l => l.includes('还没有允许')))
    assert.equal(s.playback.playing, false)
    assert.ok(!existsSync(begun))
    // Only somebody at this computer may say yes.
    const other = Object.values(networkInterfaces()).flat().find(a => a.family === 'IPv4' && !a.internal)
    if (other) {
      const r = await send('allow-program', { plugin_id: id, allow: true }, `http://${other.address}:${port}`).catch(e => ({ ok: false, error: e.message }))
      assert.equal(r.ok, false, 'allowed from elsewhere')
      assert.equal(rec(await state()).asks.length, 1)
    }
    const passed = await (await fetch(`http://127.0.0.1:${port}/api/command`, { method: 'POST', headers: { 'X-Forwarded-For': '8.8.8.8' }, body: JSON.stringify({ cmd: 'allow-program', plugin_id: id, allow: true }) })).json()
    assert.equal(passed.ok, false, 'allowed through a proxy')
    console.log('nothing runs without a yes')

    await ok('allow-program', { plugin_id: id, allow: true })
    s = await until('allowed', s => !rec(s).asks.length && s.scripts.some(x => x.id === id && x.state === 'running' && x.actions.length === 3))
    await ok('play-track', { track_id: songs[0].id })
    s = await until('it plays', s => s.playback.playing && s.playback.position_ms > 300)
    assert.equal(s.playback.duration_sec, 20)
    const [first] = await orders('load')
    assert.match(first.path, /歌 1\.wav$/); assert.ok(existsSync(first.path)); assert.equal(first.song.name, '歌 1')
    await ok('toggle-play'); await until('paused', async s => !s.playback.playing && (await orders('pause')).at(-1)?.value === true)
    await ok('toggle-play'); await until('goes on', async s => s.playback.playing && (await orders('pause')).at(-1).value === false)
    await ok('seek', { position_sec: 12 }); s = await until('moved', async s => s.playback.position_sec >= 12 && (await orders('seek')).at(-1)?.value === 12)
    assert.ok(s.playback.position_sec < 16)
    await ok('set-volume', { volume: 25 }); await until('volume', async () => (await orders('volume')).length)
    await ok('set-speed', { speed_percent: 150 }); await until('speed', async () => (await orders('speed')).at(-1)?.value === 1.5)
    await ok('script', act('放完'))
    s = await until('the next song', async s => s.playback.current_track?.id === songs[1].id && s.playback.playing && (await orders('load')).length === 2)
    assert.ok((await orders('stop')).length, 'the old one was stopped')
    console.log('plays, moves, pauses and goes on')

    // Other programs and assistants ask what the plugin offers, and what the player has.
    const get = async path => (await fetch(`http://127.0.0.1:${port}${path}`)).json(), post = async (path, body) => (await fetch(`http://127.0.0.1:${port}${path}`, { method: 'POST', body: JSON.stringify(body) })).json()
    const all = await get('/api/interfaces')
    assert.ok(all.some(i => i.name === 'lyrics' && !i.plugin) && all.some(i => i.name === '统计.次数' && i.plugin === id && i.about === '听过几次'))
    assert.ok(!all.some(i => /^(press|page|command):/.test(i.name)))
    assert.deepEqual(await post('/api/call', { name: '统计.次数', args: { name: '歌' } }), { ok: true, result: { name: '歌', times: 3 } })
    for (const [name, why] of [['没有这个', /没有「没有这个」/], ['command:toggle-play', /\/api\/command/]]) { const r = await post('/api/call', { name }); assert.ok(!r.ok); assert.match(r.error, why) }
    const mcp = async (method, params) => (await post('/mcp', { jsonrpc: '2.0', id: 1, method, params })).result
    const tools = (await mcp('tools/list')).tools
    assert.equal(tools.length, 42); assert.equal(tools.at(-1).name, 'weather_song')
    const said = await mcp('tools/call', { name: 'weather_song', arguments: { city: '杭州' } })
    assert.deepEqual(JSON.parse(said.content[0].text), { city: '杭州', mood: 'calm' })
    assert.equal((await state()).playback.volume, 33, 'the tool could give a command')
    assert.equal(JSON.parse((await mcp('tools/call', { name: 'lx_call', arguments: { name: '统计.次数', args: { name: 'x' } } })).content[0].text).times, 3)
    console.log('other programs and assistants ask the plugin')

    // A program that is not in the manifest, and one that ends by itself.
    await ok('script', act('别的程序'))
    await until('refused', s => s.scripts.find(x => x.id === id).log.some(l => l.includes('清单里没有写')))
    await ok('script', act('崩溃'))
    await until('the end is noticed', s => !s.playback.playing && /程序退出了 3/.test(JSON.stringify([s.status_message, s.playback, s.scripts])))

    // Back to the engine of the player, and forth with the song.
    await ok('play-track', { track_id: songs[0].id }); await until('again', s => s.playback.playing)
    await ok('activate-plugin', { plugin_id: 'audio.rust-native' })
    await until('the built-in one', s => s.playback.playing && s.playback.current_track.id === songs[0].id && !s.scripts.length)
    await ok('activate-plugin', { plugin_id: id })
    const n = (await orders('load')).length
    await until('and back', async s => s.playback.playing && ((await orders('load')).length > n || s.scripts.length))
    // Another script: another question.
    const starts = (await readFile(begun, 'utf8')).length
    await writeFile(code, script('// changed'))
    await until('asks again', s => rec(s).asks.length === 1)
    await sleep(600)
    await send('play-track', { track_id: songs[1].id })
    await until('stays quiet', s => !s.playback.playing)
    assert.equal((await readFile(begun, 'utf8')).length, starts, 'a changed script ran a program')
    await writeFile(code, script(''))
    await until('the allowed one is back', s => !rec(s).asks.length)
    console.log('a changed script has to be allowed again')
  })
  await run(async ({ until, ok }) => {
    await until('kept over a restart', s => !rec(s).asks.length && rec(s).active)
    await ok('allow-program', { plugin_id: id, allow: false })
    await until('taken back', s => rec(s).asks.length === 1)

    // What 「新建插件」 makes is an engine that works.
    await ok('create-user-plugin', { group_id: 'audio-engine', slug: 'my-mpv', name: '我的 MPV' })
    let s = await until('the example', s => s.plugins.some(p => p.manifest.name === '我的 MPV'))
    const mine = s.plugins.find(p => p.manifest.name === '我的 MPV').manifest.id
    assert.deepEqual(rec(s, mine).asks, ['mpv'])
    assert.ok(!rec(s, mine).active, 'waits for the yes')
    if (!process.env.LX_MPV) return console.log('the example is there (LX_MPV=… plays with it)')
    // The same example with the MPV of the test, and without sound.
    const file = join(plugins, 'scripts', 'my-mpv.js')
    await writeFile(file, (await readFile(file, 'utf8')).replace("'--idle=yes'", "'--idle=yes', '--ao=null'"))
    await until('reads it', s => rec(s, mine).asks.length)
    await ok('allow-program', { plugin_id: mine, allow: true })
    await ok('activate-plugin', { plugin_id: mine })
    await until('runs', s => s.scripts.some(x => x.id === mine && x.state === 'running'))
    s = await until('songs', s => s.tracks.length === 2)
    const songs = s.tracks
    await ok('play-track', { track_id: songs[0].id })
    await until('a real MPV plays', s => s.playback.playing && s.playback.position_ms > 1200 && s.playback.duration_sec === 20, 20)
    await ok('seek', { position_sec: 18 })
    await until('the next one', s => s.playback.playing && s.playback.current_track.id === songs[1].id, 20)
    console.log('the example plays through a real MPV')
  })
  console.log('engines verified')
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
}
