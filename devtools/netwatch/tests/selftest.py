#!/usr/bin/python3
"""Live self-test of carbonian-netwatch on this machine. Needs the monitor installed
(install.sh) and sudo; it starts and stops the service, and makes a few ordinary requests
to example.org and debian.org (dig, curl, getent) plus one UDP packet to 192.0.2.1 (TEST-NET).
A missing tool (dig, curl, nc) skips its checks. The service is stopped at the end, also
after a failure, unless it was already running before the test.
Run: python3 devtools/netwatch/tests/selftest.py [--apt]"""
import atexit
import json
import os
import shutil
import socket
import subprocess
import sys
import time

sys.path.insert(0, "/usr/local/lib/carbonian-netwatch")
import netwatchlib as nw  # noqa: E402

LOG = "/var/log/carbonian-netwatch"
ok = bad = skipped = 0
have = {t: shutil.which(t) is not None for t in ("dig", "curl", "nc")}


def check(label, cond, detail=""):
    global ok, bad
    print("%s  %s %s" % ("PASS" if cond else "FAIL", label, detail))
    ok, bad = (ok + 1, bad) if cond else (ok, bad + 1)


def need(tool, label):
    """True when the tool is on the PATH; otherwise the check is reported as skipped."""
    global skipped
    if not have[tool]:
        print("SKIP  %s (no %s)" % (label, tool))
        skipped += 1
    return have[tool]


def run(*a, **k):
    return subprocess.run(a, capture_output=True, text=True, **k)


def events(t0):
    return list(nw.read_events(LOG, t0))


def pn(e):
    return (e.get("proc") or {}).get("name")


was_active = run("systemctl", "is-active", "carbonian-netwatch").stdout.strip() == "active"
if not was_active:
    atexit.register(run, "sudo", "systemctl", "stop", "carbonian-netwatch")
run("sudo", "systemctl", "start", "carbonian-netwatch")
time.sleep(1.5)
if not os.access(LOG, os.R_OK | os.X_OK):
    sys.exit("%s is not readable (root:adm 750): join the adm group or run the test with sudo" % LOG)
check("service active", run("systemctl", "is-active", "carbonian-netwatch").stdout.strip() == "active")
run("carbonian-netwatch", "mark", "selftest begin")
t0 = time.time() - 0.5

# 1 dig
if have["dig"]:
    run("dig", "example.org", "A", "+tries=1")
# 2/3 curl
if have["curl"]:
    run("curl", "-s", "-o", "/dev/null", "-m", "10", "http://example.org/")
    run("curl", "-s", "-o", "/dev/null", "-m", "10", "https://example.org/")
