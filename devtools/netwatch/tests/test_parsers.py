#!/usr/bin/python3
"""Unit tests of the pure parts of carbonian-netwatch, with canned packets.
Run: python3 devtools/netwatch/tests/test_parsers.py"""
import hashlib
import hmac
import os
import random
import socket
import struct
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import netwatchlib as nw  # noqa: E402


def dns_name(n):
    return b"".join(bytes([len(x)]) + x.encode() for x in n.rstrip(".").split(".")) + b"\0"


def dns_msg(qname, qtype, answers=(), qr=True, tid=0x1234, rcode=0):
    flags = (0x8000 if qr else 0) | 0x0100 | rcode
    m = struct.pack(">HHHHHH", tid, flags, 1, len(answers), 0, 0) + dns_name(qname) + struct.pack(">HH", qtype, 1)
    for rtype, ttl, rdata in answers:
        m += b"\xc0\x0c" + struct.pack(">HHIH", rtype, 1, ttl, len(rdata)) + rdata
    return m


def eth_ip4_udp(sport, dport, payload, src="10.0.0.2", dst="10.0.0.1"):
    udp = struct.pack(">HHHH", sport, dport, 8 + len(payload), 0) + payload
    ip = struct.pack(">BBHHHBBH4s4s", 0x45, 0, 20 + len(udp), 1, 0, 64, 17, 0, socket.inet_aton(src), socket.inet_aton(dst))
    return b"\0" * 12 + b"\x08\x00" + ip + udp


def eth_ip4_tcp(sport, dport, flags, payload=b"", src="10.0.0.2", dst="93.184.216.34"):
    tcp = struct.pack(">HHIIBBHHH", sport, dport, 1, 0, 5 << 4, flags, 65535, 0, 0) + payload
    ip = struct.pack(">BBHHHBBH4s4s", 0x45, 0, 20 + len(tcp), 1, 0, 64, 6, 0, socket.inet_aton(src), socket.inet_aton(dst))
    return b"\0" * 12 + b"\x08\x00" + ip + tcp


def eth_ip6_udp(sport, dport, payload):
    udp = struct.pack(">HHHH", sport, dport, 8 + len(payload), 0) + payload
    ip = struct.pack(">IHBB16s16s", 6 << 28, len(udp), 17, 64, socket.inet_pton(socket.AF_INET6, "fd00::2"),
                     socket.inet_pton(socket.AF_INET6, "fd00::1"))
    return b"\0" * 12 + b"\x86\xdd" + ip + udp


def client_hello(sni, alpn=(b"h2",), ech=False):
    ext = b""
    if sni:
        n = sni.encode()
        ext += struct.pack(">HH", 0, len(n) + 5) + struct.pack(">HBH", len(n) + 3, 0, len(n)) + n
    if alpn:
        al = b"".join(bytes([len(a)]) + a for a in alpn)
        ext += struct.pack(">HHH", 16, len(al) + 2, len(al)) + al
    if ech:
        ext += struct.pack(">HH", 0xFE0D, 4) + b"\0\0\0\0"
    body = b"\x03\x03" + b"\0" * 32 + b"\0" + struct.pack(">H", 4) + b"\x13\x01\x13\x02" + b"\x01\x00" + struct.pack(">H", len(ext)) + ext
    hs = b"\x01" + len(body).to_bytes(3, "big") + body
    return b"\x16\x03\x01" + struct.pack(">H", len(hs)) + hs


