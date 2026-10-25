#!/usr/bin/env python3
"""Mock-up of the editor in a generated theme (PIL). NOT a VS Code screenshot: it only reads the theme's
colours to judge them without VS Code.   preview.py NAME [NAME...]  -> ../docs/vscode/preview-NAME.png"""
import json
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
OUT = HERE.parent / 'docs' / 'vscode'
FONT = '/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf'
ITAL = '/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Italic.ttf'
BOLD = '/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Bold.ttf'

# (text, scope) per line; scope picks the colour through the theme's tokenColors
CODE = [
    [('# parse the palette and print its accent', 'comment')],
    [('import', 'keyword'), (' tomllib', 'variable')],
    [('from', 'keyword'), (' pathlib ', 'variable'), ('import', 'keyword'), (' Path', 'entity.name.type')],
    [],
    [('class', 'storage.type.class'), (' Palette', 'entity.name.class'), (':', 'punctuation')],
    [('    def', 'storage.type'), (' ', 'variable'), ('accent', 'entity.name.function'), ('(', 'punctuation'),
     ('self', 'variable.parameter'), (', ', 'punctuation'), ('alpha', 'variable.parameter'), (': ', 'punctuation'),
     ('float', 'support.type'), (' = ', 'keyword.operator'), ('1.0', 'constant.numeric'), (') -> ', 'keyword.operator'),
     ('str', 'support.type'), (':', 'punctuation')],
    [('        ', 'variable'), ('if', 'keyword'), (' ', 'variable'), ('not', 'keyword'), (' self.data:', 'variable')],
    [('            ', 'variable'), ('raise', 'keyword'), (' ValueError(', 'entity.name.function'),
     ('"no [ansi] table"', 'string'), (')', 'punctuation')],
    [('        ', 'variable'), ('return', 'keyword'), (' self.', 'variable'), ('ansi', 'variable.other.property'),
     ('[', 'punctuation'), ('"magenta"', 'string'), (']  ', 'punctuation'), ('# the accent', 'comment')],
    [('    ', 'variable'), ('@staticmethod', 'meta.decorator')],
    [('    def', 'storage.type'), (' ', 'variable'), ('ok', 'entity.name.function'), ('() -> ', 'punctuation'),
     ('bool', 'support.type'), (': ', 'punctuation'), ('return', 'keyword'), (' ', 'variable'), ('True', 'constant.language')],
    [('<', 'punctuation.definition.tag'), ('div', 'entity.name.tag'), (' class', 'entity.other.attribute-name'),
     ('=', 'punctuation'), ('"box"', 'string'), ('>', 'punctuation.definition.tag')],
]
SEL_LINE, CUR_LINE = 8, 7


def tok(theme):
    table = []
    for t in theme['tokenColors']:
        sc = t['scope'] if isinstance(t['scope'], list) else [t['scope']]
        table.append((sc, t['settings'].get('foreground'), t['settings'].get('fontStyle', '')))
    def look(scope):
        best = None
        for sc, col, fs in table:
            for s in sc:
                if scope == s or scope.startswith(s + '.'):
                    if best is None or len(s) >= best[0]:
                        best = (len(s), col, fs)
        return (best[1], best[2]) if best else (None, '')
    return look


