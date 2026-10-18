#!/bin/bash
# Append mirror download progress every 5s until the download finishes
L=/srv/build/logs/mirror-progress.log; n=$(wc -l < /srv/build/deps/union.tsv)
while :; do
  c=$(ls /srv/build/mirror/*.deb 2>/dev/null | wc -l)
  echo "$(date +%H:%M:%S)  .deb ${c}/${n}  $(du -sh /srv/build/mirror | cut -f1)  procs apt: $(pgrep -fc 'apt-get download')" >> $L
  pgrep -f 'apt-get download' >/dev/null || { echo "$(date +%H:%M:%S)  download terminou" >> $L; break; }
  sleep 5
done
