#!/bin/sh
# Serve the passkey test page and a small relying party (it verifies the signatures) on http://localhost:8765, this machine only.
cd "$(dirname "$0")" && exec python3 ./serve.py
