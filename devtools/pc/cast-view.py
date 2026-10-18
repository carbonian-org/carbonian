#!/usr/bin/env python3
"""cast-view: watch and record an Carbonian screen streamed by carbonian-cast (Carbonian dev tool).

    cast-view.py --pi ADDRESS [--port 7979] [--record DIR] [--http 8090]
    cast-view.py --file boot.cast --out boot.mp4      # a stream saved with carbonian-cast -o

With --pi it runs until stopped: the live page stays up while the Pi reboots or is off (it
shows the last screen and reconnects every 2 s), and every connection is recorded on the
stream's clock (real time, even for the early-boot buffer) to DIR/session-<date>-<time>.mp4,
a new file every --segment-min minutes. Old recordings go when the folder passes --max-gb or
they are older than --keep-days (defaults: 30 min, 5 GB, 14 days). Live view: http://<this PC>:8090/ (MJPEG; works through Tailscale; the page
reconnects by itself). Click the picture to type on the Pi (keys go to a uinput keyboard
there); click again to stop. No authentication: a dev tool. Needs ffmpeg on PATH.
"""
import argparse
import datetime
import json
import urllib.parse
import os
import socket
import struct
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

FPS = 30
PAGE = b"""<!doctype html><html><head><meta charset="utf-8"><title>Carbonian cast</title>
<meta name="viewport" content="width=device-width,initial-scale=1">
<style>
:root{--bg:#120e18;--bg2:#1c1828;--line:#3a2d4e;--fg:#c8c0d8;--muted:#5a4d6e;--accent:#b07cff;--hi:#d2a8ff}
html,body{margin:0;height:100%;background:var(--bg);color:var(--fg);font:13px ui-monospace,Consolas,monospace}
nav{position:fixed;top:10px;left:50%;transform:translateX(-50%);display:flex;gap:4px;z-index:2;
background:var(--bg2);border:1px solid var(--line);border-radius:8px;padding:3px}
nav button{background:none;border:0;color:var(--muted);font:inherit;padding:6px 14px;border-radius:6px;cursor:pointer}
nav button.on{background:var(--line);color:var(--hi)}
section{position:fixed;inset:0;display:none}section.on{display:grid}
#live{place-items:center}
#live img{max-width:100vw;max-height:100vh;cursor:pointer;outline:none}
#live img.typing{outline:2px solid var(--accent);outline-offset:-2px}
#k{position:fixed;right:12px;bottom:10px;color:var(--muted)}#k.on{color:var(--hi)}
#sessions{grid-template-columns:minmax(260px,340px) 1fr;padding-top:52px}
#list{overflow:auto;border-right:1px solid var(--line)}
#list a{display:block;padding:10px 14px;border-bottom:1px solid var(--bg2);color:var(--fg);text-decoration:none;cursor:pointer}
#list a:hover{background:var(--bg2)}#list a.on{background:var(--line)}
#list small{display:block;color:var(--muted);margin-top:3px}
#list .rec{color:var(--accent)}
#player{display:grid;place-items:center;padding:12px;min-width:0}
#player video{max-width:100%;max-height:calc(100vh - 80px);background:#000}
#player p{color:var(--muted)}
@media (max-width:700px){#sessions{grid-template-columns:1fr;grid-template-rows:40vh 1fr}
#list{border-right:0;border-bottom:1px solid var(--line)}}
</style></head><body>
<nav><button id="t-live" class="on">live</button><button id="t-sessions">sessions</button></nav>
<section id="live" class="on"><img id="s" alt="Carbonian screen" title="click to type on the Pi">
<div id="k">keyboard off</div></section>
<section id="sessions"><div id="list"></div><div id="player"><p>pick a session</p></div></section>
<script>
// ---- tabs
const tabs = {live: document.getElementById('live'), sessions: document.getElementById('sessions')};
function show(name) {
  for (const n in tabs) {
    tabs[n].classList.toggle('on', n === name);
    document.getElementById('t-' + n).classList.toggle('on', n === name);
  }
  if (name !== 'live' && typing) setTyping(false);
  if (name === 'sessions') loadSessions();
  history.replaceState(null, '', '#' + name);
}
document.getElementById('t-live').onclick = () => show('live');
document.getElementById('t-sessions').onclick = () => show('sessions');

// ---- live view; reconnects by itself when the stream drops (no F5 needed)
const img = document.getElementById('s'), k = document.getElementById('k');
function connect() { img.src = '/stream?' + Date.now(); }
img.onerror = () => setTimeout(connect, 2000);
connect();

// ---- sessions
const list = document.getElementById('list'), player = document.getElementById('player');
function fmt(sec) { sec = Math.round(sec); return Math.floor(sec / 60) + ':' + String(sec % 60).padStart(2, '0'); }
async function loadSessions() {
  const r = await fetch('/sessions'); const items = await r.json();
  list.innerHTML = '';
  if (!items.length) list.innerHTML = '<p style="padding:14px;color:var(--muted)">no recordings yet</p>';
  for (const it of items) {
    const a = document.createElement('a');
    a.innerHTML = it.when + (it.recording ? ' <span class="rec">&#9679; recording</span>' : '') +
      '<small>' + (it.recording ? 'in progress' : it.broken ? 'incomplete (cut off)' : fmt(it.seconds)) +
      ' &middot; ' + (it.bytes / 1048576).toFixed(1) + ' MB</small>';
    if (it.broken) a.style.opacity = .45;
    if (!it.recording && !it.broken) a.onclick = () => {
      for (const x of list.children) x.classList.remove('on');
      a.classList.add('on');
      player.innerHTML = '<video controls autoplay playsinline src="/rec/' + encodeURIComponent(it.name) + '"></video>';
    };
    list.appendChild(a);
  }
}

// ---- remote keyboard: KeyboardEvent.code -> Linux evdev codes (the Pi applies its layout)
const EV = {Escape:1,Digit1:2,Digit2:3,Digit3:4,Digit4:5,Digit5:6,Digit6:7,Digit7:8,Digit8:9,
Digit9:10,Digit0:11,Minus:12,Equal:13,Backspace:14,Tab:15,KeyQ:16,KeyW:17,KeyE:18,KeyR:19,
KeyT:20,KeyY:21,KeyU:22,KeyI:23,KeyO:24,KeyP:25,BracketLeft:26,BracketRight:27,Enter:28,
ControlLeft:29,KeyA:30,KeyS:31,KeyD:32,KeyF:33,KeyG:34,KeyH:35,KeyJ:36,KeyK:37,KeyL:38,
Semicolon:39,Quote:40,Backquote:41,ShiftLeft:42,Backslash:43,KeyZ:44,KeyX:45,KeyC:46,KeyV:47,
KeyB:48,KeyN:49,KeyM:50,Comma:51,Period:52,Slash:53,ShiftRight:54,NumpadMultiply:55,AltLeft:56,
Space:57,CapsLock:58,F1:59,F2:60,F3:61,F4:62,F5:63,F6:64,F7:65,F8:66,F9:67,F10:68,NumLock:69,
ScrollLock:70,Numpad7:71,Numpad8:72,Numpad9:73,NumpadSubtract:74,Numpad4:75,Numpad5:76,
Numpad6:77,NumpadAdd:78,Numpad1:79,Numpad2:80,Numpad3:81,Numpad0:82,NumpadDecimal:83,
IntlBackslash:86,F11:87,F12:88,IntlRo:89,NumpadEnter:96,ControlRight:97,NumpadDivide:98,
PrintScreen:99,AltRight:100,Home:102,ArrowUp:103,PageUp:104,ArrowLeft:105,ArrowRight:106,
End:107,ArrowDown:108,PageDown:109,Insert:110,Delete:111,Pause:119,MetaLeft:125,MetaRight:126,
ContextMenu:127};
let typing = false, seq = 0;
const held = new Set();
function setTyping(on) {
  typing = on; img.classList.toggle('typing', on); k.classList.toggle('on', on);
  k.textContent = on ? 'keyboard on: typing on the Pi (click to stop)' : 'keyboard off';
  if (!on) { for (const c of held) send(c, 0); held.clear(); }
}
img.onclick = () => setTyping(!typing);
window.onblur = () => typing && setTyping(false);
// every event leaves at once (a release must not wait behind a press over a slow link, or
// the Pi would take the key as held and repeat it); the sequence number restores the order
function send(c, v) {
  fetch('/key', {method: 'POST', body: (seq++) + ':' + c + ':' + v, keepalive: true}).catch(() => {});
}
function key(e, down) {
  if (!typing) return;
  e.preventDefault();
  const c = EV[e.code];
  if (!c || (down && e.repeat)) return;   // the Pi repeats held keys itself
  if (down) held.add(c); else held.delete(c);
  send(c, down ? 1 : 0);
}
addEventListener('keydown', e => key(e, true));
addEventListener('keyup', e => key(e, false));
if (location.hash === '#sessions') show('sessions');
</script></body></html>"""


