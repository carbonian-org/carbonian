#!/bin/sh
# Serve the passkey test page on http://localhost:8765 (this machine only; WebAuthn accepts localhost without HTTPS).
cd "$(dirname "$0")" && exec python3 -m http.server 8765 --bind 127.0.0.1
