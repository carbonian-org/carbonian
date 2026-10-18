#!/bin/sh
# Serve ~/carbonian/www (repo + build-deps mirror) on :8088, read-only, capped.
docker rm -f carbonian-repo >/dev/null 2>&1 || true
docker run -d --name carbonian-repo --restart unless-stopped --memory 128m --cpus 0.5 \
  -p 8088:80 -v ~/carbonian/www:/srv/www:ro -v ~/carbonian/nginx.conf:/etc/nginx/conf.d/default.conf:ro \
  nginx:1.27-alpine
