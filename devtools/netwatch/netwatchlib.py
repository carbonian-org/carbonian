"""carbonian-netwatch: shared code (packet parsers, /proc attribution, config, log reading).

Python 3 standard library only; python3-cryptography is optional (QUIC server names).
Nothing in here opens a network connection. The parsers never raise on bad input:
they return None.
"""
import hashlib
import hmac
import ipaddress
import json
import os
import re
import socket
import struct
import time

try:
    from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
    from cryptography.hazmat.primitives.ciphers.aead import AESGCM
    HAVE_CRYPTO = True
except Exception:  # pragma: no cover
    HAVE_CRYPTO = False

CONF_SYSTEM = "/etc/carbonian/netwatch.conf"
CONF_USER = os.path.expanduser("~/.config/carbonian/netwatch.conf")
SOCK_PATH = "/run/carbonian-netwatch/control.sock"
DEFAULT_LOGDIR = "/var/log/carbonian-netwatch"

# ---------------------------------------------------------------- config

def parse_duration(s, default=None):
    m = re.fullmatch(r"\s*(\d+(?:\.\d+)?)\s*(ms|s|m|h|d|w)?\s*", str(s))
    if not m:
        return default
    n = float(m.group(1))
    return n * {"ms": 0.001, "s": 1, "m": 60, "h": 3600, "d": 86400, "w": 604800}[m.group(2) or "s"]


def read_conf(paths):
    """Later files win for single keys; list keys (quiet, expect) collect from all files.
    Returns {key: [values...]} with values in file order."""
    out = {}
    for path in paths:
        try:
            with open(path, encoding="utf-8", errors="replace") as fh:
                lines = fh.read().splitlines()
        except OSError:
            continue
        seen_here = {}
        for ln in lines:
            ln = ln.strip()
            if not ln or ln.startswith("#"):
                continue
            m = re.match(r"([A-Za-z0-9_-]+)\s*(?:=|\s)\s*(.*)$", ln)
            if not m:
                continue
            seen_here.setdefault(m.group(1).lower(), []).append(m.group(2).strip())
        for k, v in seen_here.items():
            if k in ("quiet", "expect"):
                out.setdefault(k, []).extend(v)
            else:
                out[k] = v
    return out


def load_conf(user=True):
    paths = [CONF_SYSTEM] + ([CONF_USER] if user else [])
    raw = read_conf(paths)
    one = lambda k, d: (raw.get(k) or [d])[-1]
    yes = lambda v: str(v).lower() in ("yes", "on", "true", "1")
    cfg = {
        "interfaces": one("interfaces", "all").split(),
        "loopback": yes(one("loopback", "yes")),
        "log-dir": one("log-dir", DEFAULT_LOGDIR),
        "keep": parse_duration(one("keep", "30d"), 30 * 86400),
        "expect": [x for v in raw.get("expect", []) for x in v.split()],
        "quiet": [x for v in raw.get("quiet", []) for x in v.split()],
        "color": one("color", "auto").lower(),
    }
    if cfg["interfaces"] == []:
        cfg["interfaces"] = ["all"]
    return cfg


def name_matches(name, patterns):
    """Pattern: example.org (the name and its subdomains) or *.example.org (subdomains) or a glob."""
    name = (name or "").lower().rstrip(".")
    for p in patterns:
        p = p.lower().rstrip(".")
        if p.startswith("*."):
            if name.endswith(p[1:]):
                return True
        elif "*" in p or "?" in p:
            import fnmatch
            if fnmatch.fnmatch(name, p):
                return True
        elif name == p or name.endswith("." + p):
            return True
    return False

# ---------------------------------------------------------------- packets

class Pkt:
    __slots__ = ("ver", "proto", "src", "dst", "sport", "dport", "flags", "payload", "icmp")

    def __repr__(self):
        return "Pkt(%s %s:%s>%s:%s)" % (self.proto, self.src, self.sport, self.dst, self.dport)


PROTO_NAMES = {1: "icmp", 2: "igmp", 6: "tcp", 17: "udp", 41: "ip6in4", 47: "gre", 50: "esp",
               58: "icmp6", 132: "sctp", 136: "udplite"}


def parse_packet(buf):
    """Ethernet frame (also VLAN tagged) to Pkt, or None."""
    try:
        if len(buf) < 14:
            return None
        et = struct.unpack_from(">H", buf, 12)[0]
        off = 14
        while et in (0x8100, 0x88A8) and len(buf) >= off + 4:
            et = struct.unpack_from(">H", buf, off + 2)[0]
            off += 4
        if et == 0x0800:
            return _ipv4(buf, off)
        if et == 0x86DD:
            return _ipv6(buf, off)
    except (struct.error, IndexError, ValueError):
        return None
    return None


