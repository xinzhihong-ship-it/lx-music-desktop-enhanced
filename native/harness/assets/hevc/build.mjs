// npm ci --ignore-scripts && node build.mjs
import { build } from 'esbuild'
import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { join } from 'node:path'
const cwd = fileURLToPath(new URL('.', import.meta.url))
const wasm = join(cwd, 'node_modules/@hevcjs/core/dist/wasm/hevc-decode')
const read = path => readFileSync(path, 'utf8')
for (const name of ['worker','ios-worker']) {
  const result = await build({
    absWorkingDir: cwd, entryPoints:[name+'.js'],
    // Reuse the pinned demuxer's timestamp and Annex B helpers without
    // modifying node_modules. Missing helpers must fail the build.
    plugins: name==='ios-worker' ? [{name:'hevc-frames',setup(b){
      b.onLoad({filter:/[\\/]core[\\/]dist[\\/]index\.js$/},({path})=>({
        contents: read(path)+'\nexport {extractTfdt,toAnnexB,extractParameterSetsFromInit}'
      }))
    }}] : [], bundle:true, write:false,
    format:'iife', minify:true, platform:'browser', target:'es2020',
    alias: { '@hevcjs/core/dist/wasm/hevc-decode.wasm': wasm + '.wasm' },
    loader:{'.wasm':'binary'}, legalComments:'none',
    banner:{js:'/*! @hevcjs/core MIT, mp4box BSD-3-Clause. See licenses in assets/hevc. */\n' +
      'const lxDecoderFactory=(()=>{' + read(wasm + '.js') + '\nreturn HEVCDecoderModule})();'}
  })
  writeFileSync(join(cwd,name+'.min.js'),result.outputFiles[0].contents)
}