class DNS(unittest.TestCase):
    def test_a_and_cname(self):
        cn = dns_name("cdn.example.org")
        m = dns_msg("www.example.org", 1, [(5, 300, cn), (1, 60, socket.inet_aton("93.184.216.34"))])
        r = nw.parse_dns(m)
        self.assertTrue(r["qr"])
        self.assertEqual(r["questions"], [("www.example.org", "A")])
        self.assertEqual(r["answers"][0]["type"], "CNAME")
        self.assertEqual(r["answers"][0]["data"], "cdn.example.org")
        self.assertEqual(r["answers"][1]["data"], "93.184.216.34")
        self.assertEqual(r["answers"][1]["ttl"], 60)

    def test_aaaa_mx_txt_ptr(self):
        v6 = socket.inet_pton(socket.AF_INET6, "2606:4700::1")
        mx = struct.pack(">H", 10) + dns_name("mail.example.org")
        txt = bytes([5]) + b"hello" + bytes([3]) + b"you"
        r = nw.parse_dns(dns_msg("example.org", 28, [(28, 1, v6), (15, 1, mx), (16, 1, txt), (12, 1, dns_name("x.y"))]))
        self.assertEqual([a["data"] for a in r["answers"]], ["2606:4700::1", "10 mail.example.org", "hello you", "x.y"])

    def test_https_rr(self):
        rd = struct.pack(">H", 1) + b"\0" + struct.pack(">HH", 1, 6) + b"\x02h2\x02h3" + struct.pack(">HH", 4, 4) + socket.inet_aton("1.2.3.4") + struct.pack(">HH", 5, 2) + b"xx"
        r = nw.parse_dns(dns_msg("example.org", 65, [(65, 30, rd)]))
        a = r["answers"][0]
        self.assertEqual(a["type"], "HTTPS")
        self.assertIn("alpn=h2,h3", a["data"])
        self.assertIn("ech", a["data"])
        self.assertEqual(a["hints"], ["1.2.3.4"])

    def test_query_and_nxdomain(self):
        q = nw.parse_dns(dns_msg("nope.example", 1, qr=False))
        self.assertFalse(q["qr"])
        self.assertEqual(nw.parse_dns(dns_msg("nope.example", 1, rcode=3))["rcode"], "NXDOMAIN")

    def test_unknown_type(self):
        r = nw.parse_dns(dns_msg("example.org", 999, [(999, 5, b"abc")]))
        self.assertEqual(r["answers"][0]["type"], "TYPE999")

    def test_malformed(self):
        good = dns_msg("example.org", 1, [(1, 60, socket.inet_aton("1.2.3.4"))])
        self.assertIsNone(nw.parse_dns(b""))
        self.assertIsNone(nw.parse_dns(good[:5]))
        for n in range(12, len(good)):
            nw.parse_dns(good[:n])  # must not raise
        loop = struct.pack(">HHHHHH", 1, 0, 1, 0, 0, 0) + b"\xc0\x0c" + b"\0\1\0\1"  # pointer to itself
        self.assertIsNone(nw.parse_dns(loop))
        huge = struct.pack(">HHHHHH", 1, 0x8000, 60000, 60000, 0, 0)
        self.assertIsNone(nw.parse_dns(huge))
        self.assertIsNone(nw.parse_dns(b"\xff" * 300))

    def test_fuzz(self):
        rnd = random.Random(1)
        good = dns_msg("example.org", 1, [(1, 60, socket.inet_aton("1.2.3.4"))])
        for _ in range(3000):
            b = bytearray(good)
            for _ in range(rnd.randint(1, 6)):
                b[rnd.randrange(len(b))] = rnd.randrange(256)
            nw.parse_dns(bytes(b))


class TLS(unittest.TestCase):
    def test_sni(self):
        r = nw.parse_client_hello(client_hello("example.org", (b"h2", b"http/1.1")))
        self.assertEqual(r["sni"], "example.org")
        self.assertEqual(r["alpn"], ["h2", "http/1.1"])
        self.assertFalse(r["ech"])

    def test_ech_flag(self):
        self.assertTrue(nw.parse_client_hello(client_hello("public.example", ech=True))["ech"])

    def test_no_sni(self):
        self.assertIsNone(nw.parse_client_hello(client_hello(None))["sni"])

    def test_truncated_still_gives_sni(self):
        ch = client_hello("example.org", (b"h2",), ech=True)
        r = nw.parse_client_hello(ch[:-6])
        self.assertEqual(r["sni"], "example.org")

    def test_not_tls(self):
        self.assertIsNone(nw.parse_client_hello(b"GET / HTTP/1.1\r\n"))
        self.assertIsNone(nw.parse_client_hello(b"\x16\x03\x01\x00\x05\x02\x00\x00\x01\x00"))  # ServerHello type
        self.assertIsNone(nw.parse_client_hello(b""))

    def test_malformed_and_fuzz(self):
        ch = client_hello("example.org")
        for n in range(len(ch)):
            nw.parse_client_hello(ch[:n])
        rnd = random.Random(2)
        for _ in range(3000):
            b = bytearray(ch)
            for _ in range(rnd.randint(1, 5)):
                b[rnd.randrange(len(b))] = rnd.randrange(256)
            nw.parse_client_hello(bytes(b))


class HTTP(unittest.TestCase):
    def test_request(self):
        r = nw.parse_http_request(b"GET /nm?x=1 HTTP/1.1\r\nHost: network-test.debian.org\r\nUser-Agent: x\r\nCookie: SECRET=abc\r\n\r\n")
        self.assertEqual(r["method"], "GET")
        self.assertEqual(r["host"], "network-test.debian.org")
        self.assertEqual(r["url"], "http://network-test.debian.org/nm?x=1")
        self.assertNotIn("SECRET", str(r))

    def test_absolute_form_and_connect(self):
        self.assertEqual(nw.parse_http_request(b"GET http://a.b/c HTTP/1.1\r\nHost: a.b\r\n\r\n")["url"], "http://a.b/c")
        self.assertEqual(nw.parse_http_request(b"CONNECT a.b:443 HTTP/1.1\r\n\r\n")["url"], "connect://a.b:443")

    def test_not_http(self):
        for x in (b"", b"\x16\x03\x01", b"GET", b"GET / FTP/1\r\n", b"GET \xff\xfe HTTP/1.1\r\n", b"HELLO / HTTP/1.1\r\n"):
            self.assertIsNone(nw.parse_http_request(x))


