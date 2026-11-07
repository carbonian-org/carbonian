#!/bin/sh
# Differential test: every program of tests/exprs.txt through this crate and through the JavaScript engine of
# a Strudel checkout, over a few cycles, must give the same events.
#   STRUDEL_JS=~/dev/strudel-tui sh devtools/strudel/diff.sh      (a directory with node_modules/@strudel linked to the
#   checkout's packages: see tests/README)
set -u
here=$(cd "$(dirname "$0")" && pwd)
js=${STRUDEL_JS:-$HOME/dev/strudel-tui}
bin=${STRUDEL_BIN:-$here/../../target/debug/carbonian-strudel}
cp "$here/tests/js-query.mjs" "$js/js-query.mjs"   # node resolves @strudel from where the script is
fail=0; n=0
while IFS= read -r expr; do
    [ -z "$expr" ] && continue
    n=$((n+1))
    a=$("$bin" query "$expr" 0 3 2>&1 | sort)
    b=$(cd "$js" && node js-query.mjs "$expr" 0 3 2>/dev/null | grep -v "window\|loaded\|\[warn\]" | sort)
    if [ "$a" != "$b" ]; then
        fail=$((fail+1))
        echo "DIFF: $expr"
        printf '%s\n' "$a" > /tmp/strudel-rs.txt; printf '%s\n' "$b" > /tmp/strudel-js.txt
        diff /tmp/strudel-rs.txt /tmp/strudel-js.txt | head -6
    fi
done < "$here/tests/exprs.txt"
echo "$n programs, $fail different"
[ "$fail" = 0 ]
