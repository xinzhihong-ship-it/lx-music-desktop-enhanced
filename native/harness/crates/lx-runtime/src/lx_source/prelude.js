// What a custom source finds around it: `lx` (API 2.0.0, as in the original user-api preload) and the
// few browser globals such scripts use. `host` reaches the player; scripts never see it.
(function (host, aboutText) {
  'use strict'
  const about = JSON.parse(aboutText)
  const OP = { timer: 1, clear: 2, request: 3, abort: 4, emit: 5, random: 6, md5: 7, aes: 8, rsa: 9, inflate: 10, deflate: 11, decode: 12, encode: 13, inlineSource: 14 }
  const { parse } = JSON
  // Half of a character, as of a picture sign cut in two, is written as an escape that the player cannot read.
  const stringify = value => {
    const text = JSON.stringify(value)
    return text && text.includes('\\ud') ? text.replace(/\\\\|\\ud[89a-f][0-9a-f]{2}/g, found => found.length > 2 ? '\ufffd' : found) : text
  }
  let resolveVideo, pendingVideo
  const emit = (kind, data) => {
    // A detached timer or request callback can fail after the resolver has returned. Never
    // publish its exception text in the diagnostics of a script that handles private media.
    if (kind === 'error' && resolveVideo) data = { message: '插件回调出错，已隐藏详情' }
    host(OP.emit, stringify(Object.assign({ kind }, data)))
  }
  // Even reading an exception's message or coercing it to text can throw a second exception.
  const message = error => resolveVideo ? '插件回调出错，已隐藏详情' : String((error && error.message) || error || 'failed')
  const global = globalThis

  // Bytes
  const names = { utf8: 'utf8', 'utf-8': 'utf8', hex: 'hex', base64: 'base64', base64url: 'base64url', latin1: 'latin1', binary: 'latin1', ascii: 'latin1', ucs2: 'utf16le', 'ucs-2': 'utf16le', utf16le: 'utf16le', 'utf-16le': 'utf16le' }
  const encoding = name => {
    if (name == null) return 'utf8'
    const found = names[String(name).toLowerCase()]
    if (!found) throw new TypeError('Unknown encoding: ' + name)
    return found
  }
  const encode = (text, name) => new Uint8Array(host(OP.encode, encoding(name) + ':' + String(text)))
  const decode = (bytes, name) => host(OP.decode, name, bytes)
  const view = data => {
    if (data instanceof Uint8Array) return data
    if (ArrayBuffer.isView(data)) return new Uint8Array(data.buffer, data.byteOffset, data.byteLength)
    if (data instanceof ArrayBuffer) return new Uint8Array(data)
    return null
  }
  const bytesOf = data => {
    const bytes = view(data)
    if (bytes) return bytes
    if (Array.isArray(data)) return Uint8Array.from(data)
    if (data && data.type === 'Buffer' && Array.isArray(data.data)) return Uint8Array.from(data.data)
    if (data == null) throw new TypeError('data is required')
    return encode(data)
  }
  class Buffer extends Uint8Array {
    static from(data, name, length) {
      if (typeof data === 'string') return Buffer.wrap(encode(data, name))
      if (data instanceof ArrayBuffer) return new Buffer(data, name || 0, length === undefined ? data.byteLength - (name || 0) : length)
      const bytes = bytesOf(data)
      const out = new Buffer(bytes.length)
      out.set(bytes)
      return out
    }
    static wrap(bytes) { return new Buffer(bytes.buffer, bytes.byteOffset, bytes.byteLength) }
    static alloc(size, fill, name) {
      const out = new Buffer(size)
      return fill === undefined ? out : out.fill(fill, 0, size, name)
    }
    static allocUnsafe(size) { return new Buffer(size) }
    static isBuffer(data) { return data instanceof Buffer }
    static isEncoding(name) { return String(name).toLowerCase() in names }
    static byteLength(data, name) { return typeof data === 'string' ? encode(data, name).length : bytesOf(data).length }
    static concat(list, total) {
      const parts = list.map(bytesOf)
      const out = new Buffer(total === undefined ? parts.reduce((sum, part) => sum + part.length, 0) : total)
      let at = 0
      for (const part of parts) {
        const rest = part.subarray(0, out.length - at)
        out.set(rest, at)
        at += rest.length
      }
      return out
    }
    static compare(a, b) {
      const size = Math.min(a.length, b.length)
      for (let i = 0; i < size; i++) if (a[i] !== b[i]) return a[i] < b[i] ? -1 : 1
      return Math.sign(a.length - b.length)
    }
    toString(name, start, end) { return decode(super.subarray(start || 0, end === undefined ? this.length : end), encoding(name)) }
    slice(start, end) { return Buffer.wrap(super.subarray(start, end)) }
    subarray(start, end) { return Buffer.wrap(super.subarray(start, end)) }
    equals(other) { return Buffer.compare(this, other) === 0 }
    toJSON() { return { type: 'Buffer', data: Array.from(this) } }
    copy(target, at = 0, start = 0, end = this.length) {
      const part = super.subarray(start, Math.min(end, start + target.length - at))
      target.set(part, at)
      return part.length
    }
    write(text, at = 0, length, name) {
      if (typeof at === 'string') { name = at; at = 0; length = undefined } else if (typeof length === 'string') { name = length; length = undefined }
      const bytes = encode(text, name).subarray(0, Math.min(length === undefined ? Infinity : length, this.length - at))
      this.set(bytes, at)
      return bytes.length
    }
    fill(value, start = 0, end = this.length, name) {
      if (typeof value === 'string') {
        const bytes = encode(value, name)
        if (!bytes.length) return super.fill(0, start, end)
        for (let i = start; i < end; i++) this[i] = bytes[(i - start) % bytes.length]
        return this
      }
      return super.fill(value, start, end)
    }
    indexOf(value, from = 0) {
      if (typeof value === 'number') return super.indexOf(value, from)
      const bytes = bytesOf(value)
      for (let i = from; i <= this.length - bytes.length; i++) {
        let n = 0
        while (n < bytes.length && this[i + n] === bytes[n]) n++
        if (n === bytes.length) return i
      }
      return -1
    }
    includes(value, from) { return this.indexOf(value, from) >= 0 }
  }
  const number = (name, size, little, signed) => {
    Buffer.prototype['read' + name] = function (at = 0) {
      let value = 0
      for (let i = 0; i < size; i++) value = value * 256 + this[little ? at + size - 1 - i : at + i]
      return signed && value >= 2 ** (size * 8 - 1) ? value - 2 ** (size * 8) : value
    }
    Buffer.prototype['write' + name] = function (value, at = 0) {
      if (value < 0) value += 2 ** (size * 8)
      for (let i = 0; i < size; i++) {
        this[little ? at + i : at + size - 1 - i] = value % 256
        value = Math.floor(value / 256)
      }
      return at + size
    }
  }
  for (const [kind, signed] of [['UInt', false], ['Uint', false], ['Int', true]]) {
    number(kind + '8', 1, true, signed)
    for (const bits of [16, 32]) for (const [end, little] of [['LE', true], ['BE', false]]) number(kind + bits + end, bits / 8, little, signed)
  }

  // Time
  let last = 0
  const timers = new Map()
  const later = (run, time, args, every) => {
    if (typeof run !== 'function') { const code = String(run); run = () => { (0, eval)(code) } }
    const id = ++last
    time = Math.max(every ? 10 : 0, Number(time) || 0)
    timers.set(id, { run, args, every: every ? time : 0 })
    host(OP.timer, id + ':' + time)
    return id
  }
  const stop = id => { if (timers.delete(id)) host(OP.clear, String(id)) }

  // Requests, with the rules of `needle` that the original uses
  const waiting = new Map()
  const query = (data, prefix) => {
    if (prefix && data == null) return prefix + '='
    if (Array.isArray(data)) return data.map(item => query(item, prefix ? prefix + '[]' : undefined)).join('&')
    if (data && typeof data === 'object') return Object.keys(data).map(key => query(data[key], prefix ? prefix + '[' + encodeURIComponent(key) + ']' : encodeURIComponent(key))).join('&')
    if (prefix) return prefix + '=' + encodeURIComponent(String(data))
    if (String(data).includes('=')) return String(data)
    throw new TypeError('Cannot build a querystring out of: ' + data)
  }
  const request = (url, options, callback) => {
    if (typeof options === 'function') { callback = options; options = {} }
    const { method = 'get', timeout, headers, body, form, formData } = options || {}
    const verb = String(method).toLowerCase()
    const head = { accept: '*/*' }
    for (const key of Object.keys(headers || {})) if (headers[key] != null) head[key.toLowerCase()] = headers[key]
    const data = body || form || formData
    const json = !form && !formData && head['content-type'] === 'application/json'
    let address = String(url)
    if (!address.includes('http')) address = address.replace(/^(\/\/)?/, 'http://')
    let bytes
    if (data) {
      if (view(data)) bytes = view(data)
      else if (verb === 'get' && !json) address = address.replace(/\?.*|$/, () => '?' + query(data))
      else bytes = encode(typeof data === 'string' ? data : json ? stringify(data) : query(data))
      if (bytes && bytes.length && !head['content-type']) head['content-type'] = 'application/x-www-form-urlencoded'
    }
    const id = ++last
    const limit = typeof timeout === 'number' && timeout > 0 ? Math.min(timeout, 60000) : 60000
    const timer = later(() => finish(new Error('request timeout')), limit)
    const finish = (error, response) => {
      if (!waiting.delete(id)) return
      stop(timer)
      if (error) host(OP.abort, String(id))
      try {
        if (typeof callback === 'function') callback(error, response, response ? response.body : null)
      } catch (failure) { emit('error', { message: message(failure) }) }
    }
    waiting.set(id, finish)
    const list = []
    for (const key of Object.keys(head)) for (const value of [].concat(head[key])) list.push([key, String(value)])
    host(OP.request, stringify({ id, url: address, method: verb, headers: list, timeout: limit }), bytes)
    return () => { if (waiting.delete(id)) { stop(timer); host(OP.abort, String(id)) } }
  }

  // Custom source API
  const events = { request: 'request', inited: 'inited', updateAlert: 'updateAlert' }
  const known = Object.keys(events)
  let handler = null
  let ready = false
  let alerted = false
  const lx = {
    EVENT_NAMES: events,
    version: '2.0.0',
    env: 'desktop',
    currentScriptInfo: about,
    request,
    send(name, data) {
      return new Promise((resolve, reject) => {
        if (!known.includes(name)) return reject(new Error('The event is not supported: ' + name))
        if (name === events.inited) {
          if (ready) return reject(new Error('Script is inited'))
          ready = true
          emit('inited', { data: data === undefined ? null : data })
          return resolve()
        }
        if (name === events.updateAlert) {
          if (alerted) return reject(new Error('The update alert can only be called once.'))
          alerted = true
          if (!data || typeof data !== 'object') return reject(new Error('parameter format error.'))
          if (!data.log || typeof data.log !== 'string') return reject(new Error('log is required.'))
          emit('update', { log: data.log.slice(0, 1024), url: /^https?:\/\/[^\s$.?#].[^\s]*$/.test(data.updateUrl) && data.updateUrl.length <= 1024 ? data.updateUrl : '' })
          return resolve()
        }
        reject(new Error('Unknown event name: ' + name))
      })
    },
    on(name, run) {
      if (name !== events.request) return Promise.reject(new Error('The event is not supported: ' + name))
      handler = run
      return Promise.resolve()
    },
    utils: {
      crypto: {
        aesEncrypt(data, mode, key, iv) {
          const hex = part => part == null || part === '' ? '' : decode(bytesOf(part), 'hex')
          return new Buffer(host(OP.aes, [String(mode).toLowerCase(), hex(key), hex(iv)].join(':'), bytesOf(data)))
        },
        rsaEncrypt(data, key) { return new Buffer(host(OP.rsa, String(key && key.key ? key.key : key), bytesOf(data))) },
        randomBytes(size) { return new Buffer(host(OP.random, String(size))) },
        md5(data) { return host(OP.md5, '', bytesOf(data)) },
      },
      buffer: {
        from: (...args) => Buffer.from(...args),
        bufToString: (data, format) => (typeof data === 'string' ? Buffer.from(data, 'binary') : Buffer.from(data)).toString(format),
      },
      zlib: {
        inflate: data => new Promise(resolve => { resolve(new Buffer(host(OP.inflate, '', bytesOf(data)))) }),
        deflate: data => new Promise(resolve => { resolve(new Buffer(host(OP.deflate, '', bytesOf(data)))) }),
      },
    },
  }

  // Plugins of the user get the player in place of a platform.
  const now = { track: null, playing: false, position: 0, volume: 0, line: null }
  const hearers = Object.create(null)
  const actions = new Map()
  const orders = new Map()
  const kept = about.store && typeof about.store === 'object' ? about.store : {}
  const safely = (run, ...args) => {
    const fail = error => { emit('error', { message: message(error) }) }
    try {
      const result = run(...args)
      if (result && typeof result.then === 'function') result.then(undefined, fail)
    } catch (error) { fail(error) }
  }
  const save = () => { emit('store', { data: kept }) }
  const works = run => { if (typeof run !== 'function') throw new TypeError('A function is required'); return run }
  const order = (kind, data) => {
    const key = ++last
    emit(kind, Object.assign({ key }, data))
    return new Promise((resolve, reject) => { orders.set(key, { resolve, reject }) })
  }
  // What it answers for others: every function has a name on the bus of the player.
  const offers = new Map()
  const provide = (name, run, when, about) => {
    const n = ++last
    offers.set(n, works(run))
    emit('offer', { n, name: String(name), when: when || {}, about: about ? String(about) : '' })
  }
  const answer = async ({ ask, n, args }) => {
    try {
      const value = await offers.get(n)(args, (changed = args) => order('usual', { of: ask, args: changed === null ? {} : changed }))
      emit('reply', value === undefined ? { of: ask, pass: true } : { of: ask, value })
    } catch (error) { emit('reply', { of: ask, error: message(error) }) }
  }
  // What it shows. Functions stay here, the player gets their numbers and calls them back.
  const hands = new Map()
  // Numbers from the last drawing still count: somebody may be pressing just now.
  const fresh = scope => { const before = hands.get(scope); hands.set(scope, [new Map(), before ? before[0] : new Map(), before ? before[2] : [], 0]) }
  // A video or a page inside speaks by itself, often while all is drawn again, and nobody can press once more: it keeps
  // its number from one drawing to the next.
  const hand = (scope, run, steady) => {
    const at = hands.get(scope), n = steady ? at[2][at[3]] = at[2][at[3]] || ++last : ++last
    if (steady) at[3]++
    at[0].set(n, run)
    return about.id + '#' + n
  }
  const pageId = id => { id = String(id); return id.includes('/') || id.startsWith('lx:') ? id : about.id + '/' + id }
  const text = value => value === undefined || value === null ? '' : String(value)
  // `$value` in a command stands for what the user chose.
  const filled = (part, value) => part === '$value' ? value : Array.isArray(part) ? part.map(p => filled(p, value)) : part && typeof part === 'object' ? Object.fromEntries(Object.entries(part).map(([k, v]) => [k, filled(v, value)])) : part
  const deed = (scope, from, read, steady) => {
    const act = {}, does = from.do
    if (typeof does === 'function') act.run = hand(scope, (value, about) => does(read ? read(value) : value, about), steady)
    else if (does) act.run = hand(scope, value => filled(typeof does === 'string' ? { cmd: does } : does, read ? read(value) : value), steady)
    if (from.page) { act.page = pageId(from.page); act.args = from.args || {} }
    if (from.url) act.url = String(from.url)
    return act
  }
  const CONTROLS = ['switch', 'choice', 'input', 'slider', 'color', 'button']
  const control = (scope, from) => {
    const kind = CONTROLS.find(name => from[name] !== undefined && from[name] !== null)
    if (!kind) return null
    const is = from[kind], out = { kind, icon: text(from.icon), unit: text(from.unit), hint: text(from.hint), off: !!from.off, value: from.value }
    let read
    if (kind === 'button') out.label = is === true ? text(from.name) : text(is)
    else if (kind === 'switch') out.value = !!is
    else if (kind === 'color') out.value = text(is)
    else if (kind === 'input') { out.value = text(is); out.number = typeof is === 'number' || !!from.number; if (out.number) read = Number }
    else if (kind === 'slider') { const [low, high, step] = is; Object.assign(out, { low, high, step: step || 1, value: Number(from.value ?? low) }); read = Number }
    else {
      const all = (Array.isArray(is) ? is : Object.entries(is)).map(o => Array.isArray(o) ? o : o && typeof o === 'object' ? [o.value, o.name] : [o, o])
      out.options = all.map(([value, name]) => [text(value), text(name ?? value)])
      out.value = text(from.value)
      read = value => { const found = all.find(o => text(o[0]) === String(value)); return found ? found[0] : value }
    }
    out.act = deed(scope, from, read)
    return out
  }
  const row = (scope, from) => {
    const out = { kind: 'row', name: text(from.name), note: text(from.note), icon: text(from.icon), cover: text(from.cover) }
    out.controls = (from.controls || [from]).map(c => control(scope, c)).filter(Boolean)
    if (!out.controls.length) out.act = deed(scope, from)
    return out
  }
  // Episodes with an address each, or several for the qualities. One without is asked for when its turn comes.
  const video = (scope, from) => {
    const is = Array.isArray(from.video) ? { items: from.video } : typeof from.video === 'string' ? { items: [{ url: from.video }] } : from.video
    const items = Array.from(is.items || []).slice(0, 2000).map(i => {
      const all = i.sources ? Array.isArray(i.sources) ? i.sources : Object.entries(i.sources).map(([name, url]) => ({ name, url })) : []
      return { title: text(i.title === undefined ? i.name : i.title), url: text(i.url), sources: all.filter(s => s && s.url).slice(0, 20).map(s => ({ name: text(s.name), url: text(s.url) })) }
    })
    const data = { id: text(is.id), items, index: Number(is.index) || 0, at: Number(is.at) || 0, auto: is.auto === undefined ? null : !!is.auto, paused: !!is.paused }
    return { kind: 'video', name: text(from.name), value: Number(from.height) || 0, data, act: deed(scope, from, null, true) }
  }
  const block = (scope, from) => {
    if (typeof from !== 'object') return { kind: 'text', name: String(from) }
    const has = name => from[name] !== undefined && from[name] !== null, list = (name, run) => Array.from(from[name] || []).filter(Boolean).slice(0, 1000).map(run)
    if (has('group')) return { kind: 'group', name: text(from.group), note: text(from.note), items: list('items', b => block(scope, b)) }
    if (has('title')) return { kind: 'title', name: text(from.title), note: text(from.note) }
    if (has('text')) return { kind: 'text', name: text(from.text) }
    if (has('buttons')) return { kind: 'buttons', controls: list('buttons', b => control(scope, b.button === undefined ? Object.assign({ button: true }, b) : b)) }
    if (has('songs')) return { kind: 'songs', name: text(from.name), songs: list('songs', s => s) }
    if (has('tiles')) return { kind: 'tiles', items: list('tiles', t => ({ kind: 'tile', name: text(t.name), note: text(t.note), icon: text(t.icon), cover: text(t.cover), act: deed(scope, t) })) }
    if (has('image')) return { kind: 'image', cover: text(from.image), name: text(from.name), act: deed(scope, from) }
    if (has('progress')) return { kind: 'progress', name: text(from.name), note: text(from.note), value: Number(from.progress) || 0 }
    if (has('video')) return video(scope, from)
    if (has('html')) return { kind: 'html', name: text(from.html), value: Number(from.height) || 0, data: from.data === undefined ? null : from.data, act: deed(scope, from, null, true) }
    if (from.rule) return { kind: 'rule' }
    return row(scope, from)
  }
  const added = [], changed = []
  let style = '', film = null, told = false, heeds = false
  // Everything goes at once when the plugin has done what it does now.
  const tellUi = () => {
    if (!heeds) { heeds = true; provide('press:' + about.id, press, {}, '') }
    if (told) return
    told = true
    Promise.resolve().then(() => {
      told = false
      fresh('ui')
      const where = item => ({ before: text(item.before), after: text(item.after) })
      try {
        const entries = added.map(({ at, item }) => Object.assign(block('ui', item), { at }, where(item)))
        const changes = changed.map(({ what, item }) => {
          const one = control('ui', item)
          return Object.assign({ what, hide: !!item.hide, name: item.name === undefined ? null : text(item.name), note: item.note === undefined ? null : text(item.note), controls: one ? [one] : [], act: one ? {} : deed('ui', item) }, where(item))
        })
        emit('ui', { entries, changes, style, player: film })
      } catch (error) { emit('error', { message: message(error) }) }
    })
  }
  const press = async ({ run, value, songs, list }) => {
    const n = Number(run)
    let does
    for (const [now, before] of hands.values()) does = does || now.get(n) || before.get(n)
    if (!does) throw new Error('这里刚刚变了，请再点一次')
    let said = await does(value, { songs: songs || [], song: (songs || [])[0] || null, list: list || null })
    if (said && typeof said === 'object' && said.cmd) said = await player.run(said)
    if (said && typeof said === 'object' && said.page) return { page: pageId(said.page), args: said.args || {} }
    return { text: typeof said === 'string' ? said : '' }
  }
  // Kept by a plugin that wants to change or take back what it did.
  const item = (list, made) => {
    list.push(made); tellUi()
    return {
      update(more) { Object.assign(made.item, more); tellUi() },
      remove() { const i = list.indexOf(made); if (i >= 0) { list.splice(i, 1); tellUi() } },
    }
  }
  const page = (made, parent, tabs, title) => {
    const id = about.id + '/' + made.id
    if (made.id === undefined || String(made.id).includes('/')) throw new Error('A page needs an id without /')
    const children = made.pages || []
    const beside = children.length ? children.map(p => [about.id + '/' + p.id, text(p.name || p.id)]) : tabs || []
    const show = typeof made.show === 'function' ? made.show : children.length && typeof children[0].show === 'function' ? children[0].show : null
    if (!show) throw new Error('A page needs a function show')
    tellUi()
    provide('page:' + id, async args => {
      const scope = id + stringify(args), made_of = await show(args || {})
      fresh(scope)
      if (hands.size > 40) hands.delete(Array.from(hands.keys()).find(k => k !== 'ui' && k !== scope))
      return { name: text(title || made.name || made.id), note: text(made.note), parent: parent || '', tabs: beside, every: Number(made.every) || 0, blocks: [].concat(made_of ?? []).flat().filter(b => b !== null && b !== undefined && b !== false && b !== '').map(b => block(scope, b)) }
    }, {}, text(made.name))
    for (const child of children) page(child, id, beside, made.name)
  }
  const PARTS = ['search', 'songlists', 'songlist', 'open', 'plaza', 'tags', 'chart', 'hot', 'tips', 'url', 'lyrics', 'cover', 'comments']
  const player = {
    version: '1.0.0',
    info: { id: about.id, name: about.name, version: about.version },
    now,
    on(name, run) {
      name = String(name)
      hearers[name] = (hearers[name] || []).concat(works(run))
      return () => { hearers[name] = hearers[name].filter(other => other !== run) }
    },
    run: cmd => order('run', { cmd: typeof cmd === 'string' ? { cmd } : cmd }),
    provide(name, run, options) { provide(name, run, options && options.when, options && options.about) },
    call: (name, args) => order('call', { name: String(name), args: args === undefined ? {} : args }),
    emit(name, data) { emit('say', { name: String(name), data: data === undefined ? null : data }) },
    command(name, run) { provide('command:' + name, run) },
    platform(about) {
      const { id, name, short, links, charts, sorts } = about
      for (const part of Object.keys(about)) if (typeof about[part] === 'function' && !PARTS.includes(part)) throw new Error('A platform has no function ' + part)
      emit('platform', { id: String(id), name: String(name || id), short: String(short || name || id), links: links || [], charts: charts || [], sorts: sorts || [] })
      for (const part of PARTS) if (typeof about[part] === 'function') provide(part, (args, usual) => about[part](args, usual), { source: String(id) })
    },
    mode({ id, name, next }) {
      const mode = about.id + '/' + id
      works(next)
      emit('mode', { id: mode, name: String(name || id) })
      provide('next', next, { mode })
    },
    // New places and other looks.
    page(made) {
      page(made)
      if (made.at !== false && made.at !== null) return item(added, { at: text(made.at || 'side'), item: { name: made.name || made.id, icon: made.icon, note: made.at && made.note, before: made.before, after: made.after, page: made.id } })
    },
    add: (at, made) => item(added, { at: String(at), item: Object.assign({}, made) }),
    change: (what, made) => item(changed, { what: String(what), item: Object.assign({}, made) }),
    // A program on this computer. The user has to allow it, and it must be in the manifest.
    program(name, args) {
      const n = ++last, runs = { line: [], output: [], error: [], exit: [] }
      programs.set(n, runs)
      emit('start', { n, name: String(name), args: (args || []).map(String) })
      const write = data => emit('write', { n, text: String(data) })
      return {
        write, send: value => write(stringify(value) + '\n'),
        on(what, run) { if (!runs[what]) throw new Error('A program has line, output, error and exit'); runs[what].push(works(run)) },
        stop() { programs.delete(n); emit('stop', { n }) },
      }
    },
    // Plays the songs in place of the engine of the player.
    engine(does) { engine = does; works(does.load); emit('engine', {}) },
    playing(report) { emit('playing', { report: Object.assign({ turn }, report) }) },
    style(css) { style = String(css || ''); tellUi() },
    // Draws the controls of videos in place of those of the player.
    videoPlayer(it) { film = it && it.html ? { html: String(it.html), height: Number(it.height) || 0 } : null; tellUi() },
    refresh(id) { emit('fresh', { page: id === undefined ? '' : pageId(id) }) },
    open(id, args) { emit('go', { page: pageId(id), args: args || {} }) },
    notice(text) { emit('notice', { text: String(text) }) },
    action(name, run) {
      if (typeof run !== 'function') throw new TypeError('A function is required')
      actions.set(String(name), run)
      emit('actions', { names: Array.from(actions.keys()) })
    },
    store: {
      get(key, other) { return Object.hasOwn(kept, key) ? parse(stringify(kept[key])) : other },
      set(key, value) { if (value === undefined) delete kept[key]; else kept[key] = parse(stringify(value)); save() },
      delete(key) { delete kept[key]; save() },
    },
    request,
    // The same with a promise.
    fetch: (url, options) => new Promise((resolve, reject) => { request(url, options, (error, response) => { error ? reject(error) : resolve(response) }) }),
    utils: lx.utils,
  }
  const programs = new Map()
  let engine = null, turn = 0
  // A URL and optional session bytes go directly to the local native host. Never stringify a
  // resolver result or let a provider's exception text reach the ordinary plugin diagnostics.
  if (about.inlineVideo) player.nativeVideo = resolve => {
    resolveVideo = works(resolve)
    emit('inline-register', {})
  }
  // Stop any outstanding branches, including losers of Promise.race and Promise.all.
  const releaseInline = task => {
    if (pendingVideo !== task) return
    pendingVideo = null
    try { awaitNothing(task.abort?.()) } catch {}
  }
  const resolveInline = async ({ session, ref, cancel, protected: encrypted }) => {
    const prev = pendingVideo
    if (cancel && prev?.session !== session) return
    if (prev) releaseInline(prev)
    if (cancel) return
    const task = pendingVideo = { session }
    try {
      const answer = await resolveVideo(ref, abort => {
        if (pendingVideo === task) task.abort = works(abort)
        else awaitNothing(works(abort)())
      }, { protected: encrypted })
      if (pendingVideo !== task) return
      const url = answer?.url, key = answer?.key == null ? undefined : view(answer.key)
      if (typeof url !== 'string' || url.length > 8192 || (encrypted ? !key?.length || key.length > 65536 : answer?.key != null)) throw new TypeError()
      host(OP.inlineSource, session + '\n' + url, key)
    } catch {
      if (pendingVideo === task) host(OP.inlineSource, session + '\n')
    } finally {
      releaseInline(task)
    }
  }
  const awaitNothing = value => { Promise.resolve(value).catch(() => {}) }
  const inform = ({ event, own, data, done, error, value, message: text, act, ask, n, args, program, from, line, exit, engine: order_, inline }) => {
    if (inline) { awaitNothing(resolveInline(inline)); return }
    if (program) {
      const runs = programs.get(program)
      if (!runs) return
      if (from) return runs[from].forEach(run => safely(run, line))
      programs.delete(program)
      runs.exit.forEach(run => safely(run, exit, error))
    } else if (order_) {
      const { op } = order_
      if (op === 'load') turn = order_.turn
      // It is about the song before.
      else if (order_.turn !== turn) return
      const failed = e => { console.log(message(e)); if (op === 'load') player.playing({ error: message(e) }) }
      // It would play on at the usual device without a word.
      if ((op === 'load' ? order_.device : op === 'device' && order_.value) && typeof engine.device !== 'function') player.playing({ deaf: true })
      if (typeof engine[op] === 'function') try {
        if (op === 'pause' && order_.quiet) {
          // Bind the acknowledgement to both the load and this particular pause.
          // An asynchronous playing() report by itself cannot confirm this handoff.
          const { turn: track, quiet } = order_
          let sent = false
          const confirm = () => {
            if (sent || track !== turn) return
            sent = true
            emit('playing', { report: { turn: track, quiet, paused: true } })
          }
          awaitNothing(Promise.resolve(engine.pause(true, confirm)).catch(failed))
        } else Promise.resolve(engine[op](op === 'load' ? order_ : order_.value)).catch(failed)
      } catch (e) { failed(e) }
    } else if (ask) answer({ ask, n, args })
    else if (event) {
      if (own) { /* Another plugin says something. */ }
      else if (event === 'state') Object.assign(now, data)
      else now[event] = data
      for (const run of hearers[event] || []) safely(run, data)
    } else if (done) {
      const order = orders.get(done)
      orders.delete(done)
      if (order) error ? order.reject(new Error(error)) : order.resolve(value === undefined ? text : value)
    } else if (actions.has(act)) safely(actions.get(act))
  }

  // Browser globals
  class TextEncoder {
    get encoding() { return 'utf-8' }
    encode(text = '') { return encode(text) }
  }
  class TextDecoder {
    constructor(label = 'utf-8') { this.encoding = String(label).toLowerCase() }
    decode(data) { return data === undefined ? '' : decode(bytesOf(data), 'label ' + this.encoding) }
  }
  class URLSearchParams {
    constructor(from = '') {
      this.list = []
      if (typeof from === 'string') {
        const read = text => { try { return decodeURIComponent(text.replace(/\+/g, ' ')) } catch { return text } }
        for (const part of from.replace(/^\?/, '').split('&')) {
          if (!part) continue
          const at = part.indexOf('=')
          this.list.push(at < 0 ? [read(part), ''] : [read(part.slice(0, at)), read(part.slice(at + 1))])
        }
      } else {
        const pairs = from && typeof from[Symbol.iterator] === 'function' ? Array.from(from) : Object.entries(from || {})
        this.list = pairs.map(([key, value]) => [String(key), String(value)])
      }
    }
    get(key) { const found = this.list.find(pair => pair[0] === key); return found ? found[1] : null }
    getAll(key) { return this.list.filter(pair => pair[0] === key).map(pair => pair[1]) }
    has(key) { return this.list.some(pair => pair[0] === key) }
    append(key, value) { this.list.push([String(key), String(value)]); this.changed() }
    delete(key) { this.list = this.list.filter(pair => pair[0] !== key); this.changed() }
    set(key, value) {
      const found = this.list.find(pair => pair[0] === key)
      if (!found) return this.append(key, value)
      found[1] = String(value)
      this.list = this.list.filter(pair => pair === found || pair[0] !== key)
      this.changed()
    }
    sort() { this.list.sort((a, b) => a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0); this.changed() }
    changed() {}
    forEach(run) { for (const [key, value] of this.list) run(value, key, this) }
    keys() { return this.list.map(pair => pair[0])[Symbol.iterator]() }
    values() { return this.list.map(pair => pair[1])[Symbol.iterator]() }
    entries() { return this.list.map(pair => pair.slice())[Symbol.iterator]() }
    [Symbol.iterator]() { return this.entries() }
    toString() {
      const write = text => encodeURIComponent(text).replace(/%20/g, '+').replace(/[!'()~]/g, c => '%' + c.charCodeAt(0).toString(16).toUpperCase())
      return this.list.map(([key, value]) => write(key) + '=' + write(value)).join('&')
    }
  }
  class URL {
    constructor(address, base) {
      let text = String(address).trim()
      if (!/^[a-z][a-z\d+.-]*:/i.test(text)) {
        if (base === undefined) throw new TypeError('Invalid URL: ' + text)
        const from = new URL(base)
        if (text.startsWith('//')) text = from.protocol + text
        else if (text.startsWith('/')) text = from.origin + text
        else if (text.startsWith('?')) text = from.origin + from.pathname + text
        else if (text.startsWith('#') || !text) text = from.origin + from.pathname + from.search + text
        else text = from.origin + from.pathname.replace(/[^/]*$/, '') + text
      }
      const parts = /^([a-z][a-z\d+.-]*:)(?:\/\/(?:([^/?#@]*)@)?([^/?#]*))?([^?#]*)(\?[^#]*)?(#.*)?$/i.exec(text)
      if (!parts || (/^https?:$/i.test(parts[1]) && !parts[3])) throw new TypeError('Invalid URL: ' + text)
      const [user = '', password = ''] = (parts[2] || '').split(':')
      this.protocol = parts[1].toLowerCase()
      this.username = user
      this.password = password
      const [, name, port = ''] = /^(\[[^\]]*\]|[^:]*)(?::(\d*))?$/.exec(parts[3] || '') || [null, parts[3] || '']
      this.hostname = name.toLowerCase()
      this.port = port === { 'http:': '80', 'https:': '443' }[this.protocol] ? '' : port
      const path = []
      for (const [i, part, all] of (parts[4] || '/').split('/').slice(1).map((part, i, all) => [i, part, all])) {
        if (part === '..') path.pop()
        if (part === '.' || part === '..') { if (i === all.length - 1) path.push('') } else path.push(part)
      }
      this.pathname = this.hostname ? '/' + path.map(part => encodeURI(part).replace(/%25/g, '%')).join('/') : parts[4]
      this.hash = parts[6] && parts[6] !== '#' ? parts[6] : ''
      this.query = parts[5] && parts[5] !== '?' ? encodeURI(parts[5]).replace(/%25/g, '%') : ''
      this.params = null
    }
    get host() { return this.hostname + (this.port ? ':' + this.port : '') }
    set host(value) { [this.hostname, this.port = ''] = String(value).split(':') }
    get origin() { return this.protocol + '//' + this.host }
    get search() { return this.query }
    set search(value) { value = String(value).replace(/^\?/, ''); this.query = value && '?' + value; this.params = null }
    get searchParams() {
      if (!this.params) {
        this.params = new URLSearchParams(this.query)
        this.params.changed = () => { const text = this.params.toString(); this.query = text && '?' + text }
      }
      return this.params
    }
    get href() {
      const user = this.username ? this.username + (this.password ? ':' + this.password : '') + '@' : ''
      return this.protocol + (this.hostname ? '//' + user + this.host : '') + this.pathname + this.query + this.hash
    }
    toString() { return this.href }
    toJSON() { return this.href }
  }
  const quiet = {}
  for (const name of ['log', 'info', 'warn', 'error', 'debug', 'trace', 'group', 'groupEnd', 'groupCollapsed', 'table', 'time', 'timeEnd', 'dir', 'assert', 'clear', 'count']) quiet[name] = () => {}
  if (about.plugin) {
    const show = item => {
      if (typeof item === 'string') return item
      if (item instanceof Error) return message(item)
      try { return stringify(item) ?? String(item) } catch { return String(item) }
    }
    for (const name of ['log', 'info', 'warn', 'error', 'debug']) quiet[name] = (...list) => { emit('log', { text: list.map(show).join(' ') }) }
  }
  const start = Date.now()
  const about_browser = { userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36', language: 'zh-CN', languages: ['zh-CN', 'zh'], platform: 'Win32', onLine: true }
  const globals = {
    lx: about.plugin ? player : lx,
    window: global,
    self: global,
    Buffer,
    TextEncoder,
    TextDecoder,
    URL,
    URLSearchParams,
    console: quiet,
    navigator: about_browser,
    performance: { now: () => Date.now() - start, timeOrigin: start },
    atob(text) {
      text = String(text).replace(/[\t\n\f\r ]/g, '').replace(/=+$/, '')
      if (/[^A-Za-z\d+/]/.test(text) || text.length % 4 === 1) throw new TypeError('The string to be decoded is not correctly encoded.')
      return decode(encode(text, 'base64'), 'latin1')
    },
    btoa(text) {
      text = String(text)
      if (/[^\0-\xff]/.test(text)) throw new TypeError('The string to be encoded contains characters outside of the Latin1 range.')
      return decode(encode(text, 'latin1'), 'base64')
    },
    setTimeout: (run, time, ...args) => later(run, time, args),
    setInterval: (run, time, ...args) => later(run, time, args, true),
    setImmediate: (run, ...args) => later(run, 0, args),
    clearTimeout: stop,
    clearInterval: stop,
    clearImmediate: stop,
    queueMicrotask: run => { Promise.resolve().then(run) },
    addEventListener() {},
    removeEventListener() {},
  }
  if (!global.crypto) {
    globals.crypto = {
      getRandomValues(target) { view(target).set(new Uint8Array(host(OP.random, String(target.byteLength)))); return target },
      randomUUID() {
        const bytes = new Uint8Array(host(OP.random, '16'))
        bytes[6] = bytes[6] & 15 | 64
        bytes[8] = bytes[8] & 63 | 128
        return decode(bytes, 'hex').replace(/^(.{8})(.{4})(.{4})(.{4})/, '$1-$2-$3-$4-')
      },
    }
  }
  for (const name of Object.keys(globals)) {
    if (name === 'performance' && global.performance) continue
    Object.defineProperty(global, name, { value: globals[name], writable: true, configurable: true, enumerable: false })
  }

  return (kind, text, bytes) => {
    if (kind === 'timer') {
      const id = Number(text)
      const timer = timers.get(id)
      if (!timer) return
      if (timer.every) host(OP.timer, id + ':' + timer.every)
      else timers.delete(id)
      try { timer.run.apply(global, timer.args || []) } catch (error) { emit('error', { message: message(error) }) }
    } else if (kind === 'response') {
      const info = parse(text)
      const finish = waiting.get(info.id)
      if (!finish) return
      if (info.error) return finish(new Error(info.error))
      const raw = new Buffer(bytes)
      let body = raw.toString()
      try { body = parse(body) } catch {}
      finish(null, { statusCode: info.status, statusMessage: info.reason, headers: info.headers, bytes: raw.length, raw, body })
    } else if (kind === 'ask') {
      if (about.plugin) return inform(parse(text))
      const { key, source, action, info } = parse(text)
      const answer = data => { emit('answer', Object.assign({ key }, data)) }
      if (typeof handler !== 'function') return answer({ error: 'Request event is not defined' })
      try {
        Promise.resolve(handler.call(lx, { source, action, info })).then(value => { answer({ value: value === undefined ? null : value }) }).catch(error => { answer({ error: message(error) }) })
      } catch (error) { answer({ error: message(error) }) }
    }
  }
})
