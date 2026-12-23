// Runs the sync and database code of the original application in plain node, for verify_sync.mjs.
// Only Electron, its window messages and its native SQLite binding are replaced.
// Commands arrive as JSON lines on stdin; answers and events leave as JSON lines on stdout.
import { registerHooks } from 'node:module'
import { existsSync, mkdirSync, readFileSync, statSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { fileURLToPath, pathToFileURL } from 'node:url'

const src = fileURLToPath(new URL('../../../src/', import.meta.url))
const out = value => process.stdout.write(JSON.stringify(value) + '\n')
for (const name of ['log', 'info', 'warn', 'error']) {
  console[name] = (...args) => { if (process.env.LX_HOST_LOG) process.stderr.write(args.map(String).join(' ') + '\n') }
}

const stubs = {
  'better-sqlite3': `
    import { DatabaseSync } from 'node:sqlite'
    export default class Database extends DatabaseSync {
      constructor(path, options = {}) {
        if (options.fileMustExist && !process.getBuiltinModule('node:fs').existsSync(path)) throw new Error('missing')
        super(path)
      }
      prepare(sql) {
        const statement = super.prepare(sql)
        statement.setAllowUnknownNamedParameters(true)
        const plain = args => args.map(v => v === undefined ? null : v)
        return { run: (...a) => statement.run(...plain(a)), all: (...a) => statement.all(...plain(a)).map(r => ({ ...r })), get: (...a) => { const r = statement.get(...plain(a)); return r && { ...r } } }
      }
      pragma(text) { return this.exec('PRAGMA ' + text) }
      transaction(run) {
        return (...args) => {
          this.exec('BEGIN')
          try { const result = run(...args); this.exec('COMMIT'); return result } catch (error) { this.exec('ROLLBACK'); throw error }
        }
      }
    }`,
  '@main/modules/winMain': `
    const host = globalThis.syncHost
    export const sendSelectMode = (name, type, listener) => host.ask(name, type, listener)
    export const removeSelectModeListener = () => {}
    export const sendCloseSelectMode = () => {}
    export const sendClientStatus = status => host.status(status)
    export const sendServerStatus = status => host.status(status)`,
  '@common/utils': `
    export * from '@common/utils/common'
    const quiet = (...args) => console.log(...args)
    export const log = { info: quiet, warn: quiet, error: quiet }`,
  '@main/utils/request': `
    export const httpFetch = async(url, options) => {
      const response = await fetch(url, { headers: options.headers, signal: AbortSignal.timeout(options.timeout) })
      return { body: await response.text(), statusCode: response.status }
    }`,
}
const ts = (await import(pathToFileURL(join(src, '../node_modules/typescript/lib/typescript.js')))).default
registerHooks({
  resolve(name, context, next) {
    if (stubs[name]) return { url: 'stub:' + name, shortCircuit: true }
    let path = name.startsWith('@main/') || name.startsWith('@common/') ? join(src, name.slice(1))
      : name.startsWith('.') && context.parentURL?.startsWith('file:') ? resolve(dirname(fileURLToPath(context.parentURL)), name) : null
    if (path?.startsWith(src)) {
      path = [path, path + '.ts', join(path, 'index.ts')].find(p => existsSync(p) && statSync(p).isFile())
      return { url: pathToFileURL(path).href, shortCircuit: true }
    }
    return next(name, context.parentURL?.startsWith('stub:') ? { ...context, parentURL: pathToFileURL(src).href } : context)
  },
  load(url, context, next) {
    if (url.startsWith('stub:')) return { format: 'module', source: stubs[url.slice(5)], shortCircuit: true }
    if (!url.endsWith('.ts')) return next(url, context)
    const path = fileURLToPath(url)
    const { outputText } = ts.transpileModule(readFileSync(path, 'utf8'), { fileName: path, compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ESNext } })
    return { format: 'module', source: `const __dirname=${JSON.stringify(dirname(path))};` + outputText, shortCircuit: true }
  },
})

let status = {}
let question = null
globalThis.syncHost = {
  ask(name, type, listener) { question = listener; out({ event: 'ask', name, type }) },
  status(value) { status = structuredClone(value) },
}
const data = process.argv[2]
mkdirSync(data, { recursive: true })
const load = path => import(pathToFileURL(join(src, path)).href)
const { init } = await load('main/worker/dbService/db.ts')
const modules = await load('main/worker/dbService/modules/index.ts')
init(data)
globalThis.lxDataPath = data
globalThis.lx = {
  worker: {
    // The application reaches these through a worker, so every call is asynchronous there.
    dbService: Object.fromEntries(Object.entries({ ...modules.list, ...modules.dislike_list }).map(([name, run]) => [name, async(...args) => run(...args)])) },
  event_list: new (await load('main/event/ListEvent.ts')).Event(),
  event_dislike: new (await load('main/event/DislikeEvent.ts')).Event(),
  appSetting: { 'sync.server.maxSsnapshotNum': 5, 'list.addMusicLocationType': 'top' },
}
if (process.env.LX_HOST_LOG) {
  for (const events of [globalThis.lx.event_list, globalThis.lx.event_dislike]) {
    for (const name of Object.getOwnPropertyNames(Object.getPrototypeOf(events)).filter(n => /^(list|dislike)_/.test(n))) {
      const run = events[name]
      events[name] = async function(...args) {
        const note = `${Date.now() % 1e6} ${name} ${JSON.stringify(args).slice(0, 160)}`
        console.log('>', note)
        try { return await run.apply(this, args) } finally { console.log('<', Date.now() % 1e6, name) }
      }
    }
  }
}
const sync = await load('main/modules/sync/index.ts')
const { getLocalListData } = await load('main/modules/sync/listEvent.ts')
const { getLocalDislikeData } = await load('main/modules/sync/dislikeEvent.ts')

const commands = {
  serve: port => sync.startServer(port),
  connect: (host, code) => sync.connectServer(host, code),
  stop: async() => { await sync.stopServer(); await sync.disconnectServer() },
  choose: mode => { question(mode); question = null },
  status: () => status,
  data: async() => ({ lists: await getLocalListData(), rules: await getLocalDislikeData() }),
  // What the window does when the user edits something.
  list: (name, ...args) => globalThis.lx.event_list[name](...args),
  dislike: (name, ...args) => globalThis.lx.event_dislike[name](...args),
}
process.on('unhandledRejection', error => out({ event: 'error', error: String(error?.stack ?? error) }))
out({ event: 'ready' })
for await (const line of createInterface({ input: process.stdin })) {
  const { id, run, args = [] } = JSON.parse(line)
  try {
    out({ id, value: (await commands[run](...args)) ?? null })
  } catch (error) {
    out({ id, error: String(error?.message ?? error) })
  }
}
process.exit(0)