def _l4(p, proto, data):
    p.proto = PROTO_NAMES.get(proto, str(proto))
    p.sport = p.dport = None
    p.flags = 0
    p.payload = b""
    p.icmp = None
    if proto == 6:
        if len(data) < 20:
            return None
        p.sport, p.dport = struct.unpack_from(">HH", data, 0)
        doff = (data[12] >> 4) * 4
        if doff < 20 or doff > len(data):
            return None
        p.flags = data[13]
        p.payload = bytes(data[doff:])
    elif proto in (17, 136):
        if len(data) < 8:
            return None
        p.sport, p.dport = struct.unpack_from(">HH", data, 0)
        p.payload = bytes(data[8:])
    elif proto in (1, 58):
        if len(data) < 2:
            return None
        p.icmp = (data[0], data[1])
    return p


def _ipv4(buf, off):
    if len(buf) < off + 20 or buf[off] >> 4 != 4:
        return None
    ihl = (buf[off] & 15) * 4
    if ihl < 20:
        return None
    total = struct.unpack_from(">H", buf, off + 2)[0]
    fragoff = struct.unpack_from(">H", buf, off + 6)[0] & 0x1FFF
    if fragoff:
        return None
    proto = buf[off + 9]
    p = Pkt()
    p.ver = 4
    p.src = socket.inet_ntoa(buf[off + 12:off + 16])
    p.dst = socket.inet_ntoa(buf[off + 16:off + 20])
    end = off + total if 0 < total <= len(buf) - off else len(buf)
    return _l4(p, proto, buf[off + ihl:end])


def _ipv6(buf, off):
    if len(buf) < off + 40 or buf[off] >> 4 != 6:
        return None
    plen = struct.unpack_from(">H", buf, off + 4)[0]
    nh = buf[off + 6]
    p = Pkt()
    p.ver = 6
    p.src = str(ipaddress.IPv6Address(bytes(buf[off + 8:off + 24])))
    p.dst = str(ipaddress.IPv6Address(bytes(buf[off + 24:off + 40])))
    pos = off + 40
    end = pos + plen if 0 < plen <= len(buf) - pos else len(buf)
    for _ in range(8):
        if nh in (0, 43, 60):
            if pos + 2 > end:
                return None
            nh, ln = buf[pos], buf[pos + 1]
            pos += (ln + 1) * 8
        elif nh == 44:
            if pos + 8 > end:
                return None
            if struct.unpack_from(">H", buf, pos + 2)[0] >> 3:
                return None
            nh = buf[pos]
            pos += 8
        else:
            break
    return _l4(p, nh, buf[pos:end])

# ---------------------------------------------------------------- DNS

QTYPES = {1: "A", 2: "NS", 5: "CNAME", 6: "SOA", 12: "PTR", 15: "MX", 16: "TXT", 28: "AAAA", 33: "SRV",
          35: "NAPTR", 43: "DS", 46: "RRSIG", 47: "NSEC", 48: "DNSKEY", 64: "SVCB", 65: "HTTPS",
          99: "SPF", 255: "ANY", 257: "CAA", 252: "AXFR", 250: "TSIG", 41: "OPT"}
RCODES = {0: "NOERROR", 1: "FORMERR", 2: "SERVFAIL", 3: "NXDOMAIN", 4: "NOTIMP", 5: "REFUSED"}


def qtype_name(n):
    return QTYPES.get(n, "TYPE%d" % n)


def _dns_name(msg, pos):
    labels = []
    jumped = False
    end = pos
    for _ in range(128):
        ln = msg[pos]
        if ln == 0:
            pos += 1
            break
        if ln & 0xC0 == 0xC0:
            ptr = ((ln & 0x3F) << 8) | msg[pos + 1]
            if not jumped:
                end = pos + 2
            jumped = True
            if ptr >= len(msg):
                raise ValueError("bad pointer")
            pos = ptr
            continue
        if ln & 0xC0:
            raise ValueError("bad label")
        labels.append(bytes(msg[pos + 1:pos + 1 + ln]).decode("ascii", "replace"))
        if pos + 1 + ln > len(msg):
            raise ValueError("short")
        pos += 1 + ln
    else:
        raise ValueError("name too long")
    if not jumped:
        end = pos
    return ".".join(labels).lower() or ".", end


