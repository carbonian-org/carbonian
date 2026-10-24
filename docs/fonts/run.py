#!/usr/bin/env python3
"""Look at a font in the real foot, without touching the running session: a nested carbonian-shell (its own
runtime dir, HOME and tmux) with a foot.ini that has the font, specimen.sh typed into it, and a grim of it.

    run.py [jetbrains cascadia-mono cascadia-code fira hack mononoki inconsolata spleen terminus]

Writes NAME.png next to this file. Each one opens a window of the running session for about 15 s.
The work directories are short on purpose (a unix socket path is limited to 108 characters).
"""
import os, subprocess, sys, time, shutil, signal
S = os.path.dirname(os.path.abspath(__file__))   # the specimen and the pictures live next to this file
FONTS = [('jetbrains', 'JetBrains Mono'), ('cascadia-mono', 'Cascadia Mono'), ('cascadia-code', 'Cascadia Code'),
         ('fira', 'Fira Code'), ('hack', 'Hack'), ('mononoki', 'mononoki'), ('inconsolata', 'Inconsolata'),
         ('spleen', 'Spleen 16x32'), ('terminus', 'Terminus (TTF)')]
only = sys.argv[1:]
host = os.environ.get('WAYLAND_DISPLAY', 'wayland-0')
hostdisp = host if host.startswith('/') else '/run/user/%d/%s' % (os.getuid(), host)
for key, fam in FONTS:
    if only and key not in only: continue
    w = f'/run/user/1000/ft/{key}'; shutil.rmtree(w, ignore_errors=True)
    xdg, cfg, tmx, home = w + '/xdg', w + '/cfg', w + '/tmux', w + '/home'
    for d in (xdg, cfg, tmx, home): os.makedirs(d, mode=0o700)
    size = 14
    ini = open('/usr/share/carbonian/foot/foot.ini').read().replace('font=JetBrains Mono:size=12,Symbols Nerd Font Mono:size=12,Carbonian Logo:size=12',
          f'font={fam}:size={size},Symbols Nerd Font Mono:size={size},Carbonian Logo:size={size}')
    open(cfg + '/foot.ini', 'w').write(ini)
    os.makedirs(cfg + '/foot', exist_ok=True); os.replace(cfg + '/foot.ini', cfg + '/foot/foot.ini')
    env = dict(os.environ, HOME=home, XDG_RUNTIME_DIR=xdg, XDG_CONFIG_HOME=cfg, TMUX_TMPDIR=tmx, WAYLAND_DISPLAY=hostdisp,
               FONT_NAME=fam, CARBONIAN_LOGOUT_DRY='1')
    env.pop('TMUX', None)
    term = 'exec foot sh -c "tmux attach-session -t ft || exec sh"'
    p = subprocess.Popen(['carbonian-shell', '-t', 'ft', '-s', term], env=env, stdout=open(w + '/log', 'w'), stderr=subprocess.STDOUT, start_new_session=True)
    ok = False
    for _ in range(100):
        if os.path.exists(xdg + '/carbonian-shell.sock'): ok = True; break
        time.sleep(0.3)
    time.sleep(4)
    subprocess.run(['tmux', 'send-keys', '-t', 'ft', '0'], env=env); time.sleep(2)
    subprocess.run(['tmux', 'send-keys', '-t', 'ft', f"FONT_NAME='{fam}' {S}/specimen.sh", 'Enter'], env=env); time.sleep(4)
    genv = dict(env, WAYLAND_DISPLAY=xdg + '/wayland-0')
    r = subprocess.run(['grim', f'{S}/{key}.png'], env=genv, capture_output=True, text=True, timeout=20)
    print(key, fam, 'sock' if ok else 'NO SOCK', r.returncode, r.stderr.strip()[:80], flush=True)
    os.killpg(p.pid, signal.SIGTERM); time.sleep(1.5)
    subprocess.run(['tmux', 'kill-server'], env=env)
