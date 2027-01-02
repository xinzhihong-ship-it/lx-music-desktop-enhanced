// LX_TEST_EXE=<player> node verify_rel4_paths.mjs. Only generated silent WAVs and a private library.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { link, mkdir, mkdtemp, rename, rm, stat, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join, resolve, sep } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const exe = resolve(process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url)))
const local = 'local:all', love = 'native:favorites'
const id = file => 'path:' + file
const ids = s => s.tracks.map(t => t.id)
const missing = s => s.tracks.filter(t => t.missing).map(t => t.id).sort()
const pair = dir => ['first', 'second'].map(album => join(dir, album, '01.wav'))

async function silence(file) {
  const wav = Buffer.alloc(44 + 16000)
  wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8)
  wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
  wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28); wav.writeUInt16LE(2, 32)
  wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40)
  await mkdir(dirname(file), { recursive: true })
  await writeFile(file, wav, { flag: 'wx' })
}

function address(child) {
  return new Promise((ready, fail) => {
    const lines = createInterface({ input: child.stdout })
    const timeout = setTimeout(() => fail(new Error('player startup timed out')), 15000)
    lines.on('line', line => {
      const url = line.match(/http:\/\/127\.0\.0\.1:\d+/)
      if (url) { clearTimeout(timeout); ready(url[0]) }
    })
    child.once('error', fail)
    lines.once('close', () => { clearTimeout(timeout); fail(new Error('player exited before startup')) })
  })
}

