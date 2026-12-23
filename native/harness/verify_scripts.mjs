// Plugins the user writes in JavaScript, end to end: template, events, commands, limits, data, restart, MCP.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm } from 'node:fs/promises'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)
const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }
const asked = []
const server = http.createServer((q, r) => { asked.push(q.url); r.setHeader('Content-Type', 'application/json'); r.end('{"hello":"插件"}') })
server.listen(0, '127.0.0.1'); await once(server, 'listening')
const site = `http://127.0.0.1:${server.address().port}`

async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async() => (await fetch(web + '/api/snapshot')).json()
    const post = async(path, body) => (await fetch(web + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })).json()
    const command = (cmd, args = {}) => post('/api/command', { cmd, ...args })
    const ok = async promise => { const r = await promise; assert.equal(r.ok, true, r.error); return r }
    const fails = async(promise, text) => { const r = await promise; assert.equal(r.ok, false); assert.match(r.error, text) }
    const until = async(what, test, seconds = 15) => {
      let s
      for (let i = 0; i < seconds * 20; i++) { s = await state(); if (test(s)) return s; await sleep(50) }
      assert.fail(`${what}: ${s.status_message} ${JSON.stringify(s.scripts)}`)
    }
    const mcp = async(name, args) => {
      const { result, error } = await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } })
      assert.ok(result && !result.isError, JSON.stringify(error || result))
      return JSON.parse(result.content[0].text)
    }
    await check({ web, state, command, ok, fails, until, mcp })
  } finally {
    child.kill()
    if (child.exitCode === null) await once(child, 'exit')
  }
}
const id = 'user.integration.counter', file = 'scripts/counter.js'
const script = s => s.scripts.find(x => x.id === id)
const logged = text => s => script(s)?.log.some(l => l.includes(text))

