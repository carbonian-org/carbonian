#!/bin/bash
# Prep-phase status: sources, build-dep simulations, mirror, python build
B=/srv/build
echo "fontes: $(ls $B/src/*/*.dsc 2>/dev/null | wc -l)/$(wc -l < $B/all-sources.txt)"
echo "simulações build-dep: $(ls $B/deps/sim 2>/dev/null | wc -l)/$(wc -l < $B/all-sources.txt)"
[ -f $B/deps/union.tsv ] && echo "união de deps: $(wc -l < $B/deps/union.tsv) pacotes"
echo "espelho local: $(ls $B/mirror/*.deb 2>/dev/null | wc -l) .deb"
echo "python3.13: $(grep python3.13 $B/logs/times.tsv | tail -1 | cut -f2-3) — $(tail -1 $B/logs/python3.13.log | cut -c1-90)"
echo "carga: $(cut -d' ' -f1-3 /proc/loadavg) | mem livre: $(free -g | awk '/Mem/{print $7}')G"
