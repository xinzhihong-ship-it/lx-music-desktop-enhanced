// Makes the Android package: node apps/lx-mobile/android/build.mjs [--debug] [--abi arm64-v8a,armeabi-v7a] [--libs folder] [--out file.apk]
// Needs a JDK (JAVA_HOME), the Android SDK (ANDROID_HOME: build-tools and a platform of 34 or newer) and, unless --libs
// names a folder with <abi>/liblxmobile.so in it, the NDK (ANDROID_NDK_HOME) and the Rust targets.
// Signs with LX_KEYSTORE (PKCS12, password in the file LX_KEYSTORE_PASS), else with a key made for this computer.
// Without Gradle: the app has no other libraries, so four tools do it.
import { execFileSync } from 'node:child_process'
import { copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { randomBytes } from 'node:crypto'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url)), root = join(here, '../../..')
const args = process.argv.slice(2), given = name => { const i = args.indexOf(name); return i < 0 ? '' : args[i + 1] }
const need = name => process.env[name] || (console.error(`${name} is not set`), process.exit(1))
const exe = process.platform === 'win32' ? '.exe' : '', bat = process.platform === 'win32' ? '.bat' : ''
const newest = folder => join(folder, readdirSync(folder).sort((a, b) => a.localeCompare(b, 'en', { numeric: true })).at(-1))
const sdk = need('ANDROID_HOME'), tools = newest(join(sdk, 'build-tools')), platform = join(newest(join(sdk, 'platforms')), 'android.jar')
const java = join(need('JAVA_HOME'), 'bin'), jar = name => join(tools, 'lib', name)
const run = (program, list, options = {}) => execFileSync(program, list, { stdio: ['ignore', 'inherit', 'inherit'], ...options })
const files = (folder, end) => readdirSync(folder, { recursive: true, withFileTypes: true }).filter(f => f.isFile() && f.name.endsWith(end)).map(f => join(f.parentPath, f.name))

const debug = args.includes('--debug'), version = readFileSync(join(here, '../Cargo.toml'), 'utf8').match(/^version\s*=\s*"(\d+)\.(\d+)\.(\d+)"/m)
  || readFileSync(join(root, 'Cargo.toml'), 'utf8').match(/^version\s*=\s*"(\d+)\.(\d+)\.(\d+)"/m)
const build = Number(process.env.LX_BUILD || 1), name = version.slice(1).join('.')
// Grows with every release: 0.1.0 build 7 is 100007.
const code = version.slice(1).reduce((n, part) => n * 100 + Number(part), 0) * 1000 + build
const ABIS = { 'arm64-v8a': ['aarch64-linux-android', 'aarch64-linux-android'], 'armeabi-v7a': ['armv7-linux-androideabi', 'armv7a-linux-androideabi'], x86_64: ['x86_64-linux-android', 'x86_64-linux-android'] }
const abis = (given('--abi') || 'arm64-v8a,armeabi-v7a').split(',')
const work = join(root, 'target/android'), out = resolve(given('--out') || join(work, `LX-Music-${name}-android.apk`))
// On a network drive a folder that was just removed cannot be made again at once: LX_STAGE is a place on this computer.
const STAGE = process.env.LX_STAGE || join(work, 'stage')
rmSync(STAGE, { recursive: true, force: true })
const stage = STAGE, classes = join(stage, 'classes'), pack = join(stage, 'pack')
for (const folder of [classes, pack, dirname(out)]) mkdirSync(folder, { recursive: true })

