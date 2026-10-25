#!/bin/bash
# Re-run failed packages (one at a time) through queue-one.sh
for p in "$@"; do sed -i "/^$p\t/d" /srv/build/logs/times.tsv; rm -rf /srv/build/locks/$p; /srv/build/queue-one.sh $p; done
