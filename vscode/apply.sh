#!/bin/sh
# Merge the Carbonian theme and the "terminal app" settings into the user's VS Code settings.
# Nothing happens unless --apply is given: the default is a dry run that prints the diff.
#
#   apply.sh [--dry-run|--apply] [--palette NAME|current] [--settings FILE] [--with-extension] [--no-preset]
#
#   --palette NAME   amber, forest... (a theme in themes/); "current" reads /etc/carbonian/palette
#                    (or $CARBONIAN_PALETTE_FILE). Default: current.
#   --settings FILE  the settings.json to merge into (default: ~/.config/Code/User/settings.json;
#                    for VSCodium, pass ~/.config/VSCodium/User/settings.json)
#   --with-extension also copy the theme extension to ~/.vscode/extensions/carbonian.carbonian-theme-VERSION
#                    (the theme must be installed for "workbench.colorTheme" to find it)
#   --no-preset      only set the colour theme, leave the rest of the settings alone
#
# The merge: the preset's keys are set, every other key of the user's file stays. A backup
# (settings.json.carbonian-bak-DATE) is written first. The file is read with comments and trailing commas
# tolerated but written back as plain JSON: the comments of the user's file are lost (they are in the backup).
set -eu
HERE=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
MODE=dry
PAL=current
SETTINGS="${HOME}/.config/Code/User/settings.json"
EXT=no
PRESET=yes
while [ $# -gt 0 ]; do
  case $1 in
    --dry-run) MODE=dry ;;
    --apply) MODE=apply ;;
    --palette) PAL=$2; shift ;;
    --settings) SETTINGS=$2; shift ;;
    --with-extension) EXT=yes ;;
    --no-preset) PRESET=no ;;
    -h|--help) sed -n '2,18p' "$0"; exit 0 ;;
    *) echo "apply.sh: unknown option $1" >&2; exit 2 ;;
  esac
  shift
done
if [ "$PAL" = current ]; then
  PF=${CARBONIAN_PALETTE_FILE:-/etc/carbonian/palette}
  PAL=$(grep -v '^[[:space:]]*#' "$PF" 2>/dev/null | head -n1 | tr -d '[:space:]')
  [ -n "$PAL" ] || { echo "apply.sh: cannot read the current palette from $PF" >&2; exit 1; }
fi
THEME="$HERE/themes/carbonian-$PAL-color-theme.json"
[ -f "$THEME" ] || { echo "apply.sh: no theme for palette '$PAL' (run gen-vscode-theme.py)" >&2; exit 1; }

python3 - "$HERE" "$PAL" "$SETTINGS" "$MODE" "$EXT" "$PRESET" <<'PY'
import difflib, json, os, re, shutil, sys, time
here, pal, settings, mode, ext, preset = sys.argv[1:7]

def jsonc(text):
    """Strip // and /* */ comments (not inside strings) and trailing commas, then parse."""
    out, i, n, instr = [], 0, len(text), False
    while i < n:
        c = text[i]
        if instr:
            out.append(c)
            if c == '\\' and i + 1 < n:
                out.append(text[i + 1]); i += 1
            elif c == '"':
                instr = False
        elif c == '"':
            instr = True; out.append(c)
        elif text.startswith('//', i):
            while i < n and text[i] != '\n': i += 1
            continue
        elif text.startswith('/*', i):
            j = text.find('*/', i + 2); i = n if j < 0 else j + 2
            continue
        else:
            out.append(c)
        i += 1
    s = ''.join(out)
    s = re.sub(r',(\s*[}\]])', r'\1', s)
    return json.loads(s) if s.strip() else {}

label = json.load(open(f'{here}/themes/carbonian-{pal}-color-theme.json'))['name']
new_keys = jsonc(open(f'{here}/settings.terminal.json').read()) if preset == 'yes' else {}
new_keys['workbench.colorTheme'] = label

old_text = open(settings).read() if os.path.exists(settings) else ''
old = jsonc(old_text) if old_text else {}
merged = dict(old)
merged.update(new_keys)
a = json.dumps(old, indent=2, ensure_ascii=False).splitlines(True) if old else []
b = json.dumps(merged, indent=2, ensure_ascii=False).splitlines(True)
diff = ''.join(difflib.unified_diff(a, b, 'settings.json (now)', 'settings.json (merged)'))
changed = [k for k in new_keys if old.get(k, object()) != new_keys[k]]
print(f'palette {pal}: theme "{label}"; settings file {settings}')
print(f'{len(changed)} of {len(new_keys)} keys would change, {len(old) - len([k for k in old if k in new_keys])} of yours stay.')
print(diff or '(no change)')
extdir = os.path.expanduser('~/.vscode/extensions/carbonian.carbonian-theme-' + json.load(open(f'{here}/package.json'))['version'])
if ext == 'yes':
    print(f'extension: would copy package.json, LICENSE.md, README.md, themes/ to {extdir}')
if mode != 'apply':
    print('\n(dry run: nothing written; use --apply)')
    sys.exit(0)
os.makedirs(os.path.dirname(settings), exist_ok=True)
if old_text:
    shutil.copy2(settings, f'{settings}.carbonian-bak-{time.strftime("%Y%m%d-%H%M%S")}')
with open(settings, 'w') as f:
    f.write(json.dumps(merged, indent=2, ensure_ascii=False) + '\n')
if ext == 'yes':
    os.makedirs(extdir, exist_ok=True)
    for name in ('package.json', 'LICENSE.md', 'README.md'):
        if os.path.exists(f'{here}/{name}'): shutil.copy2(f'{here}/{name}', extdir)
    shutil.rmtree(f'{extdir}/themes', ignore_errors=True)
    shutil.copytree(f'{here}/themes', f'{extdir}/themes')
print('written (backup next to the settings file)')
PY