for (const abi of abis) {
  const to = join(pack, 'lib', abi, 'liblxmobile.so'), [target, clang] = ABIS[abi]
  mkdirSync(dirname(to), { recursive: true })
  if (given('--mpv-libs')) copyFileSync(join(given('--mpv-libs'), abi, 'libmpv.so'), join(dirname(to), 'libmpv.so'))
  if (given('--libs')) { copyFileSync(join(given('--libs'), abi, 'liblxmobile.so'), to); continue }
  const host = { win32: 'windows-x86_64', darwin: 'darwin-x86_64', linux: 'linux-x86_64' }[process.platform], bin = join(need('ANDROID_NDK_HOME'), 'toolchains/llvm/prebuilt', host, 'bin')
  const compiler = join(bin, `${clang}26-clang`) + (exe && '.cmd'), low = target.replaceAll('-', '_')
  run('cargo', ['rustc', '--locked', '-p', 'lx-mobile', '--crate-type', 'cdylib', '--target', target, ...(debug ? [] : ['--release']),
    // The table of addresses to adjust, packed: over 1 MB less. Android reads it since 6, we start at 8.
    '--', '-C', 'link-arg=-Wl,--pack-dyn-relocs=android'], { cwd: root, env: { ...process.env,
    [`CC_${low}`]: compiler, [`CXX_${low}`]: compiler.replace(/clang(\.cmd)?$/, 'clang++$1'), [`AR_${low}`]: join(bin, 'llvm-ar' + exe), [`CARGO_TARGET_${low.toUpperCase()}_LINKER`]: compiler } })
  copyFileSync(join(process.env.CARGO_TARGET_DIR || join(root, 'target'), target, debug ? 'debug' : 'release', 'liblxmobile.so'), to)
}

const aapt = join(tools, 'aapt2' + exe), base = join(stage, 'base.apk')
run(aapt, ['compile', '--dir', join(here, 'res'), '-o', join(stage, 'res.zip')])
run(aapt, ['link', '-I', platform, '--manifest', join(here, 'AndroidManifest.xml'), '--java', join(stage, 'java'), '--min-sdk-version', '26', '--target-sdk-version', '34',
  '--version-code', String(code), '--version-name', name + (build > 1 ? `-${build}` : ''), ...(debug ? ['--debug-mode'] : []), '-o', base, join(stage, 'res.zip')])
const list = join(stage, 'sources.txt'), quote = f => `"${f.replaceAll('\\', '/')}"`
writeFileSync(list, [...files(join(here, 'java'), '.java'), ...files(join(stage, 'java'), '.java')].map(quote).join('\n'))
run(join(java, 'javac' + exe), ['-encoding', 'UTF-8', '-Xlint:all,-options,-deprecation,-classfile', '-Werror', '-source', '17', '-target', '17', '-cp', platform, '-d', classes, '@' + list])
writeFileSync(list, files(classes, '.class').join('\n'))
run(join(java, 'java' + exe), ['-cp', jar('d8.jar'), 'com.android.tools.r8.D8', debug ? '--debug' : '--release', '--min-api', '26', '--lib', platform, '--output', pack, '@' + list])
// Libraries stay as they are inside the package, so the phone maps them into memory without a copy.
cpSync(base, join(stage, 'all.apk'))
const inside = files(pack, '').map(f => relative(pack, f).replaceAll('\\', '/'))
run(join(java, 'jar' + exe), ['--update', '--no-manifest', '--file', join(stage, 'all.apk'), '-0', ...inside.flatMap(f => ['-C', pack, f])])
run(join(tools, 'zipalign' + exe), ['-f', '-P', '16', '4', join(stage, 'all.apk'), join(stage, 'aligned.apk')])

let key = process.env.LX_KEYSTORE, pass = process.env.LX_KEYSTORE_PASS
if (!key) {
  key = join(work, 'own.p12'); pass = key + '.pass'
  if (!existsSync(key)) {
    writeFileSync(pass, randomBytes(24).toString('hex'), { mode: 0o600 })
    run(join(java, 'keytool' + exe), ['-genkeypair', '-keystore', key, '-storetype', 'PKCS12', '-storepass:file', pass, '-alias', 'lx', '-keyalg', 'RSA', '-keysize', '3072', '-validity', '12000', '-dname', 'CN=LX Music'])
  }
}
run(join(java, 'java' + exe), ['-jar', jar('apksigner.jar'), 'sign', '--ks', key, '--ks-pass', 'file:' + pass, '--out', out, join(stage, 'aligned.apk')])
run(join(java, 'java' + exe), ['-jar', jar('apksigner.jar'), 'verify', '--min-sdk-version', '26', out])
console.log(`${out}  ${(statSync(out).size / 1048576).toFixed(1)} MB, version ${name} (${code}), ${abis.join(' and ')}`)
