#!/usr/bin/python3
"""Differential vectors: inputs for the parsers, and what netwatchlib.py (the Python
daemon's code) answers for each, one JSON line each, on stdout. The Rust daemon's test
`vectors_match_python` runs this and checks it answers the same.

Inputs: the canned packets of ../../tests/test_parsers.py, every truncation of them, byte
mutations and random bytes; fixed seeds, so the set is the same on every run.
Run: python3 -I gen_vectors.py [COUNT_SCALE]"""
import json
import os
import random
import socket
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", ".."))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tests"))
import netwatchlib as nw  # noqa: E402
import test_parsers as tp  # noqa: E402

from importlib.machinery import SourceFileLoader  # noqa: E402
from importlib.util import module_from_spec, spec_from_loader  # noqa: E402

_loader = SourceFileLoader("netwatchd", os.path.join(HERE, "..", "..", "carbonian-netwatchd"))
_spec = spec_from_loader("netwatchd", _loader)
netwatchd = module_from_spec(_spec)
_loader.exec_module(netwatchd)

SCALE = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
out = sys.stdout


def emit(kind, inp, res):
    out.write(json.dumps({"kind": kind, "in": inp, "out": res}, ensure_ascii=False) + "\n")


def n(x):
    return int(x * SCALE)


def mutate(rnd, base, count, maxflips):
    for _ in range(count):
        b = bytearray(base)
        for _ in range(rnd.randint(1, maxflips)):
            if b:
                b[rnd.randrange(len(b))] = rnd.randrange(256)
        yield bytes(b)


def cases(rnd, goods, mutations, maxflips, randoms, maxlen):
    for g in goods:
        yield g
        for k in range(len(g)):
            yield g[:k]
        yield from mutate(rnd, g, mutations, maxflips)
    for _ in range(randoms):
        yield rnd.randbytes(rnd.randint(0, maxlen))


# ---- packets
def pkt(b):
    p = nw.parse_packet(b)
    if p is None:
        return None
    return {"ver": p.ver, "proto": p.proto, "src": p.src, "dst": p.dst, "sport": p.sport, "dport": p.dport,
            "flags": p.flags, "payload": p.payload.hex(), "icmp": list(p.icmp) if p.icmp else None}


def eth_ip6_ext(payload):
    # hop-by-hop options then a fragment header (offset 0) then UDP
    udp = struct.pack(">HHHH", 5000, 53, 8 + len(payload), 0) + payload
    hbh = bytes([44, 0]) + b"\0" * 6
    frag = bytes([17, 0]) + struct.pack(">H", 0) + b"\0\0\0\1"
    body = hbh + frag + udp
    ip = struct.pack(">IHBB16s16s", 6 << 28, len(body), 0, 64, socket.inet_pton(socket.AF_INET6, "2001:db8::2"),
                     socket.inet_pton(socket.AF_INET6, "ff02::fb"))
    return b"\0" * 12 + b"\x86\xdd" + ip + body


def eth_icmp4():
    icmp = b"\x08\x00" + b"\0" * 6
    ip = struct.pack(">BBHHHBBH4s4s", 0x45, 0, 28, 1, 0, 64, 1, 0, socket.inet_aton("10.0.0.2"), socket.inet_aton("8.8.8.8"))
    return b"\0" * 12 + b"\x08\x00" + ip + icmp


rnd = random.Random(11)
f = tp.eth_ip4_udp(1, 2, b"z")
goods = [tp.eth_ip4_udp(5000, 53, b"abc"), tp.eth_ip4_tcp(40000, 443, 0x02), tp.eth_ip4_tcp(40000, 80, 0x18, b"GET / HTTP/1.1\r\n\r\n"),
         tp.eth_ip6_udp(5000, 53, b"x"), f[:12] + b"\x81\x00\x00\x05" + f[12:], eth_ip6_ext(b"hello"), eth_icmp4()]
for b in cases(rnd, goods, n(300), 6, n(1500), 160):
    if len(b) > 14 and rnd.random() < .5:
        b = b[:12] + rnd.choice([b"\x08\x00", b"\x86\xdd"]) + b[14:]
    emit("packet", b.hex(), pkt(b))

# ---- DNS
def dns(b):
    r = nw.parse_dns(b)
    if r is None:
        return None
    return {"id": r["id"], "qr": r["qr"], "rcode": r["rcode"], "questions": [list(q) for q in r["questions"]],
            "answers": [{"name": a["name"], "type": a["type"], "ttl": a["ttl"], "data": a["data"], "hints": a["hints"]}
                        for a in r["answers"]]}


v6 = socket.inet_pton(socket.AF_INET6, "2606:4700::1")
mx = struct.pack(">H", 10) + tp.dns_name("mail.example.org")
txt = bytes([5]) + b"hello" + bytes([3]) + b"you" + bytes([4]) + b"\xc3\xa9\xff\xfe"
srv = struct.pack(">HHH", 1, 2, 443) + tp.dns_name("sip.example.org")
https = (struct.pack(">H", 1) + b"\0" + struct.pack(">HH", 1, 6) + b"\x02h2\x02h3" + struct.pack(">HH", 4, 8)
         + socket.inet_aton("1.2.3.4") + socket.inet_aton("5.6.7.8") + struct.pack(">HH", 6, 16) + v6 + struct.pack(">HH", 5, 2) + b"xx")
