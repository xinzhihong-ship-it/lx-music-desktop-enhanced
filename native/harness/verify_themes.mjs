// Themes end to end: the built-in ones, the user's own with a picture, following the system, restarts, and MCP.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { crc32, deflateSync } from 'node:zlib'

const root = await mkdtemp(join(tmpdir(), 'lx-check-')), plugins = join(root, 'plugins')
await mkdir(plugins)
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const post = async (path, body) => (await fetch(base + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const act = (op, args = {}) => post('/api/command', { cmd: 'appearance', action: { op, ...args } })
    await check({
      base, post,
      state: async () => (await fetch(base + '/api/snapshot')).json(),
      ok: async (op, args) => { const r = await act(op, args); assert.equal(r.ok, true, `${op} ${r.error}`); return r.snapshot },
      refused: async (op, args, why) => { const r = await act(op, args); assert.equal(r.ok, false, op); assert.match(r.error, why) },
    })
  } finally {
    const closed = once(child, 'exit')
    child.kill()
    await closed
  }
}
const light = hex => { const [r, g, b] = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255).map(c => c <= .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4); return .2126 * r + .7152 * g + .0722 * b }
const contrast = (a, b) => { const [x, y] = [light(a), light(b)].sort((a, b) => b - a); return (x + .05) / (y + .05) }
const chunk = (kind, data) => {
  const body = Buffer.concat([Buffer.from(kind), data]), out = Buffer.alloc(body.length + 8)
  out.writeUInt32BE(data.length, 0); body.copy(out, 4); out.writeUInt32BE(crc32(body), body.length + 4)
  return out
}
// 64 x 64, red.
const head = Buffer.from([0, 0, 0, 64, 0, 0, 0, 64, 8, 2, 0, 0, 0]), line = Buffer.from([0, ...Array(64).fill([200, 30, 30]).flat()])
const png = Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', head), chunk('IDAT', deflateSync(Buffer.concat(Array(64).fill(line)))), chunk('IEND', Buffer.alloc(0))])
await writeFile(join(root, 'red.png'), png)
await writeFile(join(root, 'text.jpg'), 'no picture')

