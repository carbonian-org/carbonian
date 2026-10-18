#!/usr/bin/env python3
"""iso-test: boot a Carbonian live ISO in QEMU across firmwares, virtual GPUs and screen sizes, log
in, and keep pictures of the login screen and the session, with a report (index.html).

  tools/iso-test.py carbonian-live-amd64.iso [--out DIR] [--only NAME ...] [--list]

Two kinds of case:
  boot-*   the whole path through the bootloader: SeaBIOS, UEFI (OVMF), UEFI with Secure Boot and
           Microsoft's keys enrolled, as a notebook comes from the factory
  res-*    the kernel and initrd taken from the ISO and booted directly with video=WxH, so screen
           sizes and GPUs vary without touching the bootloader

Needs qemu-system-x86_64, OVMF (ovmf package), xorriso and KVM. Python's standard library only.
"""
import argparse, json, os, re, shutil, socket, struct, subprocess, sys, tempfile, time, zlib

OVMF = '/usr/share/OVMF'
CASES = [
    # name,               firmware,  gpu,                    size,         kernel boot?
    ('boot-bios',          'bios',    '-vga std',             None,         False),
    ('boot-uefi',          'uefi',    '-vga virtio',          None,         False),
    ('boot-uefi-secure',   'secure',  '-vga virtio',          None,         False),
    ('res-800x600-bochs',  'bios',    '-vga std',             '800x600',    True),
    ('res-1366x768',       'bios',    '-vga virtio',          '1366x768',   True),
    ('res-1920x1080',      'bios',    '-vga virtio',          '1920x1080',  True),
    ('res-2560x1440',      'bios',    '-vga virtio',          '2560x1440',  True),
    ('res-1920x1080-qxl',  'bios',    '-vga qxl',             '1920x1080',  True),
]
USER, PASSWORD = 'carbonian', 'live'


# ---- pictures: QEMU's screendump writes PPM; PNG by hand (zlib), and a few numbers about it ----

def read_ppm(path):
    with open(path, 'rb') as f:
        data = f.read()
    m = re.match(rb'P6\s+(\d+)\s+(\d+)\s+(\d+)\s', data)
    w, h = int(m.group(1)), int(m.group(2))
    return w, h, data[m.end():m.end() + w * h * 3]


def write_png(path, w, h, rgb):
    raw = b''.join(b'\x00' + rgb[y * w * 3:(y + 1) * w * 3] for y in range(h))
    def chunk(t, d):
        c = struct.pack('>I', len(d)) + t + d
        return c + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)
    with open(path, 'wb') as f:
        f.write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0))
                + chunk(b'IDAT', zlib.compress(raw, 6)) + chunk(b'IEND', b''))


