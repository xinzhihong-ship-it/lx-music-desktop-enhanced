// Official plugins are uninstalled, stay away after a restart, and come back from the market, a switch or a package.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import zlib from 'node:zlib'
import { songs } from './tools/test-song.mjs'

const root = await mkdtemp(join(tmpdir(), 'lx-official-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)
const music = await songs(join(root, 'music'))
const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }

let base, child
async function start() {
  child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins, music], { env, windowsHide: true })
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(20000) })
  base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
}
async function stop() {
  if (child?.exitCode !== null) return
  const closed = once(child, 'exit')
  child.kill()
  await closed
}
const state = async () => (await fetch(base + '/api/snapshot')).json()
const say = async (cmd, args = {}) => (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
const good = async (cmd, args) => { const r = await say(cmd, args); assert.ok(r.ok, `${cmd} ${JSON.stringify(args)}: ${r.error}`); return r }
const remove = id => say('remove-user-plugin', { plugin_id: id })
const install = id => good('market', { action: { op: 'install', id } })
const ids = list => list.map(p => p.manifest.id).sort()
const shown = (s, id) => s.plugins.some(p => p.manifest.id === id) || s.sidebar_groups.some(g => g.plugins.includes(id))

// One file, stored without packing.
function zip(name, text) {
  const n = Buffer.from(name), data = Buffer.from(text), common = Buffer.alloc(26)
  common.writeUInt16LE(20, 0); common.writeUInt32LE(zlib.crc32(data), 10); common.writeUInt32LE(data.length, 14); common.writeUInt32LE(data.length, 18); common.writeUInt16LE(n.length, 22)
  const head = Buffer.concat([Buffer.from('PK\x03\x04', 'latin1'), common, n, data])
  const list = Buffer.concat([Buffer.from('PK\x01\x02', 'latin1'), Buffer.from([20, 0]), common, Buffer.alloc(14), n]), end = Buffer.alloc(22)
  end.write('PK\x05\x06', 'latin1'); end.writeUInt16LE(1, 8); end.writeUInt16LE(1, 10); end.writeUInt32LE(list.length, 12); end.writeUInt32LE(head.length, 16)
  return Buffer.concat([head, list, end])
}

try {
  await start()
  const before = await state(), all = ids(before.plugins.filter(p => p.built_in))
  assert.ok(all.length > 60 && before.uninstalled.length === 0)

  // What was changed in it is there again when it comes back.
  await good('desktop-lyric', { action: { op: 'set', settings: { size: 55 } } })
  await good('remove-user-plugin', { plugin_id: 'lyrics.desktop-overlay' })
  await good('remove-user-plugin', { plugin_id: 'theme.apple-dark' })
  let s = await state()
  // Settings are written a moment later.
  assert.ok(!shown(s, 'lyrics.desktop-overlay') && !shown(s, 'theme.apple-dark'))
  assert.deepEqual(ids(s.uninstalled), ['lyrics.desktop-overlay', 'theme.apple-dark'])
  assert.equal(s.plugins.filter(p => p.manifest.group === 'theme' && p.active).length, 1)
  await sleep(1500); await stop(); await start()
  s = await state()
  assert.deepEqual(ids(s.uninstalled), ['lyrics.desktop-overlay', 'theme.apple-dark'])
  await install('lyrics.desktop-overlay')
  s = await state()
  assert.ok(s.plugins.find(p => p.manifest.id === 'lyrics.desktop-overlay').enabled && s.desktop_lyric.size === 55)

  // Everything that can go goes. The player still plays, and what has to stay says why.
  const stays = []
  for (const id of all) {
    const r = await remove(id)
    if (!r.ok && !s.uninstalled.some(p => p.manifest.id === id)) { stays.push(id); assert.match(r.error, /要留着|至少要留一个/, id) }
  }
  s = await state()
  const kinds = stays.map(id => before.plugins.find(p => p.manifest.id === id).manifest.group).sort()
  console.log('stay:', stays.join(' '))
  // The two that came as files count as well, so a theme and a layout of the user may be all there is.
  assert.deepEqual(kinds, ['audio-engine', 'font', 'language', 'video-engine', 'video-player'])
  assert.equal(s.uninstalled.length + stays.length, all.length)
  for (const g of ['theme', 'layout', 'language', 'font', 'audio-engine', 'video-engine', 'video-player']) assert.equal(s.plugins.filter(p => p.manifest.group === g && p.active).length, 1, g)
  for (const path of ['/', '/api/snapshot', '/lyric']) assert.ok((await fetch(base + path)).status < 500, path)
  await sleep(1500); await stop(); await start()
  s = await state()
  assert.equal(s.uninstalled.length + stays.length, all.length)

  // A switch elsewhere in the player, the package from GitHub, and the market bring them back.
  await good('toggle-plugin', { plugin_id: 'integration.plugin-market' })
  const upload = body => fetch(base + '/api/upload-plugin?name=a.lxplugin', { method: 'POST', body }).then(r => r.json())
  const pack = zip('audio-dsps/dsp.equalizer.plugin.json', JSON.stringify({ id: 'dsp.equalizer', name: '改过的名字' }))
  let r = await upload(pack)
  assert.ok(r.ok && !r.snapshot.market.waiting, r.error)
  r = await upload(pack)
  assert.ok(r.ok && /已经安装/.test(r.message), JSON.stringify(r.message || r.error))
  s = await state()
  for (const id of ['integration.plugin-market', 'dsp.equalizer']) assert.ok(s.plugins.find(p => p.manifest.id === id)?.enabled, id)
  assert.notEqual(s.plugins.find(p => p.manifest.id === 'dsp.equalizer').manifest.name, '改过的名字')
  for (const id of ids(s.uninstalled)) await install(id)
  s = await state()
  assert.deepEqual([ids(s.plugins.filter(p => p.built_in)), s.uninstalled], [all, []])
  assert.equal((await say('market', { action: { op: 'install', id: 'dsp.equalizer' } })).ok, false)

  // By an AI.
  const mcp = async args => JSON.stringify(await (await fetch(base + "/mcp", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "lx_market", arguments: args } }) })).json())
  assert.match(await mcp({ op: "uninstall", id: "dsp.pitch" }), /uninstalled[^]*dsp\.pitch/)
  await mcp({ op: "install", id: "dsp.pitch" }); assert.ok(shown(await state(), "dsp.pitch"))

  await good('activate-plugin', { plugin_id: 'audio.rust-native' })
  await good('play-track', { track_id: s.tracks[0].id })
  for (let i = 0; !(s = await state()).playback.playing || !s.playback.position_ms; i++) { assert.ok(i < 60, s.status_message); await sleep(150) }
  console.log(`official plugins ok: ${all.length}, ${stays.length} have to stay`)
} finally {
  await stop()
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