def render(name):
    th = json.loads((HERE / 'themes' / f'carbonian-{name}-color-theme.json').read_text())
    c, look = th['colors'], tok(th)
    W, H, fs, lh = 980, 560, 15, 22
    cw = ImageFont.truetype(FONT, fs).getlength('M')
    f = {'': ImageFont.truetype(FONT, fs), 'italic': ImageFont.truetype(ITAL, fs), 'bold': ImageFont.truetype(BOLD, fs)}
    sm = ImageFont.truetype(FONT, 13)
    img = Image.new('RGB', (W, H), c['editor.background'][:7])
    d = ImageDraw.Draw(img, 'RGBA')
    col = lambda k: c[k]
    # tab
    d.rectangle([0, 0, W, 30], fill=col('editorGroupHeader.tabsBackground'))
    d.line([0, 30, W, 30], fill=col('editorGroupHeader.tabsBorder'))
    d.rectangle([0, 0, 150, 30], fill=col('tab.activeBackground'))
    d.line([0, 0, 150, 0], fill=col('tab.activeBorderTop'), width=2)
    d.text((14, 8), 'palette.py', font=sm, fill=col('tab.activeForeground'))
    d.text((170, 8), 'notes.md', font=sm, fill=col('tab.inactiveForeground'))
    y0, gx, tx = 38, 14, 70
    for i, line in enumerate(CODE):
        y = y0 + i * lh
        if i == CUR_LINE:
            d.rectangle([0, y - 2, W, y + lh - 3], fill=col('editor.lineHighlightBackground'))
        if i == SEL_LINE:
            d.rectangle([tx + cw * 4, y - 2, tx + cw * 30, y + lh - 3], fill=col('editor.selectionBackground'))
        num = col('editorLineNumber.activeForeground') if i == CUR_LINE else col('editorLineNumber.foreground')
        d.text((gx + cw * (2 - len(str(i + 1))), y), str(i + 1), font=f[''], fill=num)
        x = tx
        for text, scope in line:
            fg, style = look(scope)
            fg = (fg or col('editor.foreground'))[:7]
            fnt = f['italic' if 'italic' in style else 'bold' if 'bold' in style else '']
            d.text((x, y), text, font=fnt, fill=fg)
            x += cw * len(text)
        if i == CUR_LINE:
            d.rectangle([x, y - 1, x + cw, y + lh - 4], fill=col('editorCursor.foreground'))
    # find widget and error squiggle strip
    ey = y0 + 1 * lh
    d.rectangle([tx + cw * 7, ey - 1, tx + cw * 14, ey + 17], fill=col('editor.findMatchBackground'))
    # terminal panel
    py = 318
    d.rectangle([0, py, W, H - 24], fill=col('panel.background'))
    d.line([0, py, W, py], fill=col('panel.border'))
    d.text((14, py + 7), 'TERMINAL', font=sm, fill=col('panelTitle.activeForeground'))
    d.line([8, py + 27, 90, py + 27], fill=col('panelTitle.activeBorder'), width=2)
    d.text((110, py + 7), 'PROBLEMS', font=sm, fill=col('panelTitle.inactiveForeground'))
    ty = py + 40
    names = ['Black', 'Red', 'Green', 'Yellow', 'Blue', 'Magenta', 'Cyan', 'White']
    d.text((14, ty), '$ ', font=f[''], fill=c['terminal.ansiGreen'])
    d.text((14 + cw * 2, ty), 'carbonian-palette list', font=f[''], fill=c['terminal.foreground'])
    for row, pre in enumerate(['ansi', 'ansiBright']):
        for i, n in enumerate(names):
            x = 14 + i * 112
            col_ = c[f'terminal.{pre}{n}']
            d.rectangle([x, ty + 28 + row * 30, x + 100, ty + 50 + row * 30], fill=col_)
            lum_dark = sum(int(col_[j:j + 2], 16) for j in (1, 3, 5)) < 380
            d.text((x + 6, ty + 31 + row * 30), n.lower(), font=sm,
                   fill=c['terminal.foreground'][:7] if lum_dark else c['terminal.background'][:7])
    d.text((14, ty + 96), 'error: ', font=f[''], fill=c['terminal.ansiRed'])
    d.text((14 + cw * 7, ty + 96), 'cannot open palette.toml', font=f[''], fill=c['terminal.foreground'])
    d.text((14, ty + 118), '$ ', font=f[''], fill=c['terminal.ansiGreen'])
    d.rectangle([14 + cw * 2, ty + 119, 14 + cw * 3, ty + 136], fill=c['terminalCursor.foreground'])
    # status bar
    d.rectangle([0, H - 24, W, H], fill=col('statusBar.background'))
    d.line([0, H - 24, W, H - 24], fill=col('statusBar.border'))
    d.text((12, H - 19), 'main*   0 errors  1 warning', font=sm, fill=col('statusBar.foreground'))
    d.text((W - 260, H - 19), 'Ln 8, Col 10   UTF-8   Python', font=sm, fill=col('statusBar.foreground'))
    OUT.mkdir(parents=True, exist_ok=True)
    p = OUT / f'preview-{name}.png'
    img.quantize(64).save(p, optimize=True)
    print('wrote', p)


for n in sys.argv[1:] or ['amber', 'grey', 'ocean']:
    render(n)
