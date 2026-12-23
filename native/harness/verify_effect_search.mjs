// The search among VST3 plugins on the page finds the same as the one in the window.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
const read = path => readFile(new URL(path, import.meta.url), 'utf8')
const assets = 'crates/lx-contract/assets/'
const fuzzy = new Function('EFFECT_KINDS', await read('crates/lx-shell-web/src/fuzzy.js') + '\nreturn fuzzy')(await read(assets + 'effect-kinds.tsv'))
const cases = (await read(assets + 'fuzzy-cases.tsv')).trim().split('\n').map(l => l.split('\t'))
for (const [wanted, name, maker, kind, yes] of cases) assert.equal(fuzzy(wanted, name, maker, kind) < Infinity, yes === 'y', `${wanted} in ${name}`)
assert.ok(fuzzy('echo', 'Echo') < fuzzy('echo', 'Tape Echo') && fuzzy('echo', 'Tape Echo') < fuzzy('echo', 'Delay', 'Echo Labs'))
console.log(`${cases.length} searches`)