let own
try {
  await run(async ({ base, state, ok, refused, post }) => {
    let s = await state()
    const all = s.appearance.themes
    assert.ok(all.length >= 19, String(all.length))
    assert.equal(new Set(all.map(t => t.name)).size, all.length)
    let pictures = 0
    for (const t of all) {
      s = await ok('use', { id: t.id })
      assert.equal(s.appearance.active, t.id)
      assert.equal(s.theme.dark, t.dark, t.name)
      assert.equal(s.plugins.filter(p => p.enabled && p.manifest.id === t.id).length, 1)
      const c = s.theme
      assert.ok(contrast(c.text_primary, c.bg_canvas) >= 7, `${t.name} text ${contrast(c.text_primary, c.bg_canvas)}`)
      assert.ok(contrast(c.text_primary, c.bg_surface) >= 7, `${t.name} text on cards`)
      assert.ok(contrast(c.text_secondary, c.bg_canvas) >= 4, `${t.name} second text ${contrast(c.text_secondary, c.bg_canvas)}`)
      const r = await fetch(`${base}/api/theme-picture?id=${encodeURIComponent(t.id)}`)
      assert.equal(r.status, t.picture ? 200 : 404, t.name)
      const bytes = await r.arrayBuffer()
      if (t.picture) { pictures++; assert.ok(bytes.byteLength > 10000); assert.match(r.headers.get('content-type'), /^image\//) }
    }
    assert.equal(pictures, 5)
    await refused('use', { id: 'theme.none' }, /没有这个主题/)
    await refused('use', { id: 'playback.queue' }, /没有这个主题/)
    await ok('use', { id: all[0].id })
    await refused('edit', { theme: { accent: '#FF0000' } }, /官方主题/)
    await refused('remove', { id: all[0].id }, /官方主题/)
    console.log(all.length, 'themes, readable,', pictures, 'with a picture')

    // A theme of one's own starts as the one in use.
    await ok('use', { id: all.find(t => !t.dark && !t.picture).id })
    const from = (await state()).theme
    s = await ok('new', { name: '  晚霞  ' })
    own = s.appearance.active
    assert.ok(own.startsWith('user.theme.'))
    assert.equal(s.appearance.themes.find(t => t.id === own).name, '晚霞')
    assert.equal(s.theme.accent, from.accent)
    s = await ok('edit', { theme: { accent: '#3A7BD5', tint: 60 } })
    assert.equal(s.theme.accent.toUpperCase(), '#3A7BD5')
    const tinted = s.theme.bg_canvas
    s = await ok('edit', { theme: { tint: 0 } })
    assert.notEqual(s.theme.bg_canvas, tinted)
    s = await ok('edit', { theme: { dark: true } })
    assert.ok(s.theme.dark && light(s.theme.bg_canvas) < .05 && contrast(s.theme.text_primary, s.theme.bg_canvas) >= 7)
    s = await ok('edit', { theme: { bg_canvas: '#102030' } })
    assert.equal(s.theme.bg_canvas, '#102030')
    s = await ok('edit', { theme: { bg_canvas: null } })
    assert.notEqual(s.theme.bg_canvas, '#102030')
    for (const theme of [{ accent: 'red' }, { accent: null }, { dark: 1 }, { tint: 101 }, { font_family: 'x;}body{' }, { other: 1 }]) {
      await refused('edit', { theme }, /./)
    }
    s = await ok('rename', { name: '夜色' })
    assert.equal(s.appearance.themes.find(t => t.id === own).name, '夜色')
    await refused('rename', { name: '  ' }, /名称/)

    s = await ok('picture', { path: join(root, 'red.png') })
    assert.ok(s.theme.picture)
    const r = await fetch(`${base}/api/theme-picture?id=${own}`)
    assert.equal(r.status, 200)
    assert.deepEqual([...new Uint8Array(await r.arrayBuffer())].slice(0, 2), [0xff, 0xd8])
    await refused('picture', { path: join(root, 'text.jpg') }, /图片/)
    await refused('picture', { path: join(root, 'missing.jpg') }, /无法读取/)
    assert.ok((await state()).theme.picture)
    s = await ok('edit', { theme: { dim: 40 } })
    assert.equal(s.theme.dim, 40)
    assert.equal((await readdir(join(plugins, 'themes', 'pictures'))).length, 1)
    // A theme can only show pictures of its own folder.
    for (const id of ['..%2f..%2fred.png', '', 'user.theme.none']) assert.equal((await fetch(`${base}/api/theme-picture?id=${id}`)).status, 404)
    console.log('own theme: colours, picture, refusals')

    // Following the system chooses a half each.
    const day = all.find(t => !t.dark).id
    s = await ok('follow', { on: true })
    assert.ok(s.appearance.follow)
    s = await ok('use', { id: day })
    s = await ok('use', { id: own })
    assert.deepEqual([s.appearance.light, s.appearance.dark], [day, own])
    assert.ok(!s.appearance.light_theme.dark && s.appearance.dark_theme.dark)
    assert.equal((await post('/api/command', { cmd: 'appearance', action: { op: 'system', dark: true } })).ok, false, 'only the window says what the system does')
  })
  const saved = await Promise.all((await readdir(join(plugins, 'themes'))).filter(f => f.endsWith('.json')).map(async f => JSON.parse(await readFile(join(plugins, 'themes', f), 'utf8'))))
  assert.equal(saved.find(m => m.id === own).name, '夜色')

  await run(async ({ state, ok, post }) => {
    let s = await state()
    assert.ok(s.appearance.follow && s.appearance.dark === own && s.appearance.dark_theme.dim === 40)
    s = await ok('follow', { on: false })
    s = await ok('use', { id: own })
    s = await ok('picture', { path: '' })
    assert.ok(!s.theme.picture)
    assert.equal((await readdir(join(plugins, 'themes', 'pictures'))).length, 0)

    const mcp = async args => JSON.parse((await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'lx_appearance', arguments: args } })).result.content[0].text)
    let m = await mcp({ op: 'status' })
    assert.equal(m.appearance.active, own)
    m = await mcp({ op: 'edit', theme: { accent: '#22AA66' } })
    assert.equal(m.colors.accent, '#22AA66')

    s = await ok('remove', { id: own })
    assert.ok(!s.appearance.themes.some(t => t.id === own) && s.appearance.active !== own && s.appearance.dark !== own)
    assert.equal(s.plugins.filter(p => p.enabled && p.manifest.id === s.appearance.active).length, 1)
    console.log('restart, MCP and removal')
  })
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
}