def _svcb(msg, pos, end):
    prio = struct.unpack_from(">H", msg, pos)[0]
    target, pos = _dns_name(msg, pos + 2)
    parts = ["%d %s" % (prio, target)]
    hints = []
    while pos + 4 <= end:
        key, ln = struct.unpack_from(">HH", msg, pos)
        val = msg[pos + 4:pos + 4 + ln]
        pos += 4 + ln
        if key == 1:
            alpn, i = [], 0
            while i < len(val):
                alpn.append(bytes(val[i + 1:i + 1 + val[i]]).decode("ascii", "replace"))
                i += 1 + val[i]
            parts.append("alpn=" + ",".join(alpn))
        elif key == 4:
            for i in range(0, len(val) - 3, 4):
                hints.append(socket.inet_ntoa(bytes(val[i:i + 4])))
        elif key == 6:
            for i in range(0, len(val) - 15, 16):
                hints.append(str(ipaddress.IPv6Address(bytes(val[i:i + 16]))))
        elif key == 5:
            parts.append("ech")
    if hints:
        parts.append("hints=" + ",".join(hints))
    return " ".join(parts), hints


def parse_dns(msg):
    """DNS message to dict, or None when malformed."""
    try:
        if len(msg) < 12:
            return None
        tid, flags, qd, an, ns, ar = struct.unpack_from(">HHHHHH", msg, 0)
        if qd > 16 or an > 256 or ns > 256 or ar > 256 or (flags >> 11) & 15 > 5:
            return None
        pos = 12
        qs = []
        for _ in range(qd):
            name, pos = _dns_name(msg, pos)
            qt, qc = struct.unpack_from(">HH", msg, pos)
            pos += 4
            qs.append((name, qtype_name(qt)))
        answers = []
        for _ in range(an):
            name, pos = _dns_name(msg, pos)
            rt, rc, ttl, rl = struct.unpack_from(">HHIH", msg, pos)
            pos += 10
            if pos + rl > len(msg):
                return None
            rd = pos
            data, hints = None, []
            if rt == 1 and rl == 4:
                data = socket.inet_ntoa(bytes(msg[rd:rd + 4]))
            elif rt == 28 and rl == 16:
                data = str(ipaddress.IPv6Address(bytes(msg[rd:rd + 16])))
            elif rt in (2, 5, 12):
                data = _dns_name(msg, rd)[0]
            elif rt == 15:
                data = "%d %s" % (struct.unpack_from(">H", msg, rd)[0], _dns_name(msg, rd + 2)[0])
            elif rt in (64, 65):
                data, hints = _svcb(msg, rd, rd + rl)
            elif rt == 16:
                txt, i = [], rd
                while i < rd + rl:
                    n = msg[i]
                    txt.append(bytes(msg[i + 1:i + 1 + n]).decode("utf-8", "replace"))
                    i += 1 + n
                data = " ".join(txt)[:200]
            elif rt == 33 and rl > 6:
                data = "%d %d %d %s" % (*struct.unpack_from(">HHH", msg, rd), _dns_name(msg, rd + 6)[0])
            else:
                data = "(%d bytes)" % rl
            pos += rl
            if rt == 41:
                continue
            answers.append({"name": name, "type": qtype_name(rt), "ttl": ttl, "data": data, "hints": hints})
        return {"id": tid, "qr": bool(flags & 0x8000), "rcode": RCODES.get(flags & 15, "RCODE%d" % (flags & 15)),
                "questions": qs, "answers": answers}
    except (struct.error, IndexError, ValueError):
        return None

# ---------------------------------------------------------------- TLS

def parse_client_hello(data, record=True):
    """TLS ClientHello (a record, or a bare handshake message when record=False) to
    {'sni', 'alpn', 'ech'}; tolerant of a message cut short. None when it is not a ClientHello."""
    try:
        if record:
            if len(data) < 6 or data[0] != 0x16 or data[1] != 3 or data[2] > 4:
                return None
            data = data[5:]
        if len(data) < 4 or data[0] != 1:
            return None
        pos = 4 + 2 + 32
        pos += 1 + data[pos]
        pos += 2 + struct.unpack_from(">H", data, pos)[0]
        pos += 1 + data[pos]
        total = struct.unpack_from(">H", data, pos)[0]
        pos += 2
    except (struct.error, IndexError):
        return None
    out = {"sni": None, "alpn": [], "ech": False}
    end = min(len(data), pos + total)
    try:
        while pos + 4 <= end:
            et, el = struct.unpack_from(">HH", data, pos)
            body = data[pos + 4:pos + 4 + el]
            pos += 4 + el
            if et == 0 and len(body) >= 5:
                ln = struct.unpack_from(">H", body, 3)[0]
                if body[2] == 0:
                    out["sni"] = bytes(body[5:5 + ln]).decode("ascii", "replace").lower()
            elif et == 16 and len(body) >= 3:
                i = 2
                while i < len(body):
                    out["alpn"].append(bytes(body[i + 1:i + 1 + body[i]]).decode("ascii", "replace"))
                    i += 1 + body[i]
            elif et == 0xFE0D:
                out["ech"] = True
    except (struct.error, IndexError):
        pass
    return out

