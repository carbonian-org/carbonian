#!/bin/sh
# carbonian-nb --save for each kernel (Python, R, Julia): makes a small notebook (text, a figure, an error), runs it with --save, validates the
# result with nbformat, and checks --last, the refusal of --last --save (exit 2) and of a read-only file (exit 1). Needs python3-nbformat; R and Julia
# are skipped when not installed. Usage: test-save.sh   (uses carbonian-nb from the PATH)
set -u
d=$(mktemp -d "${TMPDIR:-/tmp}/save-test.XXXXXX"); cd "$d" || exit 1
trap 'rm -rf "$d"' EXIT
python3 - <<'PY'
import nbformat as nbf
def mk(name, lang, kname, cells):
    nb = nbf.v4.new_notebook()
    nb.metadata['kernelspec'] = {'display_name': lang, 'language': lang.lower(), 'name': kname}
    nb.cells = [nbf.v4.new_markdown_cell('# ' + lang)] + [nbf.v4.new_code_cell(c) for c in cells]
    nbf.write(nb, name)
mk('py.ipynb', 'Python', 'python3', ['print("hi")\n1 + 1', 'import matplotlib.pyplot as plt\nplt.plot([1,2,3])\nplt.show()', 'undefined_name + 1'])
mk('r.ipynb', 'R', 'ir', ['cat("hi\\n"); 6 * 7', 'plot(1:10)', 'stop("on purpose")'])
mk('jl.ipynb', 'Julia', 'julia-1.11', ['println("hi"); 6 * 7', 'using CairoMakie\nfig = Figure(); lines!(Axis(fig[1, 1]), 1:10)\nfig', 'sqrt(-1)'])
PY
fails=0
for k in py r jl; do
    case $k in r) command -v Rscript >/dev/null || { echo "skip r"; continue; } ;; jl) command -v julia >/dev/null || { echo "skip jl"; continue; } ;; esac
    TMPDIR=$d carbonian-nb --save $k.ipynb >/dev/null 2>&1
    python3 - "$k.ipynb" <<'PY' || fails=$((fails + 1))
import sys, nbformat as nbf
nb = nbf.read(sys.argv[1], as_version=4); nbf.validate(nb)
cs = [c for c in nb.cells if c.cell_type == 'code']
kinds = [[o.output_type for o in c.outputs] for c in cs]
ok = kinds[0] == ['stream'] and kinds[1] == ['display_data'] and kinds[2] == ['error'] and [c.execution_count for c in cs] == [1, 2, 3]
print('%s: %s %s' % (sys.argv[1], 'ok' if ok else 'WRONG', kinds)); sys.exit(0 if ok else 1)
PY
done
carbonian-nb --last --save py.ipynb >/dev/null 2>&1; [ $? -eq 2 ] && echo "--last --save: refused (2)" || { echo "--last --save: WRONG"; fails=$((fails + 1)); }
cp py.ipynb ro.ipynb && chmod a-w ro.ipynb; carbonian-nb --save ro.ipynb >/dev/null 2>&1; [ $? -eq 1 ] && echo "read-only: refused (1)" || { echo "read-only: WRONG"; fails=$((fails + 1)); }
[ "$fails" -eq 0 ] && echo PASS || { echo "FAIL ($fails)"; exit 1; }
