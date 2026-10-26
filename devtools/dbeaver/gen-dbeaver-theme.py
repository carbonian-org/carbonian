#!/usr/bin/env python3
"""gen-dbeaver-theme.py [PALETTE] [--out DIR] [--themes-dir DIR]: a DBeaver (Eclipse) theme in the palette's colours.

DBeaver's dark look is Eclipse's e4 dark theme: CSS files with fixed greys (#2F2F2F, #313538...) and blues. DBeaver has no hook for a
stylesheet of one's own, but a theme is only an extension (org.eclipse.e4.ui.css.swt.theme) of a bundle. This writes such a bundle: the
installed dark CSS files, copied with every colour mapped to the palette by its lightness (greys to the palette's tones, light greys to the
text colours, blues to the accent), a MANIFEST and a plugin.xml registering the theme "carbonian_dark" (label: Carbonian NAME; the id says "dark" because DBeaver chooses its dark colours, the connection types' among them, by it).
Load it by starting DBeaver with the bundle in its bundle list: see dbeaver-forest (it makes the list and sets the theme).
"""
import colorsys
import glob
import os
import re
import sys
import time
import zipfile
import xml.etree.ElementTree as ET

sys.path.insert(0, '/usr/lib/carbonian/notebook')
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'branding', 'carbonian-notebook', 'usr', 'lib', 'carbonian', 'notebook'))
import carbonian_mplstyle as ms

HEX = re.compile(r'#([0-9a-fA-F]{6}|[0-9a-fA-F]{3})\b')


def tones(pal):
    c = ms.colors(pal)
    return {
        'bg': c['bg'], 'panel': c['panel'], 'line': c['line'], 'grid': ms.mix(c['bg'], c['line'], 0.8),
        'mid': ms.mix(c['line'], c['fg'], 0.35), 'tick': ms.mix(c['fg'], c['bg'], 0.25), 'fg': c['fg'], 'bright': c['bright'],
        'accent': c['cycle'][0], 'sel': ms.mix(c['bg'], c['cycle'][0], 0.35), 'blue': c['cycle'][5],
    }


def mapper(t):
    def one(m):
        h = m.group(1)
        if len(h) == 3:
            h = ''.join(ch * 2 for ch in h)
        r, g, b = (int(h[i:i + 2], 16) / 255 for i in (0, 2, 4))
        hh, l, s = colorsys.rgb_to_hls(r, g, b)
        if s > 0.2 and 0.45 < hh < 0.75:         # the blues of the dark theme: the accent, darker ones a wash of it
            k = t['accent'] if l > 0.45 else t['sel']
        elif s > 0.2:                            # reds, greens, oranges: they mean something (modified, error, new): kept
            return m.group(0)
        elif l <= 0.215: k = t['bg']             # panels and fields are one colour: the terminal's background
        elif l <= 0.31: k = t['panel']
        elif l <= 0.36: k = t['line']
        elif l <= 0.48: k = t['mid']
        elif l <= 0.66: k = t['tick']
        elif l <= 0.86: k = t['fg']
        else: k = t['bright']
        return '#' + k
    return one


DARK = 'org.eclipse.e4.ui.css.theme.e4_dark'


def dark_stylesheets(plugins):
    """[(bundle symbolic name, css path in the bundle, css text)] of every stylesheet the installed bundles give the e4 dark theme
    (DBeaver's data grid, SQL editor, preferences... colours are defined there, and a theme of ours would not get them)."""
    found = []
    for p in sorted(glob.glob(os.path.join(plugins, '*'))):
        try:
            if os.path.isdir(p):
                rd = lambda n, p=p: open(os.path.join(p, n), 'rb').read()
            else:
                z = zipfile.ZipFile(p)
                rd = lambda n, z=z: z.read(n)
            xml = rd('plugin.xml')
        except (KeyError, OSError, zipfile.BadZipFile):
            continue
        if b'e4_dark' not in xml or b'css.swt.theme' not in xml:
            continue
        mf = rd('META-INF/MANIFEST.MF').decode('utf-8', 'replace')
        sym = re.search(r'^Bundle-SymbolicName:\s*([^;\s]+)', mf, re.M)
        if not sym:
            continue
        try:
            root = ET.fromstring(xml)
        except ET.ParseError:
            continue
        for ext in root.iter('extension'):
            if ext.get('point') != 'org.eclipse.e4.ui.css.swt.theme':
                continue
            for ss in ext.findall('stylesheet'):
                if ss.get('os') not in (None, 'linux') or DARK not in [t.get('refid') for t in ss.findall('themeid')]:
                    continue
                try:
                    found.append((sym.group(1), ss.get('uri'), rd(ss.get('uri')).decode('utf-8', 'replace')))
                except KeyError:
                    pass
    return found


