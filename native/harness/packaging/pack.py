"""Puts programs that are compiled into the packages people download.
  python pack.py windows <lx-harness.exe> <lx-vst3-host.exe> <out folder>
  python pack.py mac     <lx-harness> <lx-vst3-host> <out folder>      on a Mac: it signs
  python pack.py ios     <LX Music.app> <out folder>"""
import pathlib, re, shutil, subprocess, sys, tarfile, tempfile, time, zipfile

sys.stdout.reconfigure(encoding='utf-8')
here = pathlib.Path(__file__).resolve().parent
harness = here.parent
version = re.search(r'^version = "([^"]+)"', (harness / 'Cargo.toml').read_text('utf-8'), re.M)[1]


def text(path, end='\n', mark=False):
    """A text as the system it is for expects it, whatever git made of its line ends."""
    return (b'\xef\xbb\xbf' if mark else b'') + path.read_text('utf-8-sig').replace('\r\n', '\n').replace('\n', end).encode()


licences = [('LICENSE.txt', text(harness.parents[1] / 'LICENSE')), ('THIRD-PARTY-LICENSES.txt', text(here / 'THIRD-PARTY-LICENSES.txt'))]


def zipped(out, files):
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name, data, mode in files:
            i = zipfile.ZipInfo(name, time.gmtime()[:6])
            i.compress_type, i.external_attr = zipfile.ZIP_DEFLATED, (0o100000 | mode) << 16
            z.writestr(i, data)
    with zipfile.ZipFile(out) as z:
        assert z.testzip() is None
        print(out, *[f'\n  {i.filename} {i.file_size}' for i in z.infolist()])


def tarred(out, folder):
    def plain(i):
        i.uid = i.gid = 0
        i.uname = i.gname = ''
        return i
    with tarfile.open(out, 'w:gz', compresslevel=9) as t:
        t.add(folder, folder.name, filter=plain)
    with tarfile.open(out) as t:
        print(out, *[f'\n  {i.mode:o} {i.name} {i.size}' for i in t])


def put(path, data, mode=0o644):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    path.chmod(mode)


def sign(path, *more):
    subprocess.run(['codesign', '--force', '-s', '-', *more, str(path)], check=True)


kind, *given = sys.argv[1:]
out = pathlib.Path(given.pop())
out.mkdir(parents=True, exist_ok=True)
if kind == 'windows':
    exe, vst3 = (pathlib.Path(p).read_bytes() for p in given)
    top = 'LX Music 原生版/'
    zipped(out / f'LX-Music-native-{version}-windows-x64.zip', [
        (top + 'lx-harness.exe', exe, 0o755), (top + 'bin/lx-vst3-host.exe', vst3, 0o755), (top + '使用说明.txt', text(here / 'windows.txt', '\r\n', True), 0o644),
        *[(top + name, data, 0o644) for name, data in licences]])
elif kind == 'mac':
    exe, vst3 = (pathlib.Path(p).read_bytes() for p in given)
    with tempfile.TemporaryDirectory() as work:
        app, server = pathlib.Path(work, 'LX Music.app'), pathlib.Path(work, 'LX Music')
        inside = app / 'Contents'
        put(inside / 'Info.plist', text(harness / 'apps/lx-harness/Info.plist'))
        put(inside / 'PkgInfo', b'APPL????')
        put(inside / 'Resources/app.icns', (harness / 'assets/icons/app.icns').read_bytes())
        put(inside / 'MacOS/lx-harness', exe, 0o755)
        put(inside / 'MacOS/lx-vst3-host', vst3, 0o755)
        for name, data in licences:
            put(inside / 'Resources' / name, data)
            put(server / name, data)
        # A fixed identity: else macOS asks for the microphone again after every update.
        sign(inside / 'MacOS/lx-vst3-host')
        sign(app, '-r=designated => identifier "lx.music.native"')
        subprocess.run(['codesign', '--verify', '--deep', '--strict', '--verbose=2', str(app)], check=True)
        put(server / 'lx-harness', exe, 0o755)
        put(server / 'bin/lx-vst3-host', vst3, 0o755)
        sign(server / 'bin/lx-vst3-host')
        sign(server / 'lx-harness')
        put(server / '使用说明.txt', text(here / 'server.txt'))
        put(server / '启动 LX Music.command', text(here / 'start.command'), 0o755)
        tarred(out / f'LX-Music-native-{version}-macos-arm64.app.tar.gz', app)
        tarred(out / f'LX-Music-native-{version}-macos-arm64-server.tar.gz', server)
elif kind == 'ios':
    app = pathlib.Path(given[0])
    files = [f for f in sorted(app.rglob('*')) if f.is_file() and '_CodeSignature' not in f.parts]
    zipped(out / f'LX-Music-{version}-ios-unsigned.ipa', [(f'Payload/{app.name}/{f.relative_to(app).as_posix()}', f.read_bytes(), 0o755 if f.name == app.stem else 0o644) for f in files])
else:
    sys.exit(__doc__)