# ---------------------------------------------------------------- HTTP

HTTP_METHODS = (b"GET ", b"POST ", b"HEAD ", b"PUT ", b"DELETE ", b"OPTIONS ", b"PATCH ", b"CONNECT ")


def parse_http_request(data):
    """Plain HTTP request to {'method','target','host','url'}: the request line and the
    Host header only; nothing else of the request is read. None otherwise."""
    if not data.startswith(HTTP_METHODS):
        return None
    head = data[:8192].split(b"\r\n\r\n", 1)[0]
    lines = head.split(b"\r\n")
    m = re.fullmatch(rb"([A-Z]+) ([\x21-\x7e]{1,2048}) HTTP/1\.[01]", lines[0].strip())
    if not m:
        return None
    host = None
    for ln in lines[1:]:
        if ln[:5].lower() == b"host:":
            host = ln[5:].strip().decode("ascii", "replace")[:255]
            break
    method, target = m.group(1).decode(), m.group(2).decode("ascii", "replace")
    if target.startswith(("http://", "https://")):
        url = target
    elif method == "CONNECT":
        url = "connect://" + target
    else:
        url = "http://%s%s" % (host or "?", target)
    return {"method": method, "target": target[:300], "host": host, "url": url[:400]}

# ---------------------------------------------------------------- QUIC (Initial, v1)

_QUIC_V1_SALT = bytes.fromhex("38762cf7f55934b34d179ae6a4c80cadccbb7f0a")


def _hkdf_label(secret, label, n):
    full = b"tls13 " + label
    info = struct.pack(">HB", n, len(full)) + full + b"\x00"
    return hmac.new(secret, info + b"\x01", hashlib.sha256).digest()[:n]


def quic_keys(dcid):
    prk = hmac.new(_QUIC_V1_SALT, dcid, hashlib.sha256).digest()
    cs = _hkdf_label(prk, b"client in", 32)
    return _hkdf_label(cs, b"quic key", 16), _hkdf_label(cs, b"quic iv", 12), _hkdf_label(cs, b"quic hp", 16)


def _varint(b, pos):
    n = b[pos] >> 6
    v = b[pos] & 0x3F
    for i in range(1, 1 << n):
        v = (v << 8) | b[pos + i]
    return v, pos + (1 << n)


def parse_quic_initial(d):
    """UDP payload of a QUIC v1 Initial to {'sni','alpn','ech'} or None (needs python3-cryptography)."""
    if not HAVE_CRYPTO:
        return None
    try:
        if len(d) < 100 or d[0] & 0xB0 != 0x80 or d[1:5] != b"\x00\x00\x00\x01":
            return None
        pos = 5
        dl = d[pos]
        dcid = bytes(d[pos + 1:pos + 1 + dl])
        pos += 1 + dl
        pos += 1 + d[pos]
        tl, pos = _varint(d, pos)
        pos += tl
        length, pos = _varint(d, pos)
        key, iv, hp = quic_keys(dcid)
        pn_off = pos
        sample = bytes(d[pn_off + 4:pn_off + 20])
        enc = Cipher(algorithms.AES(hp), modes.ECB()).encryptor()
        mask = enc.update(sample) + enc.finalize()
        first = d[0] ^ (mask[0] & 0x0F)
        pnl = (first & 3) + 1
        pn = bytes(b ^ m for b, m in zip(d[pn_off:pn_off + pnl], mask[1:1 + pnl]))
        hdr = bytes([first]) + bytes(d[1:pn_off]) + pn
        nonce = bytes(a ^ b for a, b in zip(iv, (b"\x00" * 12 + pn)[-12:]))
        plain = AESGCM(key).decrypt(nonce, bytes(d[pn_off + pnl:pn_off + length]), hdr)
        pos, crypto = 0, {}
        while pos < len(plain):
            ft = plain[pos]
            pos += 1
            if ft in (0, 1):
                continue
            if ft == 6:
                off, pos = _varint(plain, pos)
                ln, pos = _varint(plain, pos)
                crypto[off] = plain[pos:pos + ln]
                pos += ln
            else:
                break
        if 0 not in crypto:
            return None
        return parse_client_hello(crypto[0], record=False)
    except Exception:
        return None

