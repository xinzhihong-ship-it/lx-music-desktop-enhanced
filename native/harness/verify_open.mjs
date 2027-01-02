// Songs opened from the file manager: they play in the window that is there, several come as one list although
// Windows starts the program once for each, a folder is only added. And the cross in the search box.
import assert from 'node:assert/strict'
import { execFile, spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { promisify } from 'node:util'

if (process.platform !== 'win32') { console.log('opening songs: only on Windows, the app for the Mac is tested on a Mac'); process.exit() }
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const root = await mkdtemp(join(tmpdir(), 'lx-check-')), music = join(root, '音乐 & 歌'), more = join(root, 'more')
await mkdir(music); await mkdir(more)
const bytes = 16000 * 60, wav = Buffer.alloc(44 + bytes)
wav.write('RIFF', 0); wav.writeUInt32LE(36 + bytes, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(bytes, 40)
const song = n => join(music, n + '.wav')
for (const n of ['第一首', '2 二', '10 十', '1 一']) await writeFile(song(n), wav)
await writeFile(join(more, '别的.wav'), wav)

const server = createServer().listen(0, '127.0.0.1'); await once(server, 'listening')
const base = `http://127.0.0.1:${server.address().port}`; server.close()
const env = { ...process.env, LX_NATIVE_DATA_DIR: join(root, 'data'), APPDATA: root, LX_NULL_AUDIO: '1' }
const all = []
const start = (...args) => {
  const child = spawn(exe, ['--plugins-dir', join(root, 'plugins'), '--bind', base.slice(7), ...args], { env, stdio: 'ignore' })
  all.push(child)
  return child
}
/** A start that hands over ends soon. */
const end = async child => child.exitCode ?? (await once(child, 'exit', { signal: AbortSignal.timeout(20000) }))[0]
const state = async () => (await fetch(base + '/api/snapshot')).json()
const command = async (cmd, args = {}) => (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
const until = async (what, test) => {
  let s
  for (let i = 0; i < 150; i++) { try { s = await state(); if (test(s)) return s } catch {} await sleep(100) }
  assert.fail(`${what}: ${JSON.stringify([s?.playback.current_track?.title, s?.playback.playing, s?.tracks.map(t => t.title), s?.status_message])}`)
}
const plays = title => s => s.playback.playing && s.playback.current_track?.title === title
const titles = s => s.tracks.map(t => t.title)

const app = start('--window', song('第一首'))
try {
  let s = await until('the song the program was started with', plays('第一首'))
  assert.deepEqual(titles(s), ['第一首'])

  // Three songs chosen in Explorer: three starts at the same moment.
  const others = ['10 十', '2 二', '1 一'].map(n => start(song(n)))
  const ends = await Promise.all(others.map(end))
  assert.deepEqual(ends, [0, 0, 0], 'they hand over and end')
  s = await until('three songs as one list', s => plays('1 一')(s) && s.tracks.length === 4)
  assert.equal(s.active_playlist_title, '本地音乐')
  assert.deepEqual((await (await fetch(base + '/api/queue')).json()).songs.map(t => t.title), ['1 一', '2 二', '10 十'], 'only these play, not all of this computer')
  await command('next-track')
  await until('the next of them', plays('2 二'))

  // A folder is only added.
  assert.equal(await end(start(more)), 0)
  s = await until('the folder', s => titles(s).includes('别的'))
  assert.ok(plays('2 二')(s), 'the song goes on')

  // A search is no file, whatever it ends in.
  assert.equal(await end(start('-search=没有这首.mp3')), 0)
  s = await until('the search', s => s.search_history.includes('没有这首.mp3'))
  assert.ok(plays('2 二')(s), 'the song goes on')

  // The search box, asked by messages as Windows sends them.
  await command('options', { action: { op: 'set', settings: { focus_search: false } } })
  const script = `
Add-Type -Name W -Namespace T -MemberDefinition '
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string t);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
[DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SendMessageW")] public static extern IntPtr Text(IntPtr h, uint m, IntPtr w, string l);
[DllImport("user32.dll", EntryPoint="SendMessageW")] public static extern IntPtr Send(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out R r);
[DllImport("user32.dll")] public static extern int MapWindowPoints(IntPtr a, IntPtr b, ref R r, int n);
public struct R { public int l, t, r, b; }'
$h = [IntPtr]::Zero
while (($h = [T.W]::FindWindowExW([IntPtr]::Zero, $h, 'LXMusicAppleV3Shell', [NullString]::Value)) -ne [IntPtr]::Zero) { $p = 0; [void][T.W]::GetWindowThreadProcessId($h, [ref]$p); if ($p -eq ${app.pid}) { break } }
$e = [T.W]::GetDlgItem($h, 201)
function Length { [int][T.W]::Send($e, 0xE, 0, 0) }
function Place { $r = New-Object T.W+R; [void][T.W]::GetClientRect($e, [ref]$r); [void][T.W]::MapWindowPoints($e, $h, [ref]$r, 2); $r }
$wide = Place
[void][T.W]::Text($e, 0xC, 0, 'two words'); Start-Sleep -Milliseconds 900
$r = Place; $full = Length
[void][T.W]::Send($e, 0xB1, 9, 9); [void][T.W]::Send($e, 0x102, 0x7f, 0); $word = Length
$at = [IntPtr](([int](($r.t + $r.b) / 2) -shl 16) -bor ($r.r + [int](13 * [T.W]::GetDpiForWindow($h) / 96)))
foreach ($m in 0x200, 0x201, 0x202) { [void][T.W]::PostMessageW($h, $m, 0, $at) }
Start-Sleep -Milliseconds 900
"$full $word $(Length) $($wide.r -gt $r.r) $((Place).r -eq $wide.r)"`
  const { stdout } = await promisify(execFile)('powershell', ['-NoProfile', '-Command', script], { windowsHide: true })
  // Ctrl+Backspace leaves "two ", after the click nothing is left and the box is as wide as before.
  assert.equal(stdout.trim(), '9 4 0 True True')
} finally {
  const gone = app.exitCode === null ? once(app, 'exit') : null
  await once(spawn('taskkill', ['/PID', app.pid], { stdio: 'ignore' }), 'exit')
  if (gone && !await Promise.race([gone, sleep(5000, null, { ref: false })])) { app.kill(); await gone }
  for (const c of all) if (c.exitCode === null) c.kill()
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 })
}
console.log('songs from the file manager open and play, search box empties ok')
