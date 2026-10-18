#!/bin/bash
# Import finished builds (+ their sources) into the Carbonian repo and rsync it to the NAS.
set -e
export GNUPGHOME=/srv/build/carbonian/gnupg
R=/srv/build/carbonian/repo; W=/srv/build/work; L=/srv/build/logs/publish.log
for ch in $W/*_armhf.changes; do
  [ -e "$ch" ] || continue
  p=$(basename "$ch" | cut -d_ -f1)
  dsc=$(ls /srv/build/src/$p/*.dsc 2>/dev/null | head -1)
  reprepro -b $R --ignore=wrongdistribution include carbonian-pi2 "$ch" >> $L 2>&1 && \
  { [ -n "$dsc" ] && reprepro -b $R includedsc carbonian-pi2 "$dsc" >> $L 2>&1 || true; } && \
  { mkdir -p $W/published; mv "$ch" $W/published/; echo "$(date +%H:%M:%S) publicado $p" >> $L; } || echo "$(date +%H:%M:%S) ERRO $p" >> $L
done
$HOME/src/website/stats.sh > /tmp/stats.json && rsync -a /tmp/stats.json carbonian-nas:carbonian/www/ >> $L 2>&1
rsync -a --delete $R/dists $R/pool $R/carbonian.asc $R/carbonian.gpg carbonian-nas:carbonian/www/carbonian/ >> $L 2>&1
echo "$(date +%H:%M:%S) rsync ok: $(reprepro -b $R list carbonian-pi2 | wc -l) entradas" >> $L