# ---------------------------------------------------------------- /proc attribution

def _hex_ip(h):
    b = bytes.fromhex(h)
    if len(b) == 4:
        return socket.inet_ntoa(b[::-1])
    w = b"".join(b[i:i + 4][::-1] for i in range(0, 16, 4))
    a = ipaddress.IPv6Address(w)
    return str(a.ipv4_mapped) if a.ipv4_mapped else str(a)


def _norm_ip(s):
    try:
        a = ipaddress.ip_address(s)
        if a.version == 6 and a.ipv4_mapped:
            return str(a.ipv4_mapped)
        return str(a)
    except ValueError:
        return s


def find_socket(proto, ver, src, sport, dst=None, dport=None):
    """(inode, uid) of the local socket with that source port, from /proc/net; None if gone."""
    names = ["tcp", "tcp6"] if proto == "tcp" else ["udp", "udp6"]
    if ver == 6:
        names = names[1:]
    src, best = _norm_ip(src), None
    for n in names:
        try:
            f = open("/proc/net/" + n)
        except OSError:
            continue
        with f:
            next(f, None)
            for ln in f:
                p = ln.split()
                if len(p) < 10:
                    continue
                lh, lp = p[1].split(":")
                if int(lp, 16) != sport:
                    continue
                inode = int(p[9])
                if inode == 0:
                    continue
                lip = _hex_ip(lh)
                if lip not in (src, "0.0.0.0", "::"):
                    continue
                rh, rp = p[2].split(":")
                exact = dst is not None and _hex_ip(rh) == _norm_ip(dst) and int(rp, 16) == dport
                cand = (inode, int(p[7]))
                if exact:
                    return cand
                best = best or cand
    return best


def pid_for_inode(inode):
    want = "socket:[%d]" % inode
    try:
        pids = [x for x in os.listdir("/proc") if x.isdigit()]
    except OSError:
        return None
    pids.sort(key=int, reverse=True)  # young processes are the likelier makers of a new socket
    for pid in pids:
        d = "/proc/%s/fd" % pid
        try:
            fds = os.listdir(d)
        except OSError:
            continue
        for fd in fds:
            try:
                if os.readlink("%s/%s" % (d, fd)) == want:
                    return int(pid)
            except OSError:
                pass
    return None


_REDACT_FLAG = re.compile(r"^--?(pass(word|wd)?|token|secret|api[-_]?key|key|auth|cookie|bearer)$", re.I)
_REDACT_KV = re.compile(r"(?i)\b(pass(?:word|wd)?|token|secret|api[-_]?key|auth|cookie|bearer|key)=\S+")
_INTERP = {"python", "python3", "perl", "ruby", "node", "bash", "sh", "dash", "zsh", "php", "lua"}


def redact_cmd(args):
    out, hide = [], False
    for a in args:
        if hide:
            out.append("***")
            hide = False
            continue
        if _REDACT_FLAG.match(a):
            hide = True
            out.append(a)
            continue
        a = _REDACT_KV.sub(lambda m: m.group(0).split("=")[0] + "=***", a)
        out.append(re.sub(r"(://[^/:@\s]+):[^@/\s]+@", r"\1:***@", a))
    return " ".join(out)[:500]


_users = {}


def user_name(uid):
    if uid not in _users:
        try:
            import pwd
            _users[uid] = pwd.getpwuid(uid).pw_name
        except Exception:
            _users[uid] = str(uid)
    return _users[uid]


def proc_info(pid):
    """What can be told of a process now: name, command line (secrets masked), uid, exe."""
    try:
        base = "/proc/%d/" % pid
        comm = open(base + "comm").read().strip()
        args = open(base + "cmdline", "rb").read().split(b"\0")
        args = [a.decode("utf-8", "replace") for a in args if a]
        uid = os.stat(base).st_uid
        try:
            exe = os.readlink(base + "exe")
        except OSError:
            exe = None
        ppid = None
        try:
            st = open(base + "stat").read()
            ppid = int(st[st.rindex(")") + 2:].split()[1])
        except (OSError, ValueError, IndexError):
            pass
        name = comm
        if comm.rstrip("0123456789.") in _INTERP and len(args) > 1:
            for a in args[1:]:
                if not a.startswith("-"):
                    name = os.path.basename(a)
                    break
        elif not name and args:
            name = os.path.basename(args[0])
        return {"pid": pid, "name": name, "cmd": redact_cmd(args) or "[%s]" % comm, "uid": uid,
                "user": user_name(uid), "exe": exe, "ppid": ppid}
    except OSError:
        return None

