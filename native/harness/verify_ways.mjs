// Which way everything goes when two devices meet: settings, sources and lists from one to the other, from the
// question at the start and from the list of devices, and back again from the backup.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const root = await mkdtemp(join(tmpdir(), 'lx-ways-'))
const all = []
async function open(name) {
  const home = join(root, name), plugins = join(home, 'plugins')
  await mkdir(plugins, { recursive: true })
  const env = { ...process.env, LX_NATIVE_DATA_DIR: home, APPDATA: home, LOCALAPPDATA: home, LX_NULL_AUDIO: '1', COMPUTERNAME: name }
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env, windowsHide: true })
  all.push(child)
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(base + '/api/snapshot')).json()
  const send = async (cmd, args = {}) => (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
  const command = async (cmd, args) => { const r = await send(cmd, args); assert.equal(r.ok, true, `${cmd} ${JSON.stringify(args)}: ${r.error}`); return r.snapshot }
  const until = async (what, test, seconds = 25) => {
    let s
    for (let i = 0; i < seconds * 10; i++) { s = await state(); if (test(s)) return s; await sleep(100) }
    assert.fail(`${name}, ${what}: ${JSON.stringify({ ...s.sync, qr: undefined, invite: undefined, options: s.options, notice: s.status_message })}`)
  }
  const source = async (called, version) => {
    const file = join(root, `${name}-${called}.js`)
    await writeFile(file, `/**\n * @name ${called}\n * @version ${version}\n */\n// ${name}\nglobalThis.lx && lx.on('request', () => {})\n`)
    await command('import-lx-source-script', { path: file })
  }
  const set = settings => command('options', { action: { op: 'set', settings } })
  return { name, state, send, command, until, source, set, sync: (op, args = {}) => command('sync', { action: { op, ...args } }) }
}
const free = () => new Promise(done => { const s = createServer().listen(0, () => { const { port } = s.address(); s.close(() => done(port)) }) })
const lists = s => s.playlists.map(l => l.name).filter(n => n.startsWith('来自')).sort()
const sources = s => Object.fromEntries(s.plugins.filter(p => p.manifest.id.startsWith('user.source.')).map(p => [p.manifest.name, p.manifest.version]))
const theme = s => s.appearance.active

try {
  const [phone, car] = await Promise.all([open('手机'), open('车机')])
  for (const [d, size, volume, version] of [[phone, 130, 41, '1.0.0'], [car, 90, 77, '3.0.0']]) {
    await d.command('create-playlist', { name: '来自' + d.name })
    await d.set({ lyric_size: size, proxy: d === phone ? '127.0.0.1:7890' : '', history: d === phone ? 7 : 3 })
    await d.command('set-volume', { volume })
    await d.source('共有', version)
    await d.source(d.name + '自己的', '1.0.0')
  }
  const themes = (await phone.state()).appearance.themes.map(t => t.id)
  const other = themes.find(id => id !== theme({ appearance: { active: '' } }) && /^theme\.lx-/.test(id))
  await phone.command('appearance', { action: { op: 'follow', on: false } })
  await phone.command('appearance', { action: { op: 'use', id: other } })
  await phone.command('layout', { action: { op: 'move', part: 'speed', zone: 'hidden' } })
  const before = await car.state()
  assert.notEqual(theme(before), other)

  // The phone scans the car and gives: the car becomes like the phone.
  const port = await free()
  await car.sync('serve', { enabled: true, port, remote: false })
  let s = await car.until('serves', s => s.sync.running && s.sync.code)
  assert.equal(s.sync.name, '车机')
  assert.equal((await phone.send('sync', { action: { op: 'connect', host: `127.0.0.1:${port}`, code: s.sync.code, way: 'up' } })).ok, false)
  await phone.sync('connect', { host: `127.0.0.1:${port}`, code: s.sync.code, way: 'give' })
  s = await car.until('is like the phone', s => s.options.lyric_size === 130 && theme(s) === other)
  assert.deepEqual([lists(s), s.sync.choice], [['来自手机'], null])
  assert.deepEqual(sources(s), { 共有: '1.0.0', 手机自己的: '1.0.0', 车机自己的: '1.0.0' }, 'also an older version, and nothing is taken away')
  assert.deepEqual([s.options.history, s.options.proxy, s.playback.volume], [7, '', 77], 'the network and the volume are its own')
  assert.ok(s.layout.slots.hidden.includes('speed'), 'the layout came')
  assert.match(s.status_message ?? '', /手机/)
  s = await phone.until('hears of it', s => /「车机」已换成这台设备的设置/.test(s.status_message ?? ''))
  assert.deepEqual([sources(s), s.options.lyric_size], [{ 共有: '1.0.0', 手机自己的: '1.0.0' }, 130], 'nothing comes back')
  assert.deepEqual(s.sync.devices.map(d => [d.name, d.kind, d.connected, d.copies]), [['车机', 'computer', true, true]])
  console.log('phone to car at the first meeting: ok')

  // Settings stay apart afterwards, lists do not.
  await car.set({ lyric_size: 160 })
  await car.command('create-playlist', { name: '来自后来' })
  await phone.until('the new list', s => lists(s).includes('来自后来'))
  assert.equal((await phone.state()).options.lyric_size, 130)

  // From the list of devices, both ways and on both sides.
  const other_of = async d => (await d.until('connected', s => s.sync.devices[0]?.copies)).sync.devices[0].id
  await phone.sync('copy', { id: await other_of(phone), way: 'take' })
  await phone.until('takes from the car', s => s.options.lyric_size === 160)
  await phone.set({ lyric_size: 75 })
  await car.sync('copy', { id: await other_of(car), way: 'take' })
  await car.until('takes from the phone', s => s.options.lyric_size === 75)
  await car.set({ lyric_size: 185 })
  await car.sync('copy', { id: await other_of(car), way: 'give' })
  s = await phone.until('is given', s => s.options.lyric_size === 185)
  assert.equal((await phone.send('sync', { action: { op: 'copy', id: 'nobody', way: 'take' } })).ok, false)
  assert.equal((await phone.send('sync', { action: { op: 'copy', id: await other_of(phone), way: 'both' } })).ok, false)
  console.log('from the list of devices: ok')

  // Back to what it was, on this device only.
  const kept = s.sync.history.filter(h => h.settings)
  assert.ok(kept.length === 2 && kept[0].reason === '与「车机」同步设置前', JSON.stringify(kept))
  await phone.sync('restore', { id: kept[0].id })
  await phone.until('has its settings again', s => s.options.lyric_size === 75 && s.sync.history[0].reason === '恢复备份前')
  await sleep(1000)
  assert.equal((await car.state()).options.lyric_size, 185)

  // The owner can keep the settings out of it, and give the device a name.
  await car.sync('name', { name: '我的车' })
  await car.sync('share', { kind: 'settings', enabled: false })
  await car.source('共有', '4.0.0')
  await phone.sync('copy', { id: await other_of(phone), way: 'take' })
  s = await phone.until('says so', s => /没有打开「设置」的同步/.test(s.status_message ?? ''))
  assert.ok(s.options.lyric_size === 75 && s.sync.devices[0].name === '我的车' && s.sync.server === '我的车')
  await phone.until('the source came', s => sources(s).共有 === '4.0.0')
  console.log('backup, name and settings left out: ok')
} finally {
  all.forEach(c => c.kill())
  await sleep(500)
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }).catch(() => {})
}
