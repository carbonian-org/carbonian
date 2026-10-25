#!/bin/bash
# the TEST factory: the native sources of sync.sh, built for x86 only, nothing published
export CARBONIAN_FACTORY_CONF=/home/orian/factory-test.conf
cd /home/orian/dev/carbonian
for rd in shell/notify shell/tray shell/gears carbonian/devtools; do
  repo=${rd%%/*}; dir=${rd#*/}
  w=$(mktemp -d /srv/build/tmp/dsc.XXXX); git -C $repo archive HEAD $dir | tar x -C $w
  ( cd $w/$dir && dpkg-source -b . >/dev/null 2>&1 ) || { echo "$rd: dpkg-source FAILED"; continue; }
  dsc=$(ls $w/*.dsc); s=$(date +%s)
  if carbonian/factory/build.sh x86 $dsc >/srv/build/logs/test-$(basename $rd).out 2>&1; then echo "$rd: OK $(( $(date +%s)-s )) s $(basename $dsc)"; else echo "$rd: FAILED (see /srv/build/logs/test-$(basename $rd).out)"; fi
done