# ---------------------------------------------------------------- log reading

def log_files(logdir):
    try:
        return sorted(f for f in os.listdir(logdir) if re.fullmatch(r"\d{4}-\d{2}-\d{2}\.jsonl", f))
    except OSError:
        return []


def read_events(logdir, since=0.0, until=None):
    """Events with since <= ts <= until, in time order; broken lines are skipped."""
    until = until or time.time() + 1
    lo = time.strftime("%Y-%m-%d", time.localtime(since)) if since else ""
    for f in log_files(logdir):
        if f[:10] < lo:
            continue
        try:
            fh = open(os.path.join(logdir, f), encoding="utf-8", errors="replace")
        except OSError:
            continue
        with fh:
            for ln in fh:
                try:
                    e = json.loads(ln)
                    ts = e["ts"]
                except (ValueError, KeyError, TypeError):
                    continue
                if since <= ts <= until:
                    yield e


def parse_when(s, events_loader=None, now=None):
    """'2h', '30m', '1d', 'YYYY-MM-DD', 'YYYY-MM-DD HH:MM[:SS]', 'HH:MM' (today), 'mark', 'mark:TEXT'."""
    now = now or time.time()
    s = s.strip()
    d = parse_duration(s)
    if d is not None and re.fullmatch(r"\d+(\.\d+)?(ms|s|m|h|d|w)", s):
        return now - d
    if s.startswith("mark") and events_loader:
        text = s[5:].lower() if s.startswith("mark:") else ""
        found = None
        for e in events_loader():
            if e.get("ev") == "mark" and text in e.get("text", "").lower():
                found = e["ts"]
        if found is None:
            raise ValueError("no mark %s" % (repr(text) if text else ""))
        return found
    for fmt in ("%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d"):
        try:
            return time.mktime(time.strptime(s, fmt))
        except ValueError:
            pass
    try:
        t = time.strptime(s, "%H:%M")
        n = time.localtime(now)
        return time.mktime((n.tm_year, n.tm_mon, n.tm_mday, t.tm_hour, t.tm_min, 0, 0, 0, -1))
    except ValueError:
        raise ValueError("cannot read the time %r" % s)

# ---------------------------------------------------------------- the blind spots (shown by report)

BLIND_SPOTS = [
    "HTTPS: only the host name (the TLS server name) is visible, never the path or query. Plain HTTP shows the request line and Host.",
    "Encrypted ClientHello (ECH) hides the server name; the log says 'encrypted' for those. DNS over HTTPS and DNS over TLS hide the names asked: they show as a connection to port 443/853 only.",
    "QUIC (UDP 443): the name is read from the first packet when the version is QUIC v1 and the ClientHello starts in its first CRYPTO frame (Chromium often splits it); otherwise it is unknown.",
    "A name taken from an earlier DNS answer is a guess when many names share an address (CDNs). A server name seen in TLS is exact.",
    "Process attribution is made when the packet is seen. A socket that closed within a millisecond or two, or a process that exited at once, shows 'unresolved'. The user id is kept when it could be read.",
    "DNS asked of systemd-resolved over D-Bus/varlink (getent, NSS 'resolve') never touches the stub address; only its upstream query is seen, as the resolver's process.",
    "Connections that were open before the monitor started are listed once as 'preexisting' at start; their later traffic is not new.",
    "Interfaces without a link header (WireGuard, tailscale0, PPP) are read from their IP header by the daemon (the Rust one; the Python reference does not).",
    "Traffic that does not cross this machine's network stack (other network namespaces, containers with their own, a VM's own stack, offloaded or hardware-timestamped paths) is not seen.",
    "Packets are not decoded when the kernel's capture buffer overflows; the monitor logs the drop count in 'stats' events.",
    "A program that hides its own command line (rewritten argv) shows what /proc shows. Secrets in command lines are masked on a best-effort basis.",
    "The monitor sees what leaves this machine, not what the destination does with it. It cannot read encrypted payloads (it never reads payloads at all).",
]