goods = [
    tp.dns_msg("www.example.org", 1, [(5, 300, tp.dns_name("cdn.example.org")), (1, 60, socket.inet_aton("93.184.216.34"))]),
    tp.dns_msg("example.org", 28, [(28, 1, v6), (15, 1, mx), (16, 1, txt), (12, 1, tp.dns_name("x.y")), (33, 5, srv)]),
    tp.dns_msg("example.org", 65, [(65, 30, https), (41, 0, b"")]),
    tp.dns_msg("nope.example", 1, qr=False),
    tp.dns_msg("nope.example", 1, rcode=3),
    tp.dns_msg("Mixed.CASE.example", 999, [(999, 5, b"abc"), (1, 7, b"\1\2\3")]),
    tp.dns_msg("a.b", 255),
    b"\x12\x34\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00\xc0\x0c",
    struct.pack(">HHHHHH", 1, 0, 1, 0, 0, 0) + b"\xc0\x0c" + b"\0\1\0\1",
    b"\x00\x01\x81\x80\x00\x01\x00\x01\x00\x00\x00\x00" + b"\x03\xe9\xe9\xe9\x00\x00\x01\x00\x01" + b"\xc0\x0c\x00\x01\x00\x01\x00\x00\x00\x3c\x00\x04\x01\x02\x03\x04",
]
for b in cases(rnd, goods, n(400), 6, n(800), 300):
    emit("dns", b.hex(), dns(b))

# ---- TLS ClientHello
def hello(r):
    return None if r is None else {"sni": r["sni"], "alpn": r["alpn"], "ech": r["ech"]}


goods = [tp.client_hello("example.org", (b"h2", b"http/1.1")), tp.client_hello("public.example", ech=True),
         tp.client_hello(None), tp.client_hello("UPPER.Example.ORG", (b"\xffx",)), tp.client_hello("example.org", (b"h2",), ech=True)]
for b in cases(rnd, goods, n(400), 5, n(500), 200):
    emit("tls", b.hex(), hello(nw.parse_client_hello(b)))
    emit("tlsbare", b[5:].hex(), hello(nw.parse_client_hello(b[5:], record=False)))

# ---- HTTP
def http(r):
    return None if r is None else {"method": r["method"], "target": r["target"], "host": r["host"], "url": r["url"]}


goods = [b"GET /nm?x=1 HTTP/1.1\r\nHost: network-test.debian.org\r\nUser-Agent: x\r\nCookie: SECRET=abc\r\n\r\n",
         b"GET http://a.b/c HTTP/1.1\r\nHost: a.b\r\n\r\n", b"CONNECT a.b:443 HTTP/1.1\r\n\r\n",
         b"POST /up HTTP/1.0\r\nhOsT:   \xffweird.host  \r\n\r\nbody", b"HEAD / HTTP/1.1 \r\nHost:\r\n\r\n",
         b"PUT /" + b"a" * 2100 + b" HTTP/1.1\r\n\r\n", b"GET / HTTP/1.1\nHost: lf.only\n\n", b"OPTIONS * HTTP/1.1\r\n\r\n",
         b"DELETE /x HTTP/1.1\r\nHost: " + b"h" * 300 + b"\r\n\r\n", b"PATCH /p HTTP/1.2\r\n\r\n"]
for b in cases(rnd, goods, n(150), 4, n(200), 60):
    if rnd.random() < .3 and not b.startswith(nw.HTTP_METHODS):
        b = rnd.choice(nw.HTTP_METHODS) + b
    emit("http", b.hex(), http(nw.parse_http_request(b)))

# ---- QUIC Initial
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes  # noqa: E402
from cryptography.hazmat.primitives.ciphers.aead import AESGCM  # noqa: E402


def quic_initial(sni, alpn, dcid, pn, pad):
    key, iv, hp = nw.quic_keys(dcid)
    ch = tp.client_hello(sni, alpn)[5:]
    crypto = b"\x01\x00" + b"\x06\x00" + bytes([0x40 | (len(ch) >> 8), len(ch) & 255]) + ch
    plain = crypto + b"\0" * pad
    hdr = (bytes([0xC0 | (len(pn) - 1)]) + b"\0\0\0\1" + bytes([len(dcid)]) + dcid + b"\x00" + b"\x00"
           + (0x4000 | (len(pn) + len(plain) + 16)).to_bytes(2, "big") + pn)
    nonce = bytes(a ^ b for a, b in zip(iv, (b"\0" * 12 + pn)[-12:]))
    pkt_ = bytearray(hdr + AESGCM(key).encrypt(nonce, plain, hdr))
    pn_off = len(hdr) - len(pn)
    enc = Cipher(algorithms.AES(hp), modes.ECB()).encryptor()
    mask = enc.update(bytes(pkt_[pn_off + 4:pn_off + 20])) + enc.finalize()
    pkt_[0] ^= mask[0] & 0x0F
    for i in range(len(pn)):
        pkt_[pn_off + i] ^= mask[1 + i]
    return bytes(pkt_)