def generate(pal, out, themes):
    t = tones(pal)
    os.makedirs(os.path.join(out, 'META-INF'), exist_ok=True)
    os.makedirs(os.path.join(out, 'css', 'dark'), exist_ok=True)
    conv = mapper(t)
    files = [('e4-dark_linux.css', 'e4-dark_linux.css')] + [('dark/' + f, 'dark/' + f) for f in sorted(os.listdir(os.path.join(themes, 'dark'))) if f.endswith('.css')]
    for src, dst in files:
        s = open(os.path.join(themes, src)).read()
        s = s.replace('platform:/plugin/org.eclipse.ui.themes/css/dark/', 'platform:/plugin/carbonian.dbeaver.theme/css/dark/')
        s = HEX.sub(conv, s)
        if dst == 'e4-dark_linux.css':
            imports = []
            for sym, uri, css in dark_stylesheets(os.path.join(os.path.dirname(os.path.dirname(themes)))):
                name = '%s__%s' % (sym, os.path.basename(uri))
                open(os.path.join(out, 'css', 'ext', name), 'w').write(HEX.sub(conv, css)) if os.makedirs(os.path.join(out, 'css', 'ext'), exist_ok=True) is None else None
                imports.append('@import url("platform:/plugin/carbonian.dbeaver.theme/css/ext/%s");' % name)
            at = s.rfind('@import')
            at = s.index('\n', at) + 1 if at >= 0 else 0
            s = s[:at] + '\n'.join(imports) + '\n' + s[at:]
        open(os.path.join(out, 'css', dst), 'w').write(s)
    open(os.path.join(out, 'META-INF', 'MANIFEST.MF'), 'w').write(
        'Manifest-Version: 1.0\nBundle-ManifestVersion: 2\nBundle-Name: Carbonian theme for DBeaver\n'
        'Bundle-SymbolicName: carbonian.dbeaver.theme;singleton:=true\nBundle-Version: 1.0.%d\nBundle-Vendor: Carbonian\n' % int(time.time()))   # a new version at each run: Eclipse keeps a cache of the bundles' extensions and would not read a changed plugin.xml of the same version
    open(os.path.join(out, 'plugin.xml'), 'w').write(
        '<?xml version="1.0" encoding="UTF-8"?>\n<?eclipse version="3.4"?>\n<plugin>\n   <extension point="org.eclipse.e4.ui.css.swt.theme">\n'
        '      <theme basestylesheeturi="css/e4-dark_linux.css" id="carbonian_dark" label="Carbonian %s"/>\n   </extension>\n</plugin>\n' % pal['name'])
    return len(files)


def main(argv):
    out = os.path.expanduser('~/.local/share/carbonian/dbeaver-theme')
    themes = None
    args = []
    it = iter(argv)
    for a in it:
        if a == '--out': out = next(it)
        elif a == '--themes-dir': themes = next(it)
        else: args.append(a)
    if themes is None:
        import glob
        g = sorted(glob.glob('/usr/share/dbeaver-ce/plugins/org.eclipse.ui.themes_*/css'))
        if not g:
            sys.exit('gen-dbeaver-theme: DBeaver (dbeaver-ce) is not installed')
        themes = g[-1]
    pal = ms.read_palette(args[0] if args else None)
    n = generate(pal, out, themes)
    print('wrote %d stylesheets and the bundle to %s (palette %s)' % (n, out, pal['name']))


if __name__ == '__main__':
    main(sys.argv[1:])
