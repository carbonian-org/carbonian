#!/usr/bin/env python3
"""A read-only forwarder for the TEST factory: 127.0.0.1:8089 -> https://deb.carbonian.org (basic auth from apt's own
credentials file, read here and never printed). It stands in for the factory's local archive server."""
import base64, http.server, re, sys, urllib.request, urllib.error
txt = open('/etc/apt/auth.conf.d/carbonian.conf').read()
login = re.search(r'login\s+(\S+)', txt).group(1); pw = re.search(r'password\s+(\S+)', txt).group(1)
AUTH = 'Basic ' + base64.b64encode(f'{login}:{pw}'.encode()).decode()
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        req = urllib.request.Request('https://deb.carbonian.org' + self.path, headers={'Authorization': AUTH, 'User-Agent': 'Debian APT-HTTP/1.3 (3.0.3)'})
        try:
            r = urllib.request.urlopen(req, timeout=60); body = r.read(); self.send_response(200)
            self.send_header('Content-Length', str(len(body))); self.end_headers(); self.wfile.write(body)
        except urllib.error.HTTPError as e:
            self.send_response(e.code); self.end_headers()
http.server.ThreadingHTTPServer(('127.0.0.1', 8089), H).serve_forever()