def no_signal(w, h, img):
    """The last screen, dimmed, with NO SIGNAL across the middle (Carbonian colours)."""
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError:
        return bytes(b // 4 for b in img)
    im = Image.frombytes('RGB', (w, h), img).point(lambda v: v // 4)
    d = ImageDraw.Draw(im)
    font = None
    for name in ('JetBrainsMono-Bold.ttf', 'CascadiaMono.ttf', 'consolab.ttf', 'DejaVuSansMono-Bold.ttf'):
        try:
            font = ImageFont.truetype(name, max(18, h // 14))
            break
        except OSError:
            pass
    font = font or ImageFont.load_default()
    text = 'N O   S I G N A L'
    box = d.textbbox((0, 0), text, font=font)
    tw, th = box[2] - box[0], box[3] - box[1]
    x, y = (w - tw) // 2, (h - th) // 2
    d.text((x, y), text, fill=(210, 168, 255), font=font)                         # bright magenta
    small = ImageFont.truetype(font.path, max(10, h // 40)) if hasattr(font, 'path') else font
    sub = 'waiting for the Pi'
    sb = d.textbbox((0, 0), sub, font=small)
    d.text(((w - (sb[2] - sb[0])) // 2, y + th + h // 30), sub, fill=(90, 77, 110), font=small)  # muted
    return im.tobytes()


class Frame:
    def __init__(self):
        self.w = self.h = 0
        self.buf = None
        self.lock = threading.Lock()
        self.offline = None   # the NO SIGNAL picture while the Pi is away

    def set_offline(self, offline):
        with self.lock:
            self.offline = no_signal(self.w, self.h, bytes(self.buf)) if offline and self.buf else None

    def apply(self, w, h, tiles):
        with self.lock:
            if (w, h) != (self.w, self.h):
                self.w, self.h = w, h
                self.buf = bytearray(w * h * 3)
            for x, y, tw, th, data in tiles:
                px = bytearray()
                for i in range(0, len(data), 4):
                    px += data[i + 1:i + 4] * data[i]
                row = tw * 3
                for r in range(th):
                    o = ((y + r) * w + x) * 3
                    self.buf[o:o + row] = px[r * row:(r + 1) * row]

    def snapshot(self):
        with self.lock:
            return (self.w, self.h, bytes(self.buf)) if self.buf is not None else None

    def live_snapshot(self):  # for the live view: NO SIGNAL while the Pi is away
        with self.lock:
            if self.offline is not None:
                return self.w, self.h, self.offline
            return (self.w, self.h, bytes(self.buf)) if self.buf is not None else None


def read_exact(src, n):
    b = bytearray()
    while len(b) < n:
        chunk = src(n - len(b))
        if not chunk:
            raise EOFError
        b += chunk
    return bytes(b)


def receive(src, frame):
    """Apply each frame of the stream to `frame`; yield its timestamp (ms)."""
    if read_exact(src, 8) != b'OBCAST1\n':
        raise EOFError('not an carbonian-cast stream')
    while True:
        magic, t, w, h, n, _ = struct.unpack('<IIHHHI', read_exact(src, 18))
        if magic != 0x5246424f:
            raise EOFError('stream out of sync')
        tiles = []
        for _ in range(n):
            x, y, tw, th, ln = struct.unpack('<HHHHI', read_exact(src, 12))
            tiles.append((x, y, tw, th, read_exact(src, ln)))
        frame.apply(w, h, tiles)
        yield t


def recorder(path, w, h):
    return subprocess.Popen(
        ['ffmpeg', '-loglevel', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgb24',
         '-s', f'{w}x{h}', '-r', str(FPS), '-i', '-', '-c:v', 'libx264', '-preset', 'veryfast',
         '-crf', '20', '-pix_fmt', 'yuv420p', '-g', str(FPS * 2),
         '-movflags', '+frag_keyframe+empty_moov+default_base_moof', path],
        stdin=subprocess.PIPE)


def record(stream, frame, open_segment, segment_ms=None):
    """Feed ffmpeg on the stream's clock: hold each frame until the next timestamp. With
    segment_ms, start a new file (open_segment()) every segment_ms of stream time."""
    first = next(stream)
    ff, seg_start = open_segment(), 0
    n_out, img = 0, frame.snapshot()[2]

    def close(ff, img):
        try:
            ff.stdin.write(img)
            ff.stdin.close()
        except OSError:
            pass
        ff.wait()
    try:
        for t in stream:
            while n_out * 1000 / FPS < t - first:
                if segment_ms and n_out * 1000 / FPS - seg_start >= segment_ms:
                    close(ff, img)
                    ff, seg_start = open_segment(), n_out * 1000 / FPS
                ff.stdin.write(img)
                n_out += 1
            img = frame.snapshot()[2]
    except (EOFError, ConnectionError, OSError):
        pass
    close(ff, img)


def prune(folder, max_bytes, keep_days):
    """Drop the oldest recordings beyond the size cap or the age limit."""
    files = sorted((os.path.join(folder, n) for n in os.listdir(folder)
                    if n.startswith('session-') and n.endswith('.mp4')), key=os.path.getmtime)
    files = [f for f in files if os.path.abspath(f) != Pi.recording]
    now, total = time.time(), sum(os.path.getsize(f) for f in files)
    for f in files:
        too_old = now - os.path.getmtime(f) > keep_days * 86400
        if total > max_bytes or too_old:
            total -= os.path.getsize(f)
            try:
                os.remove(f)
                log(f'pruned {os.path.basename(f)}')
            except OSError:
                pass


# ---- live view: one MJPEG encoder for the whole run, fed with the latest frame ----

class Live:
    clients, lock = [], threading.Lock()

    def __init__(self, frame):
        self.frame, self.ff, self.size = frame, None, None
        threading.Thread(target=self.clock, daemon=True).start()

    def clock(self):
        period, nxt = 1 / FPS, time.monotonic()
        while True:
            snap = self.frame.live_snapshot()
            if snap:
                w, h, img = snap
                if (w, h) != self.size:
                    self.start(w, h)
                try:
                    self.ff.stdin.write(img)
                except OSError:
                    self.size = None
            nxt += period
            time.sleep(max(0, nxt - time.monotonic()))

    def start(self, w, h):
        if self.ff:
            self.ff.kill()
        self.size = (w, h)
        self.ff = subprocess.Popen(
            ['ffmpeg', '-loglevel', 'error', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', f'{w}x{h}',
             '-r', str(FPS), '-i', '-', '-c:v', 'mjpeg', '-q:v', '5', '-f', 'mpjpeg', 'pipe:1'],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        threading.Thread(target=self.broadcast, args=(self.ff.stdout,), daemon=True).start()

    @classmethod
    def broadcast(cls, pipe):
        while True:
            chunk = pipe.read1(65536)
            if not chunk:
                return
            with cls.lock:
                for q, ev in cls.clients:
                    if len(q) < 64:
                        q.append(chunk)
                    ev.set()


RECORD_DIR = '.'
DURATIONS = {}   # name -> (mtime, seconds), ffprobe once per file


def duration(path):
    st = os.stat(path)
    hit = DURATIONS.get(path)
    if hit and hit[0] == st.st_mtime:
        return hit[1]
    try:
        out = subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', path],
                             capture_output=True, text=True, timeout=10).stdout.strip()
        sec = float(out)
    except (ValueError, OSError, subprocess.SubprocessError):
        sec = 0.0
    DURATIONS[path] = (st.st_mtime, sec)
    return sec


def sessions():
    items = []
    for name in sorted(os.listdir(RECORD_DIR), reverse=True):
        if not (name.startswith('session-') and name.endswith('.mp4')):
            continue
        path = os.path.join(RECORD_DIR, name)
        recording = os.path.abspath(path) == Pi.recording
        stamp = name[8:-4]  # YYYYmmdd-HHMMSS
        when = f'{stamp[0:4]}-{stamp[4:6]}-{stamp[6:8]} {stamp[9:11]}:{stamp[11:13]}:{stamp[13:15]}'
        sec = 0 if recording else duration(path)
        items.append({'name': name, 'when': when, 'bytes': os.path.getsize(path), 'recording': recording,
                      'seconds': sec, 'broken': not recording and sec <= 0})
    return items


class Http(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send_file(self, path):
        size = os.path.getsize(path)
        start, end = 0, size - 1
        rng = self.headers.get('Range', '')
        if rng.startswith('bytes='):
            a, _, b = rng[6:].partition('-')
            start = int(a) if a else size - int(b)
            end = int(b) if a and b else size - 1
            self.send_response(206)
            self.send_header('Content-Range', f'bytes {start}-{end}/{size}')
        else:
            self.send_response(200)
        self.send_header('Content-Type', 'video/mp4')
        self.send_header('Accept-Ranges', 'bytes')
        self.send_header('Content-Length', str(end - start + 1))
        self.end_headers()
        with open(path, 'rb') as f:
            f.seek(start)
            left = end - start + 1
            try:
                while left > 0:
                    chunk = f.read(min(left, 1 << 16))
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    left -= len(chunk)
            except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
                pass

    def do_POST(self):
        if self.path != '/key':
            self.send_error(404)
            return
        body = self.rfile.read(int(self.headers.get('Content-Length', 0) or 0)).decode()
        parts = body.split(':')
        if len(parts) == 3 and all(x.isdigit() for x in parts) and parts[2] in ('0', '1'):
            n, c, v = map(int, parts)
            with Pi.lock:
                # a page that (re)loads starts again at 0
                if Pi.expect is None or n == 0 or n < Pi.expect - 1000:
                    Pi.expect, Pi.pending = n, {}
                Pi.pending[n] = (c, v)
                ready = []
                while Pi.expect in Pi.pending:
                    ready.append(Pi.pending.pop(Pi.expect))
                    Pi.expect += 1
                if len(Pi.pending) > 64:   # a lost request: skip the gap
                    Pi.expect = min(Pi.pending)
            Pi.send_keys(ready)
        self.send_response(204)
        self.end_headers()

    def do_GET(self):
        if self.path == '/sessions':
            body = json.dumps(sessions()).encode()
            self.send_response(200)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path.startswith('/rec/'):
            name = os.path.basename(urllib.parse.unquote(self.path[5:]))
            path = os.path.join(RECORD_DIR, name)
            if name.startswith('session-') and name.endswith('.mp4') and os.path.isfile(path) \
                    and os.path.abspath(path) != Pi.recording:
                self.send_file(path)
            else:
                self.send_error(404)
            return
        if not self.path.startswith('/stream'):
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.end_headers()
            self.wfile.write(PAGE)
            return
        self.send_response(200)
        self.send_header('Content-Type', 'multipart/x-mixed-replace;boundary=ffmpeg')
        self.send_header('Cache-Control', 'no-store')
        self.end_headers()
        q, ev = [], threading.Event()
        with Live.lock:
            Live.clients.append((q, ev))
        try:
            while True:
                ev.wait(5)
                ev.clear()
                while q:
                    self.wfile.write(q.pop(0))
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            pass  # the browser went away
        finally:
            with Live.lock:
                Live.clients.remove((q, ev))


class Pi:
    sock, lock = None, threading.Lock()
    recording = None             # absolute path of the session being recorded
    expect, pending = None, {}   # in-order delivery of sequence-numbered key events

    @classmethod
    def send_keys(cls, events):
        data = b''.join(b'K' + struct.pack('<HB', c, v) for c, v in events)
        with cls.lock:
            if cls.sock is not None:
                try:
                    cls.sock.sendall(data)
                except OSError:
                    pass


def log(msg):
    print(f'{datetime.datetime.now():%H:%M:%S} {msg}', flush=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--pi', help='host running carbonian-cast -p')
    ap.add_argument('--port', type=int, default=7979)
    ap.add_argument('--record', default='.', help='directory for session recordings (--pi)')
    ap.add_argument('--no-record', action='store_true')
    ap.add_argument('--segment-min', type=float, default=30, help='new recording file every N minutes')
    ap.add_argument('--max-gb', type=float, default=5, help='keep the recordings folder under this size')
    ap.add_argument('--keep-days', type=float, default=14, help='delete recordings older than this')
    ap.add_argument('--http', type=int, default=8090, help='live view port (0: off)')
    ap.add_argument('--file', help='a stream saved with carbonian-cast -o')
    ap.add_argument('--out', help='with --file: the .mp4 to write')
    a = ap.parse_args()
    frame = Frame()

    if a.file:  # offline conversion
        if not a.out:
            ap.error('--file needs --out')
        f = open(a.file, 'rb')
        stream = receive(f.read, frame)
        t0 = next(stream)
        w, h, _ = frame.snapshot()

        def restart():
            yield t0
            yield from stream
        record(restart(), frame, lambda: recorder(a.out, w, h))
        log(f'wrote {a.out}')
        return
    if not a.pi:
        ap.error('--pi or --file')

    if a.http:
        Live(frame)
        srv = ThreadingHTTPServer(('0.0.0.0', a.http), Http)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        log(f'live view on port {a.http}')
    os.makedirs(a.record, exist_ok=True)
    global RECORD_DIR
    RECORD_DIR = a.record

    while True:  # one connection per Pi boot; the live view survives in between
        try:
            s = socket.create_connection((a.pi, a.port), timeout=3)
        except OSError:
            time.sleep(2)
            continue
        s.settimeout(None)
        with Pi.lock:
            Pi.sock = s
        log('connected')
        frame.set_offline(False)
        stream = receive(s.recv, frame)
        try:
            t0 = next(stream)
        except (EOFError, OSError):
            s.close()
            continue
        if a.no_record:
            try:
                for _ in stream:
                    pass
            except (EOFError, OSError):
                pass
        else:
            w, h, _ = frame.snapshot()

            def restart(t0=t0, stream=stream):
                yield t0
                yield from stream

            def open_segment():
                prune(a.record, a.max_gb * 2**30, a.keep_days)
                path = os.path.join(a.record, f'session-{datetime.datetime.now():%Y%m%d-%H%M%S}.mp4')
                if Pi.recording:
                    log(f'saved {Pi.recording}')
                Pi.recording = os.path.abspath(path)
                return recorder(path, w, h)
            record(restart(), frame, open_segment, a.segment_min * 60000)
            log(f'saved {Pi.recording}')
            Pi.recording = None
        with Pi.lock:
            Pi.sock = None
        s.close()
        frame.set_offline(True)
        log('stream ended, waiting for the Pi')


if __name__ == '__main__':
    try:
        main()
    except KeyboardInterrupt:
        pass