async function check(base, root, scenario) {
  async function request(body, who = 'paths') {
    const url = base + '/api/' + (body ? 'command' : 'snapshot') + '?who=' + who
    const res = await fetch(url, {
      signal: AbortSignal.timeout(15000),
      ...(body && { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }),
    })
    assert.equal(res.status, 200)
    return res.json()
  }
  async function ok(cmd, args, who) {
    const reply = await request({ cmd, ...args }, who)
    assert.equal(reply.ok, true, cmd + ' ' + reply.error)
    return reply.snapshot
  }
  const open = playlist_id => ok('open-playlist', { playlist_id })
  await ok('options', { action: { op: 'set', settings: { update: 'off', plugin_update: 'off', source_update: 'off' } } })
  await ok('activate-plugin', { plugin_id: 'language.zh-cn' })

  const old = join(root, 'old'), occupied = join(root, 'new'), upper = join(root, 'NEW')
  const [first, second] = pair(old), [free, existing] = pair(occupied)
  for (const file of [first, second, free, existing]) await silence(file)
  const paths = [first, second, existing], all = paths.map(id)
  const imported = await ok('import-local-paths', { paths })
  assert.deepEqual(ids(imported).sort(), [...all].sort())
  const name = '路径回归'
  const own = (await ok('create-playlist', { name })).playlists.find(p => p.name === name).id
  await open(local)
  await ok('lists', { action: { op: 'add', list_id: love, track_ids: all } })
  await ok('lists', { action: { op: 'add', list_id: own, track_ids: [all[1], all[2], all[0]] } })
  const before = new Map()
  for (const list of [love, own, local]) {
    const order = ids(await open(list))
    assert.deepEqual([...order].sort(), [...all].sort())
    before.set(list, order)
  }

  // Case-sensitive volumes also need a positive test: NEW and new can be different albums.
  const caseAlias = await stat(pair(upper)[1]).then(() => true, e => {
    if (e.code === 'ENOENT') return false
    throw e
  })
  const [operation, variant] = scenario.includes('-') ? scenario.split('-') : ['local', scenario]
  if (variant === 'case' && !caseAlias) {
    console.log('case-sensitive volume, no NEW alias')
    return
  }
  const moved = caseAlias ? join(root, 'moved') : upper
  await rename(old, moved)
  const lost = [id(first), id(second)].sort()
  let snapshot = await open(local)
  const deadline = performance.now() + 10000
  while (missing(snapshot).length !== 2 && performance.now() < deadline) {
    await sleep(60)
    snapshot = await request()
  }
  assert.deepEqual(missing(snapshot), lost)
  if (scenario !== 'relocate') {
    // A can undo a playlist-only change even after B removes the file
    // from the local library. All three kinds of undo must check aliases.
    const target = variant === 'case' ? upper : variant === 'exact' ? occupied : join(root, 'links')
    if (variant === 'links') {
      for (const [i, file] of pair(target).entries()) {
        await mkdir(dirname(file), { recursive: true })
        await link(pair(occupied)[i], file)
      }
    }
    let removed
    if (operation === 'unlike') {
      removed = await ok('lists', { action: { op: 'put', list_id: love, track_id: id(existing), on: false } })
      assert.ok(!ids(await open(love)).includes(id(existing)))
    } else if (operation === 'playlist') {
      removed = await ok('lists', { action: { op: 'remove', list_id: own, track_ids: [id(existing)] } })
      assert.ok(!ids(await open(own)).includes(id(existing)))
    }
    const who = removed ? 'other' : 'paths'
    await ok('open-playlist', { playlist_id: local }, who)
    const selection = { list_id: local, track_ids: [id(existing)] }
    const preview = await request({ cmd: 'lists', action: { op: 'ask-remove', ...selection } }, who)
    assert.ok(preview.ok && preview.confirmation, preview.error)
    const localRemoval = await ok('lists', { action: { op: 'remove', ...selection, confirmation: preview.confirmation } }, who)
    const operation_id = (removed ?? localRemoval).jobs.find(j => j.state === 'undo')?.id
    assert.ok(operation_id)
    const reply = await request({ cmd: 'lists', action: { op: 'relocate', track_id: id(first), path: target } }, 'other')
    assert.equal(reply.ok, true, reply.error)
    const expected = list => before.get(list).filter(k => k !== id(existing)).map(k => id(pair(target)[all.indexOf(k)]))
    for (const list of before.keys()) assert.deepEqual(ids(await open(list)), expected(list))
    const undo = await request({ cmd: 'lists', action: { op: 'undo', operation_id } })
    for (const list of before.keys()) {
      const s = await open(list)
      assert.deepEqual(ids(s), expected(list), scenario + ' undo changed ' + list + ': ' + ids(s).length + ' rows')
      assert.ok(s.tracks.every(t => t.liked && !t.missing))
    }
    if (variant === 'exact') {
      assert.equal(undo.ok, true, undo.error)
    } else {
      assert.equal(undo.ok, false, 'alias must reject the entire undo')
      assert.match(undo.error, /已在曲库.*撤销/)
      assert.equal(undo.snapshot.jobs.find(j => j.state === 'undo')?.id, operation_id)
    }
    console.log('undo after relocation', scenario, 'ok')
    return
  }
  const relocate = path => request({ cmd: 'lists', action: { op: 'relocate', track_id: id(first), path } })
  async function verify(label, changes = new Map()) {
    for (const [list, order] of before) {
      const s = await open(list)
      assert.deepEqual(ids(s), order.map(key => changes.get(key) ?? key), label + ' ' + list + ' order')
      assert.deepEqual(missing(s), changes.size ? [] : lost, label + ' ' + list + ' missing')
      assert.ok(s.tracks.every(t => t.liked), label + ' ' + list + ' liked')
    }
  }
  async function conflict(label, path) {
    const reply = await relocate(path)
    assert.equal(reply.ok, false, label + ' must reject the whole batch')
    assert.match(reply.error, /已在曲库/, label)
    assert.deepEqual(ids(reply.snapshot), before.get(local), label + ' response')
    await verify(label)
    console.log(label, 'ok')
  }

  if (caseAlias) await conflict('case alias of occupied folder', upper)
  // Do not let path.join remove the components being tested.
  await conflict('parent components', [occupied, 'first', '..', '.', 'second', '01.wav'].join(sep))
  if (process.platform === 'win32') await conflict('mixed separators', existing.replaceAll('\\', '/'))
  const alias = join(root, 'alias')
  await symlink(occupied, alias, process.platform === 'win32' ? 'junction' : 'dir')
  await conflict('directory alias with one occupied target', alias)
  const same = join(root, 'same.wav')
  await link(existing, same)
  await conflict('hard link to occupied file', same)
  const twins = join(root, 'twins'), [a, b] = pair(twins)
  await silence(a)
  await mkdir(dirname(b), { recursive: true })
  await link(a, b)
  await conflict('two targets of one batch are hard links', twins)

  const result = await relocate(moved)
  assert.equal(result.ok, true, result.error)
  const changes = new Map(pair(old).map((file, i) => [id(file), id(pair(moved)[i])]))
  assert.deepEqual(ids(result.snapshot), before.get(local).map(key => changes.get(key) ?? key))
  await verify('distinct files', changes)
  console.log(caseAlias ? 'distinct files' : 'case-sensitive NEW and new', 'ok')
}

async function run(scenario) {
  const root = await mkdtemp(join(process.env.LX_TEST_ROOT || tmpdir(), 'lx-paths-'))
  let child, closed
  try {
    const plugins = join(root, 'plugins')
    await mkdir(plugins)
    const env = {
      ...process.env, LX_NATIVE_DATA_DIR: root, HOME: root, APPDATA: root, LOCALAPPDATA: root,
      TMPDIR: root, TMP: root, TEMP: root, XDG_CONFIG_HOME: root, XDG_CACHE_HOME: root,
      LX_NULL_AUDIO: '1', LX_PROXY: '127.0.0.1:1',
    }
    delete env.LX_UPDATE_SOON
    child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins],
      { env, cwd: root, windowsHide: true, stdio: ['ignore', 'pipe', 'inherit'] })
    closed = new Promise(done => child.once('close', done))
    await check(await address(child), root, scenario)
  } finally {
    if (child) { child.kill(); await closed }
    await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
  }
}

const variants = ['exact', 'case', 'links']
const cases = ['relocate', ...variants, ...['unlike', 'playlist'].flatMap(op => variants.map(v => op + '-' + v))]
for (const name of process.argv.length > 2 ? process.argv.slice(2) : cases) {
  assert.ok(cases.includes(name))
  await run(name)
}
