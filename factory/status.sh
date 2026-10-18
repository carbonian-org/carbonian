#!/bin/bash
# Build status: totals, running builds (last log line), recent results, load
B=/srv/build/logs; T=$B/times.tsv
q=$(wc -l < /srv/build/queue.txt 2>/dev/null || echo 0)
ok=$(awk -F'\t' '$2=="OK"' $T | wc -l); fail=$(awk -F'\t' '$2 ~ /FAIL/' $T | wc -l)
started=$(awk -F'\t' '$2=="start"{print $1}' $T | sort -u)
done_=$(awk -F'\t' '$2!="start"{print $1}' $T | sort -u)
running=$(comm -23 <(echo "$started") <(echo "$done_"))
echo "== total: $(wc -l < /srv/build/all-sources.txt) | OK: $ok | FALHA: $fail | rodando: $(echo "$running" | grep -c .)"
echo "== rodando"
for p in $running; do printf "  %-28s %s\n" "$p" "$(tail -1 $B/$p.log 2>/dev/null | cut -c1-90)"; done
echo "== últimos concluídos"
awk -F'\t' '$2!="start"' $T | tail -8 | column -t -s $'\t' | sed 's/^/  /'
echo "== carga: $(cut -d' ' -f1-3 /proc/loadavg) | mem livre: $(free -g | awk '/Mem/{print $7}')G | disco: $(df -h /srv/build | awk 'NR==2{print $3" usados"}')"
