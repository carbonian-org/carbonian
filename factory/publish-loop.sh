#!/bin/bash
# Publish finished builds to the NAS every 5 minutes while builds are running
while pgrep -f 'queue-one.sh|build-one' >/dev/null; do /srv/build/publish.sh; sleep 300; done
/srv/build/publish.sh; echo "$(date +%H:%M:%S) fila terminou, loop encerrado" >> /srv/build/logs/publish.log
