#!/usr/bin/env python3
"""nbreport NOTEBOOK TMPDIR [--code] [--stored] (--print | --md): what a run of the notebook left in TMPDIR (run.log, split by the
'@@CELL n' markers the runner prints, and the c<n>_<k>.png figures of each cell) as a report, cell by cell: the notebook's
Markdown cells, a line `In [n] first line of the cell`, the cell's text output, its figures.
--print  to the terminal, in order, the figures as sixel (carbonian_mplsixel.py); --md  write TMPDIR/report.md for carbonian-view.
--code   also show each cell's code.   --figs  only the figures: no text, no cell titles.   --extract  write the stored figures and stop.   --save  write this run's outputs back into the notebook file (atomically) and stop.   --stored  no run: the outputs saved in the notebook file itself (its last run).
"""
import base64, glob, json, os, re, sys

args = [a for a in sys.argv[1:] if not a.startswith('--')]
flags = {a for a in sys.argv[1:] if a.startswith('--')}
nb, tmp = args[:2]
here = os.path.dirname(os.path.abspath(__file__))
sixel = next((p for p in (os.path.join(here, 'carbonian_mplsixel.py'), '/usr/lib/carbonian/notebook/carbonian_mplsixel.py') if os.path.exists(p)), None)
MAX_LINES = 200
ANSI = re.compile(r'\x1b\[[0-9;?]*[A-Za-z]')

cells = json.load(open(nb))['cells']
join = lambda v: ''.join(v) if isinstance(v, list) else v
if '--stored' in flags:
    text = {}
    n = 0
    for c in cells:
        if c['cell_type'] != 'code':
            continue
        n += 1
        chunks, k = [], 0
        for o in c.get('outputs', []):
            kind = o.get('output_type')
            if kind == 'stream':
                chunks.append(join(o.get('text', '')))
            elif kind in ('execute_result', 'display_data'):
                d = o.get('data', {})
                if 'image/png' in d:
                    k += 1
                    open('%s/c%02d_%02d.png' % (tmp, n, k), 'wb').write(base64.b64decode(join(d['image/png'])))
                elif 'text/plain' in d:
                    chunks.append(join(d['text/plain']) + '\n')
            elif kind == 'error':
                chunks.append('%s: %s\n' % (o.get('ename', 'Error'), o.get('evalue', '')))
        text[n] = ANSI.sub('', ''.join(chunks)).strip('\n')
else:
    log = ANSI.sub('', open(os.path.join(tmp, 'run.log'), errors='replace').read())
    parts = re.split(r'^@@CELL (\d+)[^\n]*\n', log.replace('\r', ''), flags=re.M)
    text = {int(parts[k]): parts[k + 1].strip('\n') for k in range(1, len(parts), 2)}


def first_line(src):
    for line in src.splitlines():
        line = line.strip().lstrip('#').strip()
        if line:
            return line[:100]
    return ''


def plain(s):
    """HTML tables in the output (an R table printed with results='asis') as text: a row to a line, cells apart."""
    import html

    def text(h):
        h = re.sub(r'\s+', ' ', h)       # the layout is in the tags, not in the source's line breaks
        h = re.sub(r'</tr\s*>|<br\s*/?>|</p>|</h\d>', '\n', h)
        h = re.sub(r'</t[dh]\s*>', '  ', h)
        h = re.sub(r'<[^>]+>', '', h)
        return '\n'.join(re.sub(r' {3,}', '  ', l).strip() for l in html.unescape(h).splitlines() if l.strip())
    return re.sub(r'<table.*?</table>', lambda m: '\n' + text(m.group(0)) + '\n', s, flags=re.S)


def clip(s):
    s = plain(s)
    lines = s.splitlines()
    if len(lines) > MAX_LINES:
        s = '\n'.join(lines[:MAX_LINES] + ['... %d more lines (the whole log: %s/run.log)' % (len(lines) - MAX_LINES, tmp)])
    return s


def split_error(t):
    """(text before the error, ename, evalue, traceback lines) of a cell's output, or None: IPython's traceback, or the 'Error: ...' line
    the R and Julia runners print."""
    m = re.search(r'^-{20,}\n(\w+)\s+Traceback \(most recent call last\)', t, re.M)
    if m:
        tb = t[m.start():].splitlines()
        last = [l for l in tb if l.strip()][-1]
        return t[:m.start()], m.group(1), (last.split(': ', 1)[1] if ': ' in last else ''), tb
    m = re.search(r'^Error(?: in [^:\n]*)?: ?(.*)$', t, re.M | re.S)
    if m:
        body = m.group(0).strip('\n')
        return t[:m.start()], 'Error', m.group(1).splitlines()[0].strip() if m.group(1).strip() else '', body.splitlines()
    return None


