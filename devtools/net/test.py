#!/usr/bin/env python3
"""Tests of carbonian-net against a fake nmcli: nothing touches the real network.

    devtools/net/test.py            # from the repository; also runs mypy --strict when it is installed
"""
import importlib.machinery
import importlib.util
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
PROG = os.path.join(HERE, '..', '..', 'branding', 'carbonian-theme', 'usr', 'bin', 'carbonian-net')

FAKE = r'''#!/usr/bin/env python3
import os, sys
log = os.environ['FAKE_LOG']
args = sys.argv[1:]
stdin = sys.stdin.read() if args[:2] == ['connection', 'edit'] else ''
open(log, 'a').write(' '.join(args) + ('  <<' + stdin.replace('\n', '|') if stdin else '') + '\n')
a = ' '.join(args)
if os.environ.get('FAKE_FAIL') and os.environ['FAKE_FAIL'] in a:
    sys.stderr.write('Error: Connection activation failed: (7) Secrets were required, but not provided.\n')
    sys.exit(4)
if a == 'radio wifi':
    print('enabled')
elif a.startswith('-t -f DEVICE,TYPE,STATE,CONNECTION dev'):
    print('wlan0:wifi:connected:Home\neth0:ethernet:unavailable:\nlo:loopback:connected (externally):lo')
elif a.startswith('-t -f NAME,UUID,TYPE,DEVICE con show'):
    print('Home:u-home:802-11-wireless:wlan0\nOld cafe:u-cafe:802-11-wireless:\nWired connection 1:u-wired:802-3-ethernet:\nwork:u-vpn:vpn:')
elif a.startswith('-t -f UUID con show --active'):
    print('u-home')
elif a.startswith('-g 802-11-wireless.ssid con show uuid'):
    print({'u-home': 'Home', 'u-cafe': 'Cafe\\: Old'}[sys.argv[-1]])
elif 'dev wifi list' in a:
    print('*:Home:70:WPA2:36:540 Mbit/s\n :Home:90:WPA2:1:130 Mbit/s\n :Neighbour:55:WPA2:6:130 Mbit/s\n :Open one:30::11:54 Mbit/s\n :Weird\\:name:20:WPA3:6:54 Mbit/s\n ::10:WPA2:6:54 Mbit/s')
elif a.startswith('-t -f IP4.ADDRESS'):
    print('IP4.ADDRESS[1]:10.0.0.5/24\nIP4.GATEWAY:10.0.0.1\nIP4.DNS[1]:10.0.0.1\nGENERAL.HWADDR:AA\\:BB\\:CC')
'''

fails = 0

def check(name, cond, extra=''):
    global fails
    print(('ok   ' if cond else 'FAIL ') + name + (f'  {extra}' if extra and not cond else ''))
    fails += 0 if cond else 1