def stats(w, h, rgb):
    """share of bright pixels (text) and a coarse fingerprint, sampled"""
    step = max(1, (w * h) // 40000)
    n = bright = 0
    fp = []
    for i in range(0, w * h, step):
        r, g, b = rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2]
        n += 1
        if r + g + b > 300:
            bright += 1
        if i % (step * 97) == 0:
            fp.append((r + g + b) // 48)
    return bright / max(n, 1), tuple(fp)


# ---- QMP ----

class QMP:
    def __init__(self, path):
        for _ in range(100):
            try:
                self.s = socket.socket(socket.AF_UNIX)
                self.s.connect(path)
                break
            except OSError:
                time.sleep(0.1)
        self.f = self.s.makefile('rwb')
        self.f.readline()
        self.cmd('qmp_capabilities')

    def cmd(self, name, **args):
        self.f.write(json.dumps({'execute': name, 'arguments': args}).encode() + b'\n')
        self.f.flush()
        while True:
            r = json.loads(self.f.readline())
            if 'return' in r or 'error' in r:
                return r

    def hmp(self, line):
        return self.cmd('human-monitor-command', **{'command-line': line})

    def type(self, text):
        keys = {' ': 'spc', '\n': 'ret', '-': 'minus', '.': 'dot', '/': 'slash'}
        for ch in text:
            self.hmp('sendkey ' + keys.get(ch, ch))
            time.sleep(0.06)


# ---- one case ----

def extract_kernel(iso, work):
    lst = subprocess.run(['xorriso', '-indev', iso, '-find', '/live', '-name', 'vmlinuz*', '--'],
                         capture_output=True, text=True).stdout
    vm = sorted(re.findall(r"'(/live/vmlinuz[^']*)'", lst))[-1]
    ini = vm.replace('vmlinuz', 'initrd.img')
    for src in (vm, ini):
        subprocess.run(['xorriso', '-osirrox', 'on', '-indev', iso, '-extract', src,
                        os.path.join(work, os.path.basename(src))], capture_output=True, check=True)
    cfg = subprocess.run(['xorriso', '-osirrox', 'on', '-indev', iso, '-extract', '/boot/grub/grub.cfg',
                          os.path.join(work, 'grub.cfg')], capture_output=True)
    append = 'boot=live components quiet loglevel=3'
    try:
        t = open(os.path.join(work, 'grub.cfg')).read()
        m = re.search(r'linux\s+\S*vmlinuz\S*\s+(.*)', t)
        if m:
            append = m.group(1).split(' findiso')[0].strip()
    except OSError:
        pass
    return os.path.join(work, os.path.basename(vm)), os.path.join(work, os.path.basename(ini)), append


def run_case(case, iso, out, work, kernel):
    name, fw, gpu, size, direct = case
    sock = os.path.join(work, name + '.qmp')
    cmd = ['qemu-system-x86_64', '-enable-kvm', '-cpu', 'host', '-smp', '4', '-m', '3072',
           '-display', 'none', '-qmp', 'unix:' + sock + ',server=on,wait=off',
           '-cdrom', iso, '-nic', 'user,model=virtio-net-pci'] + gpu.split()
    if fw in ('uefi', 'secure'):
        code = 'OVMF_CODE_4M.secboot.fd' if fw == 'secure' else 'OVMF_CODE_4M.fd'
        vars_src = 'OVMF_VARS_4M.ms.fd' if fw == 'secure' else 'OVMF_VARS_4M.fd'
        vars_copy = os.path.join(work, name + '-vars.fd')
        shutil.copy(os.path.join(OVMF, vars_src), vars_copy)
        cmd += ['-machine', 'q35,smm=on' if fw == 'secure' else 'q35',
                '-drive', f'if=pflash,format=raw,unit=0,readonly=on,file={OVMF}/{code}',
                '-drive', f'if=pflash,format=raw,unit=1,file={vars_copy}']
        if fw == 'secure':
            cmd += ['-global', 'driver=cfi.pflash01,property=secure,value=on']
    if direct:
        vm, ini, append = kernel
        cmd += ['-kernel', vm, '-initrd', ini, '-append', f'{append} video=Virtual-1:{size} video={size}']
    log = open(os.path.join(out, name + '.log'), 'w')
    q = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT)
    res = {'name': name, 'firmware': fw, 'gpu': gpu.split()[-1], 'size': size or 'default', 'login_s': None,
           'greeter': None, 'session': None, 'size_seen': None, 'note': ''}
    try:
        qmp = QMP(sock)
        t0 = time.time()
        shot = os.path.join(work, name + '.ppm')

        def grab(tag):
            qmp.cmd('screendump', filename=shot)
            time.sleep(0.3)
            w, h, rgb = read_ppm(shot)
            if tag:
                write_png(os.path.join(out, f'{name}-{tag}.png'), w, h, rgb)
            return w, h, rgb

        # the login screen: text on the screen, the same picture twice in a row
        prev, ready = None, False
        while time.time() - t0 < 150:
            time.sleep(3)
            try:
                w, h, rgb = grab(None)
            except Exception:
                continue
            frac, fp = stats(w, h, rgb)
            # the firmware and the bootloader show text in VGA text mode (720x400, 640x480): the login
            # screen is the graphics mode, past the first seconds
            graphic = w * h > 720 * 480 and time.time() - t0 > 12
            if graphic and frac > 0.004 and fp == prev:
                ready = True
                break
            prev = fp
        res['login_s'] = round(time.time() - t0) if ready else None
        w, h, rgb = grab('greeter')
        res['greeter'] = f'{name}-greeter.png'
        res['size_seen'] = f'{w}x{h}'
        if not ready:
            res['note'] = 'no login screen within 150 s'
            return res
        time.sleep(4)
        qmp.type(USER + '\n')
        time.sleep(2.5)
        qmp.type(PASSWORD + '\n')
        time.sleep(22)
        w, h, rgb2 = grab('session')
        res['session'] = f'{name}-session.png'
        # the session differs from the login screen and has its status line at the bottom
        bottom = rgb2[(h - max(4, h // 30)) * w * 3:]
        bfrac, _ = stats(w, max(4, h // 30), bottom)
        res['note'] = 'session up' if bfrac > 0.002 and stats(w, h, rgb2)[1] != stats(w, h, rgb)[1] else 'no session seen'
    except Exception as e:
        res['note'] = f'error: {e}'
    finally:
        try:
            q.terminate()
            q.wait(10)
        except Exception:
            q.kill()
    return res


def report(out, results, iso):
    rows = []
    for r in results:
        ok = r['note'] == 'session up'
        imgs = ''.join(f'<a href="{p}"><img src="{p}"></a>' for p in (r['greeter'], r['session']) if p)
        rows.append(f"<tr class=\"{'ok' if ok else 'bad'}\"><td><b>{r['name']}</b><br>{r['firmware']} · {r['gpu']}"
                    f"<br>asked {r['size']}, got {r['size_seen']}<br>login screen at {r['login_s']} s<br>"
                    f"<b>{r['note']}</b></td><td>{imgs}</td></tr>")
    html = ('<!doctype html><meta charset="utf-8"><title>Carbonian ISO test</title><style>'
            'body{background:#121511;color:#c9d0c8;font:14px system-ui;margin:20px}'
            'img{width:420px;margin:0 8px 8px 0;border:1px solid #3a4338}td{vertical-align:top;padding:8px}'
            'tr.ok b{color:#9cc48a}tr.bad b{color:#e0626e}</style>'
            f'<h1>Carbonian ISO test</h1><p>{os.path.basename(iso)} · {time.strftime("%Y-%m-%d %H:%M")}</p>'
            '<table>' + ''.join(rows) + '</table>')
    open(os.path.join(out, 'index.html'), 'w').write(html)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('iso')
    ap.add_argument('--out', default='iso-test')
    ap.add_argument('--only', nargs='*')
    ap.add_argument('--list', action='store_true')
    a = ap.parse_args()
    if a.list:
        for c in CASES:
            print(c[0])
        return
    os.makedirs(a.out, exist_ok=True)
    work = tempfile.mkdtemp(prefix='iso-test.')
    cases = [c for c in CASES if not a.only or c[0] in a.only]
    kernel = extract_kernel(a.iso, work) if any(c[4] for c in cases) else None
    results = []
    for c in cases:
        r = run_case(c, a.iso, a.out, work, kernel)
        print(f"{r['name']:<20} {r['size_seen'] or '-':<10} login {str(r['login_s']) + ' s' if r['login_s'] else '-':<6} {r['note']}", flush=True)
        results.append(r)
        report(a.out, results, a.iso)
    shutil.rmtree(work, ignore_errors=True)
    bad = [r for r in results if r['note'] != 'session up']
    print(f"{len(results) - len(bad)}/{len(results)} reached the session; report: {os.path.join(a.out, 'index.html')}")
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
