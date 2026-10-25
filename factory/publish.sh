#!/bin/bash
# Import finished builds (+ their sources) into the Carbonian repo and rsync it to the NAS.
set -e
. "$(dirname "$(readlink -f "$0")")/host.sh"
B=$BUILD_ROOT
export GNUPGHOME=$B/carbonian/gnupg
R=$B/carbonian/repo; W=$B/work; L=$B/logs/publish.log
for ch in $W/*_armhf.changes; do
  [ -e "$ch" ] || continue
  p=$(basename "$ch" | cut -d_ -f1)
  dsc=$(ls $B/src/$p/*.dsc 2>/dev/null | head -1)
  reprepro -b $R --ignore=wrongdistribution include carbonian-pi2 "$ch" >> $L 2>&1 && \
  { [ -n "$dsc" ] && reprepro -b $R includedsc carbonian-pi2 "$dsc" >> $L 2>&1 || true; } && \
  { mkdir -p $W/published; mv "$ch" $W/published/; echo "$(date +%H:%M:%S) publicado $p" >> $L; } || echo "$(date +%H:%M:%S) ERRO $p" >> $L
done
$CARBONIAN_SRC/website/stats.sh > /tmp/stats.json && rsync -a /tmp/stats.json "$NAS_HOST:${NAS_DIR%/*}/" >> $L 2>&1
rsync -a --delete $R/dists $R/pool $R/carbonian.asc $R/carbonian.gpg "$NAS_HOST:$NAS_DIR/" >> $L 2>&1
echo "$(date +%H:%M:%S) rsync ok: $(reprepro -b $R list carbonian-pi2 | wc -l) entradas" >> $L
