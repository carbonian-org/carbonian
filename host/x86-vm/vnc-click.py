#!/usr/bin/env python3
"""Click in the VM through QEMU's VNC server (absolute pointer = virtio-tablet).
usage: vnc-click.py X Y [X Y ...]   screen pixels; each pair is a left click."""
import socket, struct, sys, time
s = socket.create_connection(("127.0.0.1", 5926))
s.recv(12); s.sendall(b"RFB 003.008\n")
n = s.recv(1)[0]; types = s.recv(n)
assert 1 in types, "VNC needs security type None"
s.sendall(b"\x01"); assert struct.unpack(">I", s.recv(4))[0] == 0
s.sendall(b"\x01")                      # ClientInit: shared
hdr = s.recv(24); s.recv(struct.unpack(">I", hdr[20:24])[0])
# SetEncodings: raw + QEMU pointer-type-change, so QEMU sends absolute (tablet) motion
s.sendall(struct.pack(">BxHii", 2, 2, 0, -257)); time.sleep(0.2)
def ptr(mask, x, y): s.sendall(struct.pack(">BBHH", 5, mask, x, y))
a = list(map(int, sys.argv[1:]))
for x, y in zip(a[::2], a[1::2]):
    ptr(0, x, y); time.sleep(0.15); ptr(1, x, y); time.sleep(0.1); ptr(0, x, y); time.sleep(0.5)
s.close()