# 4 getent
run("getent", "hosts", "debian.org")
# 5 a 50 ms connection to a local listener (nc), and a connect-and-close
if have["nc"]:
    srv = subprocess.Popen(["nc", "-l", "127.0.0.1", "39002"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.4)
    run("sh", "-c", "(sleep 0.05; echo hi) | nc -q0 -w1 127.0.0.1 39002")
    srv.terminate()
    srv2 = subprocess.Popen(["nc", "-l", "127.0.0.1", "39003"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.4)
    s = socket.create_connection(("127.0.0.1", 39003))
    s.close()  # open and close at once
    srv2.terminate()
# 6 UDP 443 to a documentation address (nothing answers)
u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
u.sendto(b"\xc0\0\0\0\1" + os.urandom(1195), ("192.0.2.1", 443))
time.sleep(0.5)  # a real QUIC client keeps its socket; an instant close is a stated blind spot
u.close()
u2 = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
u2.sendto(b"x" * 20, ("192.0.2.2", 443))
u2.close()  # sent and closed at once: process may be unresolved
# 7 malformed packets: garbage to port 53, a TLS-looking junk stream, a truncated DNS message
g = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
for blob in (os.urandom(40), b"\x12\x34\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00\xc0\x0c", b"\xff" * 700):
    g.sendto(blob, ("127.0.0.1", 53))
    g.sendto(blob, ("192.0.2.1", 53))
g.close()
if have["nc"]:
    srv3 = subprocess.Popen(["nc", "-l", "127.0.0.1", "39004"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.4)
    c = socket.create_connection(("127.0.0.1", 39004))
    c.sendall(b"\x16\x03\x01\x00\xff\x01\x00\x00\xfb" + os.urandom(60))
    c.sendall(b"GET /" + os.urandom(30) + b" HTTP/1.1\r\n\r\n")
    c.close()
    srv3.terminate()
time.sleep(1.5)
ev = events(t0)

if need("dig", "dig: dns_query and dns_answer"):
    q = [e for e in ev if e["ev"] == "dns_query" and e["qname"] == "example.org"]
    check("dig: dns_query with process dig", any(pn(e) == "dig" for e in q), [pn(e) for e in q])
    a = [e for e in ev if e["ev"] == "dns_answer" and e["qname"] == "example.org" and pn(e) == "dig"]
    check("dig: dns_answer with A records and process", bool(a) and any(x["type"] == "A" for x in a[0]["answers"]))
if need("curl", "curl: http request, conn, https SNI"):
    h = [e for e in ev if e["ev"] == "http" and e.get("host") == "example.org"]
    check("curl http: request line and Host, process curl", bool(h) and pn(h[0]) == "curl", h[0]["url"] if h else "")
    hc = [e for e in ev if e["ev"] == "conn" and e.get("name") == "example.org" and e["dport"] == 80]
    check("curl http: conn with pid/cmdline/name", bool(hc) and hc[0]["proc"]["cmd"].startswith("curl"), hc[0]["proc"]["cmd"] if hc else "")
    t = [e for e in ev if e["ev"] == "tls" and e.get("sni") == "example.org"]
    check("curl https: SNI example.org, process curl", bool(t) and pn(t[0]) == "curl")
g = [e for e in ev if e["ev"] == "dns_query" and e["qname"] == "debian.org"]
check("getent: dns_query with process getent", any(pn(e) == "getent" for e in g), [pn(e) for e in g])
if need("nc", "nc: 50 ms connection, connect+close at once"):
    n1 = [e for e in ev if e["ev"] == "conn" and e["dport"] == 39002]
    check("nc 50 ms connection: conn with process nc", bool(n1) and pn(n1[0]) == "nc", pn(n1[0]) if n1 else "missing")
    n2 = [e for e in ev if e["ev"] == "conn" and e["dport"] == 39003]
    check("connect+close at once: conn event exists", bool(n2), "process=%s" % (pn(n2[0]) if n2 else None))
    print("      (attribution of a socket that lives for microseconds is best effort)")
u = [e for e in ev if e["ev"] == "conn" and e.get("dst") == "192.0.2.1" and e["dport"] == 443]
check("UDP 443: conn event, proto udp, process python3", bool(u) and u[0]["proto"] == "udp" and pn(u[0]) in ("selftest.py", "python3"), pn(u[0]) if u else "missing")
u2e = [e for e in ev if e["ev"] == "conn" and e.get("dst") == "192.0.2.2"]
check("UDP sent and closed at once: conn event exists", bool(u2e), "process=%s" % (pn(u2e[0]) if u2e else None))
check("malformed packets: monitor still running", run("systemctl", "is-active", "carbonian-netwatch").stdout.strip() == "active")
check("malformed packets: no error events", not [e for e in ev if e["ev"] == "error"], [e for e in ev if e["ev"] == "error"][:1])
if need("curl", "still logging after the malformed packets"):
    run("curl", "-s", "-o", "/dev/null", "-m", "10", "http://example.com/")
    time.sleep(1)
    check("still logging after the malformed packets", any(e["ev"] == "http" and e.get("host") == "example.com" for e in events(t0)))
today = os.path.join(LOG, time.strftime("%Y-%m-%d") + ".jsonl")
raw = open(today).read() if os.access(today, os.R_OK) else ""
check("log never holds a payload marker or header names", "Cookie" not in raw and "User-Agent" not in raw)
st = os.stat(today) if os.path.exists(today) else None
check("log mode 640 root:adm", st is not None and oct(st.st_mode & 0o777) == "0o640" and st.st_uid == 0, "" if st else "no log for today")

if "--apt" in sys.argv:
    run("carbonian-netwatch", "mark", "apt-get update begins")
    t1 = time.time()
    r = run("sudo", "apt-get", "update")
    time.sleep(1.5)
    pe = [e for e in events(t1) if e["ev"] in ("conn", "dns_query", "tls", "http")]
    seen = {}
    for e in pe:
        seen.setdefault(pn(e) or "?", set()).add(e.get("qname") or e.get("sni") or e.get("host") or e.get("name") or e.get("dst"))
    print("apt-get update exit", r.returncode, "->", {k: sorted(v) for k, v in seen.items()})

run("carbonian-netwatch", "mark", "selftest end")
print("\n%d passed, %d failed" % (ok, bad) + (", %d skipped" % skipped if skipped else ""))
sys.exit(1 if bad else 0)
