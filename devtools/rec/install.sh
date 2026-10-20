#!/bin/sh
set -e
cd "$(dirname "$0")"
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq ffmpeg intel-media-va-driver vainfo >/dev/null
install -m755 init-rec rec-loop rec-save /usr/lib/carbonian/
install -m755 carbonian-rec /usr/local/bin/
install -m644 carbonian-rec-save.service /etc/systemd/system/
systemctl daemon-reload
echo installed
