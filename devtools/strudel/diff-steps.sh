#!/bin/sh
# The step count of every program of tests/exprs.txt through this crate and through the JavaScript engine: must be the same.
#   STRUDEL_JS=~/dev/strudel-tui sh devtools/strudel/diff-steps.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
js=${STRUDEL_JS:-$HOME/dev/strudel-tui}
bin=${STRUDEL_BIN:-$here/../../target/debug/carbonian-strudel}
cp "$here/tests/js-query.mjs" "$js/js-query.mjs"
fail=0; n=0
while IFS= read -r expr; do
    [ -z "$expr" ] && continue
    n=$((n+1))
    a=$(STRUDEL_STEPS=1 "$bin" query "$expr" 0 1 2>&1 | grep '^steps:')
    b=$(cd "$js" && STRUDEL_STEPS=1 node js-query.mjs "$expr" 0 1 2>/dev/null | grep '^steps:')
    if [ "$a" != "$b" ]; then
        fail=$((fail+1))
        echo "STEPS: $expr    ours[$a] js[$b]"
    fi
done < "$here/tests/exprs.txt"
echo "$n programs, $fail with other steps"
[ "$fail" = 0 ]
