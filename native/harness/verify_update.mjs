// The player takes a new version of itself: only a list with the right signature counts, only the package it names is
// taken, whoever hands it out. Then it ends, the new program has the place of the old one and goes on with everything.
// A copy of the player in a folder of its own is what changes.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createHash, createSign, generateKeyPairSync } from 'node:crypto'
import { once } from 'node:events'
import { copyFile, mkdir, mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises'
import http from 'node:http'
import net from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import zlib from 'node:zlib'

if (process.platform !== 'win32') { console.log('update skipped: only on Windows'); process.exit() }
const root = await mkdtemp(join(tmpdir(), 'lx-check-')), home = join(root, '播放器'), data = join(root, 'data')
const source = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const exe = join(home, 'LX 播放器.exe')
await mkdir(join(home, 'plugins/scripts'), { recursive: true }); await mkdir(join(home, 'bin')); await mkdir(data)
await copyFile(source, exe)
for (const [name, text] of [['LICENSE.txt', 'old'], ['bin/tool.exe', 'old tool'], ['mine.txt', 'mine'], ['LICENSE.txt.old', 'mine too']]) await writeFile(join(home, name), text)
const sum = b => createHash('sha256').update(b).digest('hex'), fileSum = async f => sum(await readFile(f))

// The same program with a few bytes behind it, which change nothing but its checksum.
const program = Buffer.concat([await readFile(source), Buffer.from('the next one')])
const entries = { 'LX Music/lx-harness.exe': program, 'LX Music/bin/tool.exe': Buffer.from('new tool'), 'LX Music/LICENSE.txt': Buffer.from('new'), 'LX Music/plugins/evil.js': Buffer.from('x') }
function zip(files) {
  const all = [], list = []
  let at = 0
  for (const [name, data] of Object.entries(files)) {
    const packed = zlib.deflateRawSync(data, { level: 1 }), n = Buffer.from(name), common = Buffer.alloc(26), place = Buffer.alloc(14)
    common.writeUInt16LE(20, 0); common.writeUInt16LE(8, 4); common.writeUInt32LE(packed.length, 14); common.writeUInt32LE(data.length, 18); common.writeUInt16LE(n.length, 22)
    const head = Buffer.concat([Buffer.from('PK\x03\x04', 'latin1'), common, n, packed])
    place.writeUInt32LE(at, 10); list.push(Buffer.concat([Buffer.from('PK\x01\x02\x14\x00', 'latin1'), common, place, n])); all.push(head); at += head.length
  }
  const l = Buffer.concat(list), end = Buffer.alloc(22)
  end.write('PK\x05\x06', 'latin1'); end.writeUInt16LE(list.length, 8); end.writeUInt16LE(list.length, 10); end.writeUInt32LE(l.length, 12); end.writeUInt32LE(at, 16)
  return Buffer.concat([...all, l, end])
}
const pack = zip(entries), { publicKey, privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
const news = { release: 900, title: '预览版 900', date: '2030-01-01', notes: '第一条\n第二条', page: 'https://example.com/release', files: { 'windows-x64': { url: 'https://github.com/some/player/releases/download/v900/player.zip', size: pack.length, sha256: sum(pack) } } }
const letter = (what, spoil = t => t) => { const text = JSON.stringify(what); return JSON.stringify({ format: 1, data: spoil(text), signature: createSign('sha256').update(text).sign(privateKey, 'base64') }) }
let list = '', give = pack
const asked = []
const server = http.createServer((q, r) => {
  asked.push(`${q.url} ${q.headers.range || ''}`)
  if (q.url.includes('update.json')) { if (list === null) r.statusCode = 404; return r.end(list || '') }
  const from = Number(q.headers.range?.match(/bytes=(\d+)-/)?.[1] || 0)
  if (from) { r.statusCode = 206; r.setHeader('Content-Range', `bytes ${from}-${give.length - 1}/${give.length}`) }
  r.setHeader('Content-Length', give.length - from)
  // The first try breaks in the middle.
  if (!from && give === pack && !broke) { broke = true; r.write(give.subarray(0, 3 << 20)); return setTimeout(() => r.destroy(), 300) }
  if (slow) return void r.write(give.subarray(from, from + 3e6))
  r.end(give.subarray(from))
})
let broke = false, slow = false
server.listen(0, '127.0.0.1'); await once(server, 'listening')
const line = `http://127.0.0.1:${server.address().port}`
const port = await new Promise(ok => { const s = net.createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => ok(port)) }) }), web = `http://127.0.0.1:${port}`
const env = { ...process.env, LX_NATIVE_DATA_DIR: data, APPDATA: root, LX_NULL_AUDIO: '1', LX_UPDATE_LIST: 'https://raw.githubusercontent.com/some/market/main/update.json', LX_UPDATE_KEY: publicKey.export({ type: 'spki', format: 'der' }).toString('base64') }
const post = async (path, body) => (await fetch(web + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
const command = (cmd, args) => post('/api/command', { cmd, ...args }), update = op => command('update', { action: { op } })
const snap = async () => (await fetch(web + '/api/snapshot')).json(), state = async () => (await snap()).update
const ok = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return r }
const no = async (promise, why) => { const r = await promise; assert.equal(r.ok, false); assert.match(r.error, why) }
const until = async (what, test, seconds = 40) => { let u; for (let i = 0; i < seconds * 5; i++) { u = await state().catch(() => null); if (u && test(u)) return u; await sleep(200) } assert.fail(`${what}: ${JSON.stringify(u)}`) }
const set = settings => ok(command('options', { action: { op: 'set', settings } }))
const mcp = async args => JSON.stringify(await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_update', arguments: args } }))
// The new ones are started by the old ones: they are found by where they lie.
const shell = text => new Promise(done => spawn('powershell', ['-NoProfile', '-Command', text], { windowsHide: true, stdio: 'ignore' }).on('exit', done))
const ours = `Get-Process | Where-Object { $_.Path -eq '${exe}' }`
const child = spawn(exe, ['--headless', '--web', '--bind', `127.0.0.1:${port}`], { env, windowsHide: true, stdio: 'ignore' })
try {
  await until('the start', () => true)
  const { lines } = (await snap()).market
  await set({ update: 'tell', lines: [line], lines_off: lines.map(l => l.address), history: 7 })
  await no(update('download'), /没有新版本/); await no(update('install'), /还没有下载好/)

  // Nobody has published anything: that is no failure.
  list = null; await ok(update('check')); await until('nothing published', u => u.state === 'unpublished')
  // Changed on its way, or signed by nobody.
  for (const bad of [letter(news, t => t.replace('some/player', 'evil/player')), '<html>', JSON.stringify({ data: '{}', signature: '' })]) {
    list = bad; await ok(update('check'))
    const u = await until('no list', u => u.state === 'failed'); assert.match(u.note, /签名|格式/); assert.equal(u.title, '')
  }
  list = letter({ ...news, release: 1 }); await ok(update('check')); await until('nothing new', u => u.state === 'latest')
  list = letter(news); await ok(update('check'))
  let u = await until('the news', u => u.state === 'found')
  assert.equal(u.how, '', 'it does it by itself')
  assert.deepEqual([u.title, u.kind, u.notes, u.page, u.megabytes], ['预览版 900', 'windows-x64', news.notes, news.page, Math.ceil(pack.length / 1e6)])
  let jobs = (await snap()).jobs; assert.deepEqual(jobs.map(j => [j.id, j.state, j.title]), [['player', 'ask', '预览版 900 可以更新了']], 'the user is asked')
  await ok(update('later')); assert.deepEqual((await snap()).jobs, [], 'and not again about the same one'); assert.equal((await state()).state, 'found', 'it is still there')
  await sleep(500); assert.equal((await state()).state, 'found', 'it only says so')

  // A package of somebody else is not taken, however long it is.
  const other = Buffer.from(pack); other[other.length >> 1] ^= 1; give = other
  await ok(update('download')); u = await until('no package', u => u.state === 'failed'); assert.match(u.note, /校验值不一致/)
  give = pack
  await ok(update('download'))
  await until('the package', u => u.state === 'ready')
  assert.ok(asked.some(a => /player\.zip bytes=\d{6,}-/.test(a)), 'it goes on where it broke')
  assert.equal(await fileSum(exe), await fileSum(source), 'nothing changes before the end')

  // On a phone the system installs it. When it does not, the card says why.
  await ok(command('update', { action: { op: 'refused', why: '被手机系统拦下了' } }))
  u = await state(); assert.deepEqual([u.state, u.note], ['ready', '被手机系统拦下了'])
  assert.deepEqual((await snap()).jobs.filter(j => j.id === 'player-ready').map(j => [j.state, j.title, j.detail]), [['ask', '预览版 900 还没有装上', '被手机系统拦下了']])
  await ok(command('update', { action: { op: 'refused', why: '' } })); assert.equal((await state()).note, '')

  // The AI asks first. Then the new one comes up at the same address with the same settings.
  assert.match(await mcp({ op: 'install' }), /user_agreed/)
  await ok(update('install'))
  await once(child, 'exit')
  await until('the new version', () => true)
  assert.equal(await fileSum(exe), sum(program))
  assert.equal((await snap()).options.history, 7)
  const text = name => readFile(join(home, name), 'utf8')
  assert.deepEqual([await text('LICENSE.txt'), await text('bin/tool.exe'), await text('mine.txt'), await text('LICENSE.txt.old')], ['new', 'new tool', 'mine', 'mine too'])
  const here = await readdir(home, { recursive: true })
  assert.ok(!here.some(f => /evil|\.lx-update/.test(f)) && here.some(f => f === 'LX 播放器.exe.old'), here.join())
  u = await state(); assert.equal(u.state, '', 'nothing waits any more')

  // Off, it does not answer. With `auto` it does everything by itself and changes places when the window ends.
  await ok(command('toggle-plugin', { plugin_id: 'integration.updater' }))
  assert.equal((await state()).enabled, false); await no(update('check'), /已停用/)
  await ok(command('toggle-plugin', { plugin_id: 'integration.updater' }))
  await set({ update: 'auto' })
  await shell(`${ours} | Stop-Process -Force`)
  slow = true
  const changed = Buffer.concat([program, Buffer.from('!')]), third = zip({ 'lx-harness.exe': changed })
  give = third; news.files['windows-x64'] = { url: news.files['windows-x64'].url, size: third.length, sha256: sum(third) }; list = letter(news)
  spawn(exe, ['--window', '--hidden', '--web', '--bind', `127.0.0.1:${port}`], { env: { ...env, LX_UPDATE_SOON: '1' }, windowsHide: true, stdio: 'ignore' })
  u = await until('the download by itself', u => u.state === 'loading' && u.percent > 0); assert.ok(u.percent < 100)
  await ok(update('cancel')); await until('the end of it', u => u.state === 'found')
  slow = false; server.closeAllConnections()
  await ok(update('download')); await until('the package', u => u.state === 'ready')
  jobs = (await snap()).jobs; assert.deepEqual([jobs[0]?.id, jobs[0]?.state], ['player-ready', 'ask']); assert.match(jobs[0].detail, /退出时自动装上/)
  assert.equal(await fileSum(exe), sum(program))
  await shell(`Add-Type -Name W -Namespace T -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string t); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p); [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);'
    $all = @(${ours} | ForEach-Object Id); $h = [IntPtr]::Zero
    while (($h = [T.W]::FindWindowExW([IntPtr]::Zero, $h, 'LXMusicAppleV3Shell', [NullString]::Value)) -ne [IntPtr]::Zero) { $p = 0; [void][T.W]::GetWindowThreadProcessId($h, [ref]$p); if ($all -contains $p) { [void][T.W]::PostMessageW($h, 0x8007, [IntPtr]2, [IntPtr]::Zero) } }`)
  for (let i = 0; i < 60 && await fileSum(exe).catch(() => '') !== sum(changed); i++) await sleep(250)
  assert.equal(await fileSum(exe), sum(changed), 'the end puts it in place'); await sleep(1500)
  assert.equal(await state().catch(() => null), null, 'nobody asked for another start')

  // Where the player cannot replace itself, the card and the settings say what to do instead of what is new.
  list = letter({ ...news, title: '预览版 901' }) // the other one was declined
  const other_data = join(root, 'other'); await mkdir(other_data)
  spawn(exe, ['--headless', '--web', '--bind', `127.0.0.1:${port}`], { env: { ...env, LX_NATIVE_DATA_DIR: other_data, LX_DOCKER: '1' }, windowsHide: true, stdio: 'ignore' })
  await until('the start in a container', () => true)
  await set({ update: 'tell', lines: [line], lines_off: lines.map(l => l.address) })
  await ok(update('check')); u = await until('the news in a container', u => u.state === 'found')
  assert.equal(u.kind, ''); assert.match(u.how, /\ndocker load -i .*\ndocker compose up -d\n/); assert.equal((await snap()).jobs[0].detail, u.how)
  assert.match(await mcp({ op: 'status' }), /docker load -i/); await no(update('download'), /发布页/)
  console.log('update ok')
} finally {
  child.kill()
  await shell(`${ours} | Stop-Process -Force`)
  server.closeAllConnections(); server.close(); await sleep(500)
  await rm(root, { recursive: true, force: true, maxRetries: 8, retryDelay: 250 }).catch(() => {})
}