try {
  await run(async({ web, state, command, ok, fails, until, mcp }) => {
    assert.deepEqual((await state()).scripts, [])
    // The template runs as it is.
    await ok(command('create-user-plugin', { group_id: 'integration', slug: 'counter', name: '计数' }))
    let s = await until('the template runs', s => script(s)?.state === 'running' && script(s).actions.length)
    assert.deepEqual(script(s).actions, ['听过多少首'])
    await ok(command('set-volume', { volume: 0 }))
    const [first, second] = s.tracks
    await command('play-track', { track_id: first.id })
    await until('it hears a song', logged(first.title))
    await command('play-track', { track_id: second.id })
    s = await until('it hears the next one', s => logged(second.title)(s) && s.playback.playing && s.playback.position_ms > 0)
    const count = +script(s).log.at(-1).match(/第 (\d+) 首/)[1]
    await ok(command('script', { action: { op: 'act', id, name: '听过多少首' } }))
    await until('its notice', s => s.status_message === `计数：这个插件启用后共播放了 ${count} 首歌`)
    await fails(command('script', { action: { op: 'act', id, name: '没有' } }), /没有「没有」/)
    console.log('template, events and actions ok')

    // A saved file runs at once, with the data of the one before it.
    const save = (relative_path, content) => ok(command('save-user-plugin', { relative_path, content }))
    await save(file, `
      console.log('接着数', lx.store.get('played'))
      const say = (name, promise) => promise.then(x => console.log(name, '好', x ?? ''), e => console.log(name, '不行', e.message))
      lx.on('state', s => console.log('音量', s.volume))
      lx.action('音量', () => say('音量命令', lx.run({ cmd: 'set-volume', volume: 7 })))
      lx.action('越权', () => say('越权命令', lx.run({ cmd: 'save-user-plugin', relative_path: 'scripts/evil.js', content: '1' })))
      lx.action('网络', () => lx.fetch('${site}/a').then(r => console.log('收到', r.body.hello ?? r.body), e => console.log(e.message)))
    `)
    await until('it goes on', logged(`接着数 ${count}`))
    const act = name => ok(command('script', { action: { op: 'act', id, name } }))
    await until('its actions', s => script(s).actions.length === 3)
    await act('音量')
    s = await until('a command', logged('音量命令 好'))
    assert.equal(s.playback.volume, 7)
    await until('it hears the volume', logged('音量 7'))
    await act('越权')
    await until('a command it may not run', logged('越权命令 不行 插件不能执行「save-user-plugin'))
    assert.equal((await (await fetch(web + '/api/plugin-file?path=scripts/evil.js')).json()).ok, false)
    await act('网络')
    await until('a server it may not ask', logged('没有访问 127.0.0.1 的权限'))
    assert.deepEqual(asked, [])
    const manifest = JSON.parse((await (await fetch(web + '/api/plugin-file?path=scripts/counter.plugin.json')).json()).content)
    manifest.permissions = [{ kind: 'net-domains', scope: ['127.0.0.1'] }]
    await save('scripts/counter.plugin.json', JSON.stringify(manifest))
    await until('it begins anew', s => script(s)?.state === 'running' && script(s).actions.length === 3 && !logged('没有访问')(s))
    await act('网络')
    await until('the answer of the server', logged('收到 插件'))
    assert.deepEqual(asked, ['/a'])
    console.log('commands, permissions and network ok')

    // Broken and endless scripts stop alone. The player goes on.
    await save(file, 'let a = ;')
    s = await until('a broken script', s => script(s)?.state === 'failed')
    const broken = script(s).error
    assert.ok(broken)
    await save(file, 'while (true);')
    const begun = Date.now()
    s = await until('an endless script', s => script(s)?.state === 'failed' && script(s).error !== broken, 40)
    console.log(`endless script ended after ${Date.now() - begun} ms: ${script(s).error} (before: ${broken})`)
    await ok(command('set-volume', { volume: 0 }))

    // Through MCP.
    const read = await mcp('lx_read_plugin_source', { plugin_id: id })
    assert.deepEqual([read.script_path, read.script], [file, 'while (true);'])
    await mcp('lx_edit_plugin_source', { relative_path: file, content: `lx.action('你好', () => lx.notice('来自 MCP'))\nconsole.log('存着', lx.store.get('played'))` })
    await until('it runs again', s => script(s)?.actions[0] === '你好')
    const told = await mcp('lx_scripts', { op: 'act', id, name: '你好' })
    assert.equal(told.scripts[0].state, 'running')
    await until('a notice by MCP', s => s.status_message === '计数：来自 MCP')

    // Off means off.
    await ok(command('toggle-plugin', { plugin_id: id }))
    assert.deepEqual((await until('it ends', s => !script(s))).scripts, [])
    await ok(command('toggle-plugin', { plugin_id: id }))
    await until('it is back', logged(`存着 ${count}`))
    for (const group_id of ['library', 'lyrics', 'audio-dsp']) await ok(command('create-user-plugin', { group_id, slug: 'more-' + group_id, name: group_id }))
    await until('all of them run', s => s.scripts.length === 4 && s.scripts.every(x => x.state === 'running'))
    await fails(command('create-user-plugin', { group_id: 'audio-engine', slug: 'x', name: 'x' }), /不能用脚本开发/)
    await ok(command('remove-user-plugin', { plugin_id: 'user.library.more-library' }))
    await until('one is gone', s => s.scripts.length === 3 && !s.plugins.some(p => p.manifest.id === 'user.library.more-library'))
    // The last one is not touched again: being created is enough to stay on.
    await ok(command('create-user-plugin', { group_id: 'integration', slug: 'last', name: '最后' }))
    s = await state()
    assert.deepEqual(['user.integration.last', 'integration.video-stage'].map(id => s.plugins.find(p => p.manifest.id === id)?.built_in), [false, true])
    console.log('failures, MCP, switching and removing ok')
  })
  await run(async({ until }) => {
    await until('they run after a start', s => s.scripts.length === 4 && s.scripts.every(x => x.state === 'running') && logged('存着')(s))
    console.log('restart ok')
  })
} finally {
  server.close()
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
}