class Packets(unittest.TestCase):
    def test_udp4(self):
        p = nw.parse_packet(eth_ip4_udp(5000, 53, b"abc"))
        self.assertEqual((p.proto, p.src, p.dst, p.sport, p.dport, p.payload), ("udp", "10.0.0.2", "10.0.0.1", 5000, 53, b"abc"))

    def test_tcp_syn(self):
        p = nw.parse_packet(eth_ip4_tcp(40000, 443, 0x02))
        self.assertEqual((p.proto, p.dport, p.flags), ("tcp", 443, 2))

    def test_udp6(self):
        p = nw.parse_packet(eth_ip6_udp(5000, 53, b"x"))
        self.assertEqual((p.ver, p.src, p.dst), (6, "fd00::2", "fd00::1"))

    def test_vlan(self):
        f = eth_ip4_udp(1, 2, b"z")
        v = f[:12] + b"\x81\x00\x00\x05" + f[12:]
        self.assertEqual(nw.parse_packet(v).dport, 2)

    def test_garbage_never_raises(self):
        rnd = random.Random(3)
        good = eth_ip4_tcp(1, 2, 2, b"hello")
        for n in range(len(good)):
            nw.parse_packet(good[:n])
        for _ in range(5000):
            b = bytearray(rnd.randbytes(rnd.randint(0, 120)))
            if len(b) > 14 and rnd.random() < .7:
                b[12:14] = rnd.choice([b"\x08\x00", b"\x86\xdd"])
            nw.parse_packet(bytes(b))

    def test_fragment_ignored(self):
        f = bytearray(eth_ip4_udp(1, 2, b"z"))
        f[14 + 6:14 + 8] = b"\x00\x08"
        self.assertIsNone(nw.parse_packet(bytes(f)))


class Quic(unittest.TestCase):
    @unittest.skipUnless(nw.HAVE_CRYPTO, "python3-cryptography missing")
    def test_initial_roundtrip(self):
        from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
        from cryptography.hazmat.primitives.ciphers.aead import AESGCM
        dcid = bytes(range(8))
        key, iv, hp = nw.quic_keys(dcid)
        ch = client_hello("quic.example.org", (b"h3",))[5:]
        crypto = b"\x06\x00" + bytes([0x40 | (len(ch) >> 8), len(ch) & 255]) + ch
        plain = crypto + b"\0" * (1200 - len(crypto) - 40)
        pn = b"\x00\x01"
        hdr = bytes([0xC1]) + b"\0\0\0\1" + bytes([8]) + dcid + b"\x00" + b"\x00" + (0x4000 | (len(pn) + len(plain) + 16)).to_bytes(2, "big") + pn
        nonce = bytes(a ^ b for a, b in zip(iv, b"\0" * 10 + pn))
        ct = AESGCM(key).encrypt(nonce, plain, hdr)
        pkt = bytearray(hdr + ct)
        pn_off = len(hdr) - 2
        enc = Cipher(algorithms.AES(hp), modes.ECB()).encryptor()
        mask = enc.update(bytes(pkt[pn_off + 4:pn_off + 20])) + enc.finalize()
        pkt[0] ^= mask[0] & 0x0F
        pkt[pn_off] ^= mask[1]
        pkt[pn_off + 1] ^= mask[2]
        r = nw.parse_quic_initial(bytes(pkt))
        self.assertEqual(r["sni"], "quic.example.org")
        self.assertEqual(r["alpn"], ["h3"])

    def test_not_quic(self):
        self.assertIsNone(nw.parse_quic_initial(b"\x00" * 200))
        self.assertIsNone(nw.parse_quic_initial(b""))
        self.assertIsNone(nw.parse_quic_initial(b"\xc0\0\0\0\1" + b"\xff" * 200))


class Misc(unittest.TestCase):
    def test_redact(self):
        s = nw.redact_cmd(["curl", "--password", "hunter2", "-u", "a", "https://u:pw@h/x?token=abc&y=1", "API_KEY=zzz"])
        for secret in ("hunter2", "pw@", "abc", "zzz"):
            self.assertNotIn(secret, s)

    def test_conf(self):
        import tempfile
        with tempfile.NamedTemporaryFile("w", suffix=".conf", delete=False) as f:
            f.write("# c\nkeep 7d\nquiet a.org\nquiet b.org c.org\ninterfaces=wlp3s0\n")
        r = nw.read_conf([f.name])
        os.unlink(f.name)
        self.assertEqual(r["keep"], ["7d"])
        self.assertEqual(r["quiet"], ["a.org", "b.org c.org"])
        self.assertEqual(r["interfaces"], ["wlp3s0"])
        self.assertEqual(nw.parse_duration("30d"), 30 * 86400)
        self.assertEqual(nw.parse_duration("280ms"), 0.28)
        self.assertIsNone(nw.parse_duration("soon"))

    def test_name_matches(self):
        self.assertTrue(nw.name_matches("deb.debian.org", ["debian.org"]))
        self.assertFalse(nw.name_matches("evildebian.org", ["debian.org"]))
        self.assertTrue(nw.name_matches("a.b.org", ["*.b.org"]))
        self.assertFalse(nw.name_matches("b.org", ["*.b.org"]))

    def test_when(self):
        self.assertEqual(nw.parse_when("2h", now=10000), 10000 - 7200)
        with self.assertRaises(ValueError):
            nw.parse_when("whenever")


if __name__ == "__main__":
    unittest.main(verbosity=1)
