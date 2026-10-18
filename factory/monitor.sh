#!/bin/bash
# Carbonian live monitor: build queue, failures, published repo, Pi adoption. Refreshes every 10s.
B=/srv/build; R=$B/carbonian/repo
while :; do
  T=$B/logs/times.tsv
  last=$(awk -F'\t' '{l[$1]=$2"\t"$3"\t"$5} END{for(k in l) print k"\t"l[k]}' $T)
  ok=$(echo "$last" | awk -F'\t' '$2=="OK"' | wc -l); fail=$(echo "$last" | awk -F'\t' '$2 ~ /FAIL/' | wc -l)
  run=$(echo "$last" | awk -F'\t' '$2=="start"{print $1}')
  total=$(wc -l < $B/all-sources.txt); todo=$(( total - $(ls $B/locks | wc -l) ))
  pub_src=$(reprepro -b $R list carbonian-pi2 2>/dev/null | grep -c source); pub_bin=$(reprepro -b $R list carbonian-pi2 2>/dev/null | grep -c armhf)
  pi=$(ssh -n -o BatchMode=yes -o ConnectTimeout=3 carbonian-pi "dpkg-query -W -f='\${Version}\n' | grep -c carbonian" 2>/dev/null || echo '?')
  clear
  printf '\033[1mCARBONIAN\033[0m  %s   carga %s   RAM livre %sG   disco %s\n\n' "$(date +%H:%M:%S)" "$(cut -d' ' -f1 /proc/loadavg)" "$(free -g | awk '/Mem/{print $7}')" "$(df -h /srv/build | awk 'NR==2{print $3}')"
  read pct mbd mbt < <(python3 /srv/build/progress.py); bar=$(printf '%*s' $((pct/2)) '' | tr ' ' '#'); printf 'build   [%-50s] %3d%% do codigo (%s de %s MB)
' "$bar" $pct $mbd $mbt
  printf '        OK %-4s  FALHA %-4s  rodando %-3s  na fila %-4s  (total %s)\n' $ok $fail "$(echo "$run" | grep -c .)" $todo $total
  printf 'repo    %s fontes / %s binários publicados no NAS\n' $pub_src $pub_bin
  printf 'pi      %s pacotes Carbonian instalados\n\n' "$pi"
  echo "rodando:"; for p in $run; do printf '  %-22s %s\n' "$p" "$(tail -1 $B/logs/$p.log 2>/dev/null | tr -d '\r' | cut -c1-80)"; done
  echo; echo "falhas (estado atual):"; echo "$last" | awk -F'\t' '$2 ~ /FAIL/{printf "  %-22s %s %s\n", $1, $3, $4}'
  echo; echo "últimos OK:"; awk -F'\t' '$2=="OK"{print $1}' $T | tail -6 | tr '\n' ' '; echo
  sleep 10
done