def save_notebook():
    """--save: the outputs of this run go back into the notebook file, as Jupyter would save them (stream text, an error, the figures as
    image/png, the execution counts); everything else in the file is kept. Atomic: a temp file in the same folder, then a rename."""
    full = json.load(open(nb))
    n, figs_total = 0, 0
    for c in full['cells']:
        if c['cell_type'] != 'code':
            continue
        n += 1
        t = text.get(n, '')
        outs = []
        err = split_error(t)
        if err:
            t = err[0]
        t = t.strip('\n')
        if t:
            outs.append({'output_type': 'stream', 'name': 'stdout', 'text': (t + '\n').splitlines(True)})
        if err:
            outs.append({'output_type': 'error', 'ename': err[1], 'evalue': err[2], 'traceback': err[3]})
        for f in sorted(glob.glob('%s/c%02d_[0-9][0-9].png' % (tmp, n))):
            figs_total += 1
            outs.append({'output_type': 'display_data', 'metadata': {},
                         'data': {'image/png': base64.b64encode(open(f, 'rb').read()).decode(), 'text/plain': ['<Figure>']}})
        c['outputs'] = outs
        c['execution_count'] = n
    try:
        import nbformat
        nbformat.validate(nbformat.from_dict(full))
    except ImportError:
        pass
    except Exception as e:
        sys.exit('carbonian-nb: not saved, the result is not a valid notebook: %s' % str(e).splitlines()[0])
    import tempfile
    d = os.path.dirname(os.path.abspath(nb))
    fd, tmpname = tempfile.mkstemp(prefix='.' + os.path.basename(nb) + '.', suffix='.tmp', dir=d)
    try:
        with os.fdopen(fd, 'w', encoding='utf-8') as fh:
            json.dump(full, fh, indent=1, ensure_ascii=False)
            fh.write('\n')
            fh.flush()
            os.fsync(fh.fileno())
        os.chmod(tmpname, os.stat(nb).st_mode & 0o7777)
        os.replace(tmpname, nb)
    except BaseException:
        if os.path.exists(tmpname):
            os.unlink(tmpname)
        raise
    print('saved: %s (%d code cells, %d figures)' % (nb, n, figs_total), file=sys.stderr)


if '--save' in flags:
    save_notebook()
    sys.exit(0)

stored_note = '(the output saved in the file: its last run, nothing was run)' if '--stored' in flags else ''
def show(path):
    """The figure as sixel on the terminal, converted here (carbonian_sixel.to_sixel: the Rust encoder when it
    is installed) instead of a new python3 per figure. False when it cannot be shown (no PIL, no sixel core)."""
    try:
        import numpy as np
        from PIL import Image
        sys.path.insert(0, os.path.dirname(sixel))
        import carbonian_sixel
    except (ImportError, TypeError):
        return False
    if carbonian_sixel.graphics() == 'kitty':
        # the PNG as it is; the terminal scales it into the columns the pane gives (as fit() would)
        fd, _ = carbonian_sixel.tty_fd()
        pp = carbonian_sixel.pane_pixels(fd) if fd is not None else None
        im = Image.open(path)
        max_w, max_h, cell_w = (pp[0], int(pp[1] * 0.7), pp[2]) if pp else (900, 600, 10)
        scale = min(max_w / im.width, max_h / im.height, 1.0)
        cols = max(1, int(im.width * scale / cell_w)) if scale < 1.0 else 0
        carbonian_sixel.write_all(1, carbonian_sixel.kitty_picture(open(path, 'rb').read(), cols) + b'\n')
        return True
    rgb = np.asarray(Image.open(fit(path)).convert('RGB'))
    data = carbonian_sixel.to_sixel(rgb, int(os.environ.get('CARBONIAN_MPLSIXEL_COLORS', '256')))
    carbonian_sixel.write_all(1, data + b'\n')
    return True


def fit(path):
    """A copy of the figure no bigger than the pane (width, 70% of its height), so it is drawn whole instead of at its own size."""
    try:
        from PIL import Image
        sys.path.insert(0, os.path.dirname(sixel))
        import carbonian_sixel
        fd, _ = carbonian_sixel.tty_fd()
        pp = carbonian_sixel.pane_pixels(fd) if fd is not None else None
        max_w, max_h = (pp[0], int(pp[1] * 0.7)) if pp else (900, 600)
        im = Image.open(path)
        scale = min(max_w / im.width, max_h / im.height, 1.0)
        if scale >= 1.0:
            return path
        out = path[:-4] + '_fit.png'
        im.convert('RGBA' if im.mode in ('RGBA', 'LA', 'P') else 'RGB').resize((int(im.width * scale), int(im.height * scale)), Image.LANCZOS).save(out)
        return out
    except Exception:
        return path


if '--extract' in flags:
    sys.exit(0)
only_figs = '--figs' in flags
md = ['# ' + os.path.basename(nb)] + ([stored_note] if stored_note else [])
if '--print' in flags and not only_figs:
    bold, accent, dim, off = '\x1b[1m', '\x1b[1;35m', '\x1b[2m', '\x1b[0m'
    print(bold + os.path.basename(nb) + off + ('  ' + dim + stored_note + off if stored_note else ''))
n = 0
for c in cells:
    src = ''.join(c['source'])
    if c['cell_type'] == 'markdown':
        if only_figs:
            continue
        if '--md' in flags:
            md.append(src)
        elif src.strip():
            print('\n' + dim + src.strip() + off)
        continue
    if c['cell_type'] != 'code':
        continue
    n += 1
    out = clip(text.get(n, ''))
    figs = sorted(glob.glob('%s/c%02d_*.png' % (tmp, n)))
    head = 'In [%d]  %s' % (n, first_line(src))
    if '--md' in flags:
        if not only_figs:
            md.append('**%s**' % head.replace('*', ' '))
            if '--code' in flags:
                md.append('```\n' + src + '\n```')
            if out:
                md.append('```\n' + out + '\n```')
        md.extend('![](%s)' % f for f in figs)
    else:
        if not only_figs:
            print('\n' + accent + head + off)
            if '--code' in flags:
                print(dim + src.rstrip() + off)
            if out:
                print(out)
        for f in figs:
            sys.stdout.flush()
            if not show(f):
                print('[figure: %s]' % f)
if '--md' in flags:
    open(os.path.join(tmp, 'report.md'), 'w').write('\n\n'.join(md) + '\n')