goods = [quic_initial("quic.example.org", (b"h3",), bytes(range(8)), b"\x00\x01", 1100),
         quic_initial("www.google.com", (b"h3", b"h3-29"), bytes(range(20)), b"\x07", 900),
         quic_initial(None, (), b"\xaa" * 4, b"\x00\x00\x00\x02", 300)]
for g in goods:
    emit("quic", g.hex(), hello(nw.parse_quic_initial(g)))
    for k in range(0, len(g), 37):
        emit("quic", g[:k].hex(), hello(nw.parse_quic_initial(g[:k])))
    for b in mutate(rnd, g, n(40), 2):
        emit("quic", b.hex(), hello(nw.parse_quic_initial(b)))
    for _ in range(n(40)):
        b = bytearray(g)
        b[rnd.randrange(1, 40)] = rnd.randrange(256)
        emit("quic", bytes(b).hex(), hello(nw.parse_quic_initial(bytes(b))))

# ---- scope of an address
ips = ["127.0.0.1", "::1", "10.1.2.3", "192.168.15.255", "224.0.0.251", "ff02::fb", "fe80::1", "fd00::1", "192.0.2.1",
       "100.64.0.1", "93.184.216.34", "2606:4700::1", "::ffff:10.0.0.1", "::ffff:8.8.8.8", "255.255.255.255", "0.0.0.0", "::",
       "192.0.0.9", "192.0.0.10", "192.0.0.170", "192.0.0.171", "2001:1::1", "2001:1::3", "2001:3::5", "2001:20::1", "2001:db8::1",
       "2002::1", "3fff::1", "64:ff9b:1::1", "64:ff9b::1", "100::1", "169.254.1.1", "172.31.255.255", "172.32.0.1", "240.0.0.1",
       "8.8.8.255", "10.0.0.255", "nonsense", "::ffff:192.168.1.255", "2001:4:112::1", "2001:30::9", "febf::1", "fec0::1"]
for _ in range(n(1500)):
    if rnd.random() < .5:
        ips.append(socket.inet_ntoa(rnd.randbytes(4)))
    else:
        ips.append(str(nw.ipaddress.IPv6Address(rnd.randbytes(16))) if rnd.random() < .5 else
                   str(nw.ipaddress.IPv6Address(rnd.choice([b"\x20\x01", b"\xfe\x80", b"\xff\x02", b"\xfc\x00", b"\0\0"]) + rnd.randbytes(14))))
for ip in ips:
    emit("scope", ip, netwatchd.scope_of(ip))

# ---- command-line redaction
argvs = [["curl", "--password", "hunter2", "-u", "a", "https://u:pw@h/x?token=abc&y=1", "API_KEY=zzz"],
         ["prog", "--Token", "t", "x", "secret=1", "Bearer=2", "keyword=3", "monkey=4", "xpassword=5", "pass_word=6"],
         ["ssh", "-i", "id", "user@host"], ["git", "clone", "https://user:tok@github.com/x.git", "ftp://a:b@c"],
         ["app", "--api-key", "K", "--auth", "A", "--cookie", "C", "-key", "k", "--password"], ["é=1", "çlé=2", "naïve token=7"],
         ["x" * 600], [], ["a\nb", "--pass\n", "v"]]
words = ["--password", "token=", "api_key=", "https://", "u:p@", "key", "-auth", "x", "=", "secret", "é", " ", "@", ":"]
for _ in range(n(300)):
    argvs.append(["".join(rnd.choice(words) for _ in range(rnd.randint(1, 4))) for _ in range(rnd.randint(1, 6))])
for a in argvs:
    emit("redact", a, nw.redact_cmd(a))

# ---- durations and configuration
for d in ["30d", "280ms", "2.5h", " 5 m ", "1w", "soon", "", "10", "1.", ".5s", "3x", "7d "]:
    emit("duration", d, nw.parse_duration(d))
for text in ["# c\nkeep 7d\nquiet a.org\nquiet b.org c.org\ninterfaces=wlp3s0\n", "interfaces\nloopback off\nkeep = 2w\n",
             "interfaces  lo  eth0\nlog-dir=/tmp/x\nkeep soon\nLOOPBACK=Yes\n", "interfaces =\nkeep=1d\nkeep=2d\n", ""]:
    path = os.path.join(os.environ.get("TMPDIR", "/tmp"), "nw-vec-%d.conf" % os.getpid())
    with open(path, "w") as fh:
        fh.write(text)
    nw.CONF_SYSTEM = path
    c = nw.load_conf(user=False)
    os.unlink(path)
    emit("conf", text, {"interfaces": c["interfaces"], "loopback": c["loopback"], "log_dir": c["log-dir"], "keep": c["keep"]})