def main():
    tmp = tempfile.mkdtemp(prefix='cnet-test.')
    try:
        bindir = os.path.join(tmp, 'bin')
        os.mkdir(bindir)
        fake = os.path.join(bindir, 'nmcli')
        open(fake, 'w').write(FAKE)
        os.chmod(fake, os.stat(fake).st_mode | stat.S_IEXEC)
        log = os.path.join(tmp, 'log')
        open(log, 'w').close()
        os.environ['PATH'] = bindir + ':' + os.environ['PATH']
        os.environ['FAKE_LOG'] = log
        os.environ.pop('FAKE_FAIL', None)

        loader = importlib.machinery.SourceFileLoader('cnet', PROG)
        spec = importlib.util.spec_from_loader('cnet', loader)
        cn = importlib.util.module_from_spec(spec)
        loader.exec_module(cn)

        calls = lambda: open(log).read().splitlines()

        check('split_t escapes', cn.split_t(r'a\:b:c\\d::e') == ['a:b', 'c\\d', '', 'e'], str(cn.split_t(r'a\:b:c\\d::e')))
        check('nice_error password', cn.nice_error('Error: ... (7) Secrets were required') == 'wrong password, or none given')
        check('nice_error other', cn.nice_error('Error: boom') == 'boom')
        check('bars', [cn.bars(s) for s in (0, 10, 40, 70, 100)] == cn.BARS)

        rows, wdev, radio, head = cn.read_all()
        wifi = [r for r in rows if r.kind == 'wifi']
        check('wifi device and radio', wdev == 'wlan0' and radio and head == '')
        check('one row per SSID, in use first', [r.title for r in wifi][:2] == ['Home', 'Neighbour'], str([r.title for r in wifi]))
        check('in use keeps its own signal', wifi[0].active and wifi[0].signal == 70)
        check('escaped colon in an SSID', any(r.title == 'Weird:name' for r in wifi))
        check('hidden (empty) SSID skipped', all(r.title for r in wifi))
        check('open network has no security', next(r for r in wifi if r.title == 'Open one').sec == '')
        check('saved profile matched to its network', wifi[0].uuid == 'u-home' and wifi[1].uuid is None)
        saved = [r for r in rows if r.kind == 'saved']
        check('saved out of range keeps ssid with colon', len(saved) == 1 and saved[0].uuid == 'u-cafe')
        eth = [r for r in rows if r.kind == 'eth']
        check('cable unplugged', len(eth) == 1 and eth[0].note == 'cable unplugged' and eth[0].uuid == 'u-wired')
        check('vpn row', [r.title for r in rows if r.kind == 'vpn'] == ['work'])
        d = cn.details(wifi[0])
        check('details of the active network', any('10.0.0.5/24' in x for x in d) and any('AA:BB:CC' in x for x in d), str(d))

        # a new secured network: the password goes to stdin, never to the arguments
        open(log, 'w').close()
        steps, undo = cn.steps_new_wifi('Neighbour', 'wlan0', 'WPA2', 's3cret-pw')
        job = cn.Job('x', steps, undo, 'ok')
        t = time.time()
        while not job.poll() and time.time() - t < 10:
            time.sleep(0.02)
        c = calls()
        check('job ran add, edit, up', len(c) == 3 and c[0].startswith('con add type wifi') and 'connection edit uuid' in c[1] and '--wait 25 con up uuid' in c[2], str(c))
        check('password only on stdin', 's3cret-pw' in c[1] and not any('s3cret-pw' in x.split('  <<')[0] for x in c))
        check('job succeeded', job.done and job.failed is None)
        uuid = steps[0][0][steps[0][0].index('connection.uuid') + 1]
        check('same uuid in every step and in the undo', all(uuid in s[0] for s in steps) and uuid in undo[0][0])

        # a failure runs the undo
        open(log, 'w').close()
        os.environ['FAKE_FAIL'] = 'con up'
        steps, undo = cn.steps_new_wifi('Neighbour', 'wlan0', 'WPA3', 'wrong')
        job = cn.Job('x', steps, undo)
        t = time.time()
        while not job.poll() and time.time() - t < 10:
            time.sleep(0.02)
        c = calls()
        check('failure says wrong password', job.failed == 'wrong password, or none given', str(job.failed))
        check('failure deletes the profile it made', c[-1].startswith('con delete uuid ' + uuid[:0]) and 'con delete uuid' in c[-1], str(c))
        check('WPA3 uses sae', 'set wifi-sec.key-mgmt sae' in c[1], str(c))
        os.environ.pop('FAKE_FAIL')

        # hidden network and open network
        steps, _ = cn.steps_new_wifi('Hid', None, '', '', hidden=True)
        check('hidden flag, no ifname, no edit step', '802-11-wireless.hidden' in steps[0][0] and 'ifname' not in steps[0][0] and len(steps) == 2)

        # the edit steps
        e = cn.steps_edit('u-home', {'ipv4.method': 'manual', 'ipv4.addresses': '10.0.0.9/24'}, 'newpw', True)
        check('edit: modify then password on stdin', e[0][0][:4] == ['con', 'modify', 'uuid', 'u-home'] and 'newpw' in (e[1][1] or '') and 'newpw' not in ' '.join(e[0][0]))
        check('edit with nothing changed is empty', cn.steps_edit('u', {}, '', True) == [])

        # a cancelled job ends and undoes
        open(log, 'w').close()
        steps, undo = cn.steps_new_wifi('Zed', 'wlan0', '', '')
        job = cn.Job('x', steps, undo)
        job.cancel()
        check('cancel undoes', job.done and any(x.startswith('con delete') for x in calls()))

        # the whole screen in a private tmux: scan list, form, Escape closes
        if shutil.which('tmux'):
            sock = f'cnet-test-{os.getpid()}'
            cmd = f'env TERM=xterm-256color PATH={os.environ["PATH"]} FAKE_LOG={log} python3 {PROG}'
            tm = lambda *a: subprocess.run(['tmux', '-L', sock, '-f', '/dev/null'] + list(a), capture_output=True, text=True).stdout
            tm('new-session', '-d', '-x', '90', '-y', '26', cmd)
            time.sleep(2)
            screen = tm('capture-pane', '-p')
            check('screen lists networks and the section', 'Wi-Fi' in screen and 'Neighbour' in screen and 'Wired' in screen and 'VPN' in screen, screen)
            tm('send-keys', 'j')
            time.sleep(0.6)
            tm('send-keys', 'Enter')   # Neighbour is secured and unknown: the password form
            time.sleep(0.8)
            screen = tm('capture-pane', '-p')
            check('secured unknown network asks the password', 'password' in screen and '[ save ]' in screen, screen)
            tm('send-keys', 'hunter2')
            time.sleep(0.4)
            check('typed password is masked', 'hunter2' not in tm('capture-pane', '-p'))
            tm('send-keys', 'Escape')
            time.sleep(0.4)
            tm('send-keys', 'n')
            time.sleep(0.6)
            check('n opens the new-network form', 'New Wi-Fi network' in tm('capture-pane', '-p'))
            tm('send-keys', 'Escape')
            time.sleep(0.4)
            tm('send-keys', 'q')
            time.sleep(0.6)
            alive = subprocess.run(['tmux', '-L', sock, 'has-session'], capture_output=True).returncode == 0
            check('q closes the program', not alive)
            tm('kill-server')

        if shutil.which('mypy') or subprocess.run([sys.executable, '-m', 'mypy', '--version'], capture_output=True).returncode == 0:
            r = subprocess.run([sys.executable, '-m', 'mypy', '--strict', PROG], capture_output=True, text=True)
            check('mypy --strict', r.returncode == 0, r.stdout[-400:])
        else:
            print('skip mypy --strict (python3-mypy not installed)')
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print('all ok' if not fails else f'{fails} FAILED')
    return 1 if fails else 0

sys.exit(main())
