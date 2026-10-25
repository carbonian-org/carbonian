#!/usr/bin/env python3
"""Carbonian palettes -> VS Code colour themes (stdlib only).

    gen-vscode-theme.py                  every palette of branding/palette/palettes -> themes/
    gen-vscode-theme.py FILE.toml ...    only these palettes
    gen-vscode-theme.py --palettes DIR   read the palettes from DIR (e.g. /usr/share/carbonian/palettes)
    gen-vscode-theme.py --package        also rewrite package.json's contributes.themes
    gen-vscode-theme.py --report         also rewrite contrast-report.md

The mapping (documented in docs/vscode.md):
  background = ansi black (what the terminal has), text = ansi white, accent = ansi magenta.
  Surfaces (sidebar, panel, widgets) = tones.surface; hover = surface_2; borders and selection = tones.line.
  Syntax: keyword = accent, function = bright_magenta, string = green, number/constant = yellow,
  type = cyan, property = bright_blue, tag/error = red, comment = bright_black.
  Only palette colours are used, with two kinds of derived value: alpha on a palette colour (overlays),
  and comment/quiet text lifted toward the text colour until it reaches 4.5:1 on the background
  (the palettes' bright_black is often 2.4 to 3.8: see contrast-report.md).
"""
import json
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
sys.dont_write_bytecode = True            # no __pycache__ in the library's package tree
sys.path.insert(0, str(REPO / 'branding' / 'python3-carbonian' / 'usr' / 'lib' / 'python3' / 'dist-packages'))
from carbonian import contrast as C        # noqa: E402  (ratio, rgb: WCAG helpers of the library)
from carbonian.palette import mix          # noqa: E402

DEFAULT_DIR = REPO / 'branding' / 'palette' / 'palettes'
MIN_TEXT = 4.5


def lift(color, bg, toward, target=MIN_TEXT):
    """color, moved toward `toward` in small steps until it reads `target`:1 on bg (unchanged if it does)."""
    for k in [i / 40 for i in range(41)]:
        c = mix(color, toward, k)
        if C.ratio(C.rgb(c), C.rgb(bg)) >= target:
            return c
    return toward


def alpha(c, a):
    return c + '%02x' % round(a * 255)


class Roles:
    def __init__(self, path):
        d = tomllib.loads(Path(path).read_text())
        self.name = d.get('name', Path(path).stem)
        self.label = d.get('label', self.name.capitalize())
        a, t = d['ansi'], d['tones']
        self.a, self.t = a, t
        self.bg, self.fg, self.accent = a['black'], a['white'], a['magenta']
        self.surface, self.surface_2, self.line = t['surface'], t['surface_2'], t['line']
        self.bright = a['bright_white']
        self.hi = a['bright_magenta']
        # the readable grey: comments, line numbers, quiet status bar
        self.comment = lift(a['bright_black'], self.bg, self.fg)
        self.quiet = lift(t['idle_fg'], self.surface, self.fg)       # text on a surface
        self.sel = lift_bg(self.line, self.fg, self.bg)
        # find match: the strongest yellow wash under which the text still reads 4.5:1 (not under 15%)
        self.find = 0.15
        for k in [i / 100 for i in range(60, 14, -1)]:
            if C.ratio(C.rgb(self.fg), C.rgb(mix(self.bg, self.a['yellow'], k))) >= MIN_TEXT:
                self.find = k
                break


def lift_bg(sel, fg, bg):
    """The selection must stay below the text: if text on it is under 4.5:1 mix it back toward bg."""
    for k in [i / 20 for i in range(21)]:
        c = mix(sel, bg, k)
        if C.ratio(C.rgb(fg), C.rgb(c)) >= MIN_TEXT:
            return c
    return bg


def workbench(r):
    a, t = r.a, r.t
    bg, fg, ac, hi = r.bg, r.fg, r.accent, r.hi
    s, s2, ln, cm, q = r.surface, r.surface_2, r.line, r.comment, r.quiet
    red, yel, grn, cy, blu = a['red'], a['yellow'], a['green'], a['cyan'], a['blue']
    c = {
        'foreground': fg, 'descriptionForeground': cm, 'disabledForeground': a['bright_black'],
        'errorForeground': red, 'focusBorder': ac, 'widget.shadow': '#00000000', 'icon.foreground': fg,
        'selection.background': alpha(ac, .35), 'sash.hoverBorder': ac,
        'textLink.foreground': cy, 'textLink.activeForeground': a['bright_cyan'],
        'textCodeBlock.background': s, 'textPreformat.foreground': grn,
        'textBlockQuote.background': s, 'textBlockQuote.border': ln, 'textSeparator.foreground': ln,
        'toolbar.hoverBackground': s2, 'toolbar.activeBackground': ln,
        # editor
        'editor.background': bg, 'editor.foreground': fg,
        'editorLineNumber.foreground': cm, 'editorLineNumber.activeForeground': hi,
        'editorCursor.foreground': hi, 'editorCursor.background': bg,
        'editor.selectionBackground': r.sel, 'editor.inactiveSelectionBackground': alpha(r.sel, .6),
        'editor.selectionHighlightBackground': alpha(ac, .18), 'editor.wordHighlightBackground': alpha(ac, .15),
        'editor.wordHighlightStrongBackground': alpha(ac, .28),
        'editor.findMatchBackground': alpha(yel, r.find), 'editor.findMatchHighlightBackground': alpha(yel, r.find / 2),
        'editor.findRangeHighlightBackground': alpha(ln, .5),
        'editor.hoverHighlightBackground': alpha(ln, .5),
        'editor.lineHighlightBackground': s, 'editor.lineHighlightBorder': '#00000000',
        'editor.rangeHighlightBackground': alpha(ln, .5),
        'editor.linkedEditingBackground': alpha(ac, .2),
        'editor.snippetTabstopHighlightBackground': alpha(ln, .8),
        'editorWhitespace.foreground': alpha(ln, .9), 'editorIndentGuide.background1': alpha(ln, .6),
        'editorIndentGuide.activeBackground1': ln, 'editorRuler.foreground': ln,
        'editorBracketMatch.background': alpha(ac, .25), 'editorBracketMatch.border': ac,
        'editorBracketHighlight.foreground1': ac, 'editorBracketHighlight.foreground2': yel,
        'editorBracketHighlight.foreground3': cy, 'editorBracketHighlight.foreground4': grn,
        'editorBracketHighlight.foreground5': a['bright_blue'], 'editorBracketHighlight.foreground6': a['bright_red'],
        'editorBracketHighlight.unexpectedBracket.foreground': red,
        'editorCodeLens.foreground': cm, 'editorInlayHint.foreground': cm, 'editorInlayHint.background': s,
        'editorLink.activeForeground': cy, 'editorGhostText.foreground': cm,
        'editorOverviewRuler.border': '#00000000', 'editorOverviewRuler.errorForeground': red,
        'editorOverviewRuler.warningForeground': yel, 'editorOverviewRuler.infoForeground': cy,
        'editorOverviewRuler.findMatchForeground': alpha(yel, .6),
        'editorOverviewRuler.selectionHighlightForeground': alpha(ac, .6),
        'editorOverviewRuler.modifiedForeground': alpha(yel, .6), 'editorOverviewRuler.addedForeground': alpha(grn, .6),
        'editorOverviewRuler.deletedForeground': alpha(red, .6), 'editorOverviewRuler.bracketMatchForeground': ac,
        'editorOverviewRuler.wordHighlightForeground': alpha(ac, .5),
        'editorOverviewRuler.wordHighlightStrongForeground': alpha(ac, .7),
        'editorOverviewRuler.currentContentForeground': alpha(grn, .6),
        'editorOverviewRuler.incomingContentForeground': alpha(cy, .6),
        'editorError.foreground': red, 'editorError.border': '#00000000',
        'editorWarning.foreground': yel, 'editorWarning.border': '#00000000',
        'editorInfo.foreground': cy, 'editorHint.foreground': cm,
        'problemsErrorIcon.foreground': red, 'problemsWarningIcon.foreground': yel, 'problemsInfoIcon.foreground': cy,
        'editorGutter.background': bg, 'editorGutter.modifiedBackground': yel, 'editorGutter.addedBackground': grn,
        'editorGutter.deletedBackground': red, 'editorGutter.foldingControlForeground': cm,
        'editorGutter.commentRangeForeground': cm,
        'editorUnnecessaryCode.opacity': '#000000a0', 'editorUnnecessaryCode.border': '#00000000',
        'editorStickyScroll.background': s, 'editorStickyScrollHover.background': s2,
        'editorStickyScroll.border': ln, 'editorStickyScroll.shadow': '#00000000',
        # editor groups and tabs
        'editorGroup.border': ln, 'editorGroup.dropBackground': alpha(ac, .15),
        'editorGroupHeader.tabsBackground': bg, 'editorGroupHeader.tabsBorder': ln,
        'editorGroupHeader.noTabsBackground': bg, 'editorGroupHeader.border': '#00000000',
        'tab.activeBackground': bg, 'tab.activeForeground': hi, 'tab.activeBorder': '#00000000',
        'tab.activeBorderTop': ac, 'tab.inactiveBackground': bg, 'tab.inactiveForeground': cm,
        'tab.unfocusedActiveBackground': bg, 'tab.unfocusedActiveForeground': cm,
        'tab.unfocusedInactiveBackground': bg, 'tab.unfocusedInactiveForeground': cm,
        'tab.unfocusedActiveBorderTop': ln, 'tab.border': ln, 'tab.hoverBackground': s,
        'tab.hoverForeground': fg, 'tab.lastPinnedBorder': ln, 'tab.activeModifiedBorder': yel,
        'tab.inactiveModifiedBorder': yel,
        'breadcrumb.foreground': cm, 'breadcrumb.focusForeground': fg, 'breadcrumb.activeSelectionForeground': hi,
        'breadcrumb.background': bg, 'breadcrumbPicker.background': s,
        'editorWidget.background': s, 'editorWidget.foreground': fg, 'editorWidget.border': ln,
        'editorWidget.resizeBorder': ac, 'editorSuggestWidget.background': s, 'editorSuggestWidget.border': ln,
        'editorSuggestWidget.foreground': fg, 'editorSuggestWidget.selectedBackground': ln,
        'editorSuggestWidget.selectedForeground': r.bright, 'editorSuggestWidget.highlightForeground': ac,
        'editorSuggestWidget.focusHighlightForeground': hi,
        'editorHoverWidget.background': s, 'editorHoverWidget.foreground': fg, 'editorHoverWidget.border': ln,
        'editorHoverWidget.statusBarBackground': s2,
        'editorMarkerNavigation.background': s, 'editorMarkerNavigationError.background': alpha(red, .3),
        'editorMarkerNavigationWarning.background': alpha(yel, .3), 'editorMarkerNavigationInfo.background': alpha(cy, .3),
        # diff and merge
        'diffEditor.insertedTextBackground': alpha(grn, .18), 'diffEditor.removedTextBackground': alpha(red, .18),
        'diffEditor.insertedLineBackground': alpha(grn, .10), 'diffEditor.removedLineBackground': alpha(red, .10),
        'diffEditor.diagonalFill': ln, 'diffEditor.border': ln, 'diffEditorGutter.insertedLineBackground': alpha(grn, .2),
        'diffEditorGutter.removedLineBackground': alpha(red, .2), 'diffEditor.unchangedRegionBackground': s,
        'diffEditor.unchangedRegionForeground': cm, 'diffEditor.move.border': alpha(cy, .5),
        'merge.currentHeaderBackground': alpha(grn, .35), 'merge.currentContentBackground': alpha(grn, .12),
        'merge.incomingHeaderBackground': alpha(cy, .35), 'merge.incomingContentBackground': alpha(cy, .12),
        'merge.commonHeaderBackground': alpha(ln, .8), 'merge.commonContentBackground': alpha(ln, .4),
        'merge.border': '#00000000',
        # side bar, activity bar, panel
        'sideBar.background': bg, 'sideBar.foreground': fg, 'sideBar.border': ln,
        'sideBarTitle.foreground': cm, 'sideBarSectionHeader.background': bg, 'sideBarSectionHeader.foreground': hi,
        'sideBarSectionHeader.border': ln, 'sideBar.dropBackground': alpha(ac, .15),
        'activityBar.background': bg, 'activityBar.foreground': hi, 'activityBar.inactiveForeground': cm,
        'activityBar.border': ln, 'activityBar.activeBorder': ac, 'activityBar.activeBackground': bg,
        'activityBarBadge.background': ac, 'activityBarBadge.foreground': bg,
        'activityBarTop.foreground': hi, 'activityBarTop.inactiveForeground': cm, 'activityBarTop.activeBorder': ac,
        'panel.background': bg, 'panel.border': ln, 'panel.dropBorder': ac,
        'panelTitle.activeForeground': hi, 'panelTitle.inactiveForeground': cm, 'panelTitle.activeBorder': ac,
        'panelSection.border': ln, 'panelSectionHeader.background': bg, 'panelInput.border': ln,
        'panelStickyScroll.background': s,
        'banner.background': s2, 'banner.foreground': fg, 'banner.iconForeground': ac,
        # title bar, menu, status bar
        'titleBar.activeBackground': bg, 'titleBar.activeForeground': cm,
        'titleBar.inactiveBackground': bg, 'titleBar.inactiveForeground': cm, 'titleBar.border': ln,
        'menubar.selectionBackground': ln, 'menubar.selectionForeground': r.bright,
        'menu.background': s, 'menu.foreground': fg, 'menu.selectionBackground': ln,
        'menu.selectionForeground': r.bright, 'menu.separatorBackground': ln, 'menu.border': ln,
        'commandCenter.background': bg, 'commandCenter.foreground': cm, 'commandCenter.border': ln,
        'commandCenter.activeForeground': hi, 'commandCenter.activeBackground': s2,
        'statusBar.background': bg, 'statusBar.foreground': q, 'statusBar.border': ln,
        'statusBar.noFolderBackground': bg, 'statusBar.noFolderForeground': q, 'statusBar.noFolderBorder': ln,
        'statusBar.debuggingBackground': ac, 'statusBar.debuggingForeground': bg, 'statusBar.debuggingBorder': ac,
        'statusBarItem.hoverBackground': ln, 'statusBarItem.hoverForeground': r.bright,
        'statusBarItem.activeBackground': ln, 'statusBarItem.prominentBackground': s2,
        'statusBarItem.prominentForeground': hi, 'statusBarItem.prominentHoverBackground': ln,
        'statusBarItem.remoteBackground': ac, 'statusBarItem.remoteForeground': bg,
        'statusBarItem.errorBackground': red, 'statusBarItem.errorForeground': bg,
        'statusBarItem.warningBackground': yel, 'statusBarItem.warningForeground': bg,
        'statusBarItem.compactHoverBackground': ln, 'statusBarItem.focusBorder': ac,
        # lists and trees
        'list.activeSelectionBackground': ln, 'list.activeSelectionForeground': r.bright,
        'list.activeSelectionIconForeground': r.bright,
        'list.inactiveSelectionBackground': alpha(ln, .7), 'list.inactiveSelectionForeground': fg,
        'list.hoverBackground': s2, 'list.hoverForeground': fg, 'list.focusBackground': ln,
        'list.focusForeground': r.bright, 'list.focusOutline': ac, 'list.focusHighlightForeground': hi,
        'list.highlightForeground': ac, 'list.dropBackground': alpha(ac, .15), 'list.errorForeground': red,
        'list.warningForeground': yel, 'list.invalidItemForeground': red, 'list.deemphasizedForeground': cm,
        'tree.indentGuidesStroke': ln, 'tree.inactiveIndentGuidesStroke': alpha(ln, .6), 'tree.tableColumnsBorder': ln,
        'tree.tableOddRowsBackground': alpha(s, .5),
        # inputs, buttons, badges, dropdowns
        'input.background': s, 'input.foreground': fg, 'input.border': ln, 'input.placeholderForeground': cm,
        'inputOption.activeBackground': alpha(ac, .3), 'inputOption.activeBorder': ac,
        'inputOption.activeForeground': r.bright, 'inputOption.hoverBackground': ln,
        'inputValidation.errorBackground': s, 'inputValidation.errorBorder': red, 'inputValidation.errorForeground': fg,
        'inputValidation.warningBackground': s, 'inputValidation.warningBorder': yel,
        'inputValidation.warningForeground': fg, 'inputValidation.infoBackground': s,
        'inputValidation.infoBorder': cy, 'inputValidation.infoForeground': fg,
        'button.background': ac, 'button.foreground': bg, 'button.hoverBackground': hi, 'button.border': '#00000000',
        'button.secondaryBackground': ln, 'button.secondaryForeground': r.bright, 'button.secondaryHoverBackground': s2,
        'checkbox.background': s, 'checkbox.border': ln, 'checkbox.foreground': fg,
        'dropdown.background': s, 'dropdown.foreground': fg, 'dropdown.border': ln, 'dropdown.listBackground': s,
        'badge.background': ac, 'badge.foreground': bg,
        'progressBar.background': ac,
        'scrollbar.shadow': '#00000000', 'scrollbarSlider.background': alpha(ln, .6),
        'scrollbarSlider.hoverBackground': alpha(ln, .9), 'scrollbarSlider.activeBackground': alpha(ac, .5),
        'minimap.background': bg, 'minimap.selectionHighlight': alpha(ac, .5), 'minimap.findMatchHighlight': yel,
        'minimap.errorHighlight': red, 'minimap.warningHighlight': yel, 'minimapSlider.background': alpha(ln, .5),
        'minimapSlider.hoverBackground': alpha(ln, .7), 'minimapSlider.activeBackground': alpha(ac, .4),
        'minimapGutter.addedBackground': grn, 'minimapGutter.modifiedBackground': yel, 'minimapGutter.deletedBackground': red,
        # notifications, quick input, peek view, search
        'notificationCenter.border': ln, 'notificationCenterHeader.background': s2, 'notificationCenterHeader.foreground': fg,
        'notificationToast.border': ln, 'notifications.background': s, 'notifications.foreground': fg,
        'notifications.border': ln, 'notificationLink.foreground': cy,
        'notificationsErrorIcon.foreground': red, 'notificationsWarningIcon.foreground': yel,
        'notificationsInfoIcon.foreground': cy,
        'quickInput.background': s, 'quickInput.foreground': fg, 'quickInputTitle.background': s2,
        'quickInputList.focusBackground': ln, 'quickInputList.focusForeground': r.bright,
        'quickInputList.focusIconForeground': r.bright, 'pickerGroup.foreground': ac, 'pickerGroup.border': ln,
        'keybindingLabel.background': s2, 'keybindingLabel.foreground': fg, 'keybindingLabel.border': ln,
        'keybindingLabel.bottomBorder': ln,
        'peekView.border': ac, 'peekViewEditor.background': s, 'peekViewEditorGutter.background': s,
        'peekViewEditor.matchHighlightBackground': alpha(yel, .35), 'peekViewResult.background': s,
        'peekViewResult.fileForeground': hi, 'peekViewResult.lineForeground': cm,
        'peekViewResult.matchHighlightBackground': alpha(yel, .35), 'peekViewResult.selectionBackground': ln,
        'peekViewResult.selectionForeground': r.bright, 'peekViewTitle.background': s2,
        'peekViewTitleLabel.foreground': hi, 'peekViewTitleDescription.foreground': cm,
        'searchEditor.findMatchBackground': alpha(yel, .22), 'searchEditor.textInputBorder': ln,
        'search.resultsInfoForeground': cm,
        # git decorations
        'gitDecoration.modifiedResourceForeground': yel, 'gitDecoration.deletedResourceForeground': red,
        'gitDecoration.untrackedResourceForeground': a['bright_green'], 'gitDecoration.addedResourceForeground': grn,
        'gitDecoration.ignoredResourceForeground': a['bright_black'], 'gitDecoration.conflictingResourceForeground': a['bright_red'],
        'gitDecoration.stageModifiedResourceForeground': yel, 'gitDecoration.stageDeletedResourceForeground': red,
        'gitDecoration.renamedResourceForeground': cy, 'gitDecoration.submoduleResourceForeground': blu,
        'scmGraph.foreground1': ac, 'scmGraph.foreground2': yel, 'scmGraph.foreground3': cy,
        'scmGraph.foreground4': grn, 'scmGraph.foreground5': a['bright_blue'],
        'scmGraph.historyItemHoverDefaultLabelBackground': ln,
        # debug, testing, symbols, charts
        'debugToolBar.background': s2, 'debugToolBar.border': ln, 'debugIcon.breakpointForeground': red,
        'debugIcon.startForeground': grn, 'debugIcon.pauseForeground': yel, 'debugIcon.stopForeground': red,
        'debugIcon.continueForeground': grn, 'debugIcon.restartForeground': grn,
        'debugIcon.stepOverForeground': ac, 'debugIcon.stepIntoForeground': ac, 'debugIcon.stepOutForeground': ac,
        'editor.stackFrameHighlightBackground': alpha(yel, .2), 'editor.focusedStackFrameHighlightBackground': alpha(grn, .25),
        'debugConsole.errorForeground': red, 'debugConsole.warningForeground': yel, 'debugConsole.infoForeground': cy,
        'debugConsole.sourceForeground': cm,
        'testing.iconPassed': grn, 'testing.iconFailed': red, 'testing.iconErrored': red, 'testing.iconQueued': yel,
        'testing.iconUnset': cm, 'testing.iconSkipped': cm, 'testing.runAction': grn,
        'symbolIcon.functionForeground': hi, 'symbolIcon.methodForeground': hi, 'symbolIcon.classForeground': cy,
        'symbolIcon.interfaceForeground': cy, 'symbolIcon.variableForeground': fg, 'symbolIcon.constantForeground': yel,
        'symbolIcon.keywordForeground': ac, 'symbolIcon.stringForeground': grn, 'symbolIcon.propertyForeground': a['bright_blue'],
        'symbolIcon.fieldForeground': a['bright_blue'], 'symbolIcon.enumeratorForeground': yel,
        'symbolIcon.moduleForeground': ac, 'symbolIcon.namespaceForeground': ac,
        'charts.foreground': fg, 'charts.lines': cm, 'charts.red': red, 'charts.blue': a['bright_blue'],
        'charts.yellow': yel, 'charts.orange': a['bright_red'], 'charts.green': grn, 'charts.purple': ac,
        'extensionButton.prominentBackground': ac, 'extensionButton.prominentForeground': bg,
        'extensionButton.prominentHoverBackground': hi, 'extensionBadge.remoteBackground': ac,
        'extensionBadge.remoteForeground': bg, 'extensionIcon.starForeground': yel, 'extensionIcon.verifiedForeground': cy,
        'extensionIcon.preReleaseForeground': ac, 'extensionIcon.sponsorForeground': red,
        'settings.headerForeground': hi, 'settings.modifiedItemIndicator': ac, 'settings.dropdownBackground': s,
        'settings.dropdownBorder': ln, 'settings.textInputBackground': s, 'settings.textInputBorder': ln,
        'settings.numberInputBackground': s, 'settings.numberInputBorder': ln, 'settings.checkboxBackground': s,
        'settings.checkboxBorder': ln,
        'welcomePage.tileBackground': s, 'welcomePage.tileHoverBackground': s2, 'welcomePage.tileBorder': ln,
        'welcomePage.progress.background': s, 'welcomePage.progress.foreground': ac,
        'walkThrough.embeddedEditorBackground': s,
        'terminal.background': bg, 'terminal.foreground': fg, 'terminal.border': ln,
        'terminal.selectionBackground': r.sel, 'terminal.inactiveSelectionBackground': alpha(r.sel, .6),
        'terminal.selectionForeground': r.bright,
        'terminal.findMatchBackground': alpha(yel, r.find), 'terminal.findMatchHighlightBackground': alpha(yel, r.find / 2),
        'terminal.hoverHighlightBackground': alpha(ln, .5), 'terminalCursor.foreground': hi,
        'terminalCursor.background': bg, 'terminal.tab.activeBorder': ac, 'terminal.dropBackground': alpha(ac, .15),
        'terminalCommandDecoration.defaultBackground': cm, 'terminalCommandDecoration.successBackground': grn,
        'terminalCommandDecoration.errorBackground': red, 'terminalOverviewRuler.cursorForeground': hi,
        'terminalOverviewRuler.findMatchForeground': alpha(yel, .6), 'terminalStickyScroll.background': s,
        'terminalCommandGuide.foreground': ln,
        'ports.iconRunningProcessForeground': grn,
        'statusBarItem.offlineBackground': yel, 'statusBarItem.offlineForeground': bg,
        'interactive.activeCodeBorder': ac, 'interactive.inactiveCodeBorder': ln,
        'notebook.cellBorderColor': ln, 'notebook.focusedCellBorder': ac, 'notebook.focusedEditorBorder': ac,
        'notebook.cellEditorBackground': bg, 'notebook.editorBackground': bg,
        'notebook.selectedCellBackground': s, 'notebook.cellHoverBackground': s,
        'notebook.symbolHighlightBackground': alpha(ac, .15), 'notebookStatusSuccessIcon.foreground': grn,
        'notebookStatusErrorIcon.foreground': red, 'notebookStatusRunningIcon.foreground': cm,
        'notebookScrollbarSlider.background': alpha(ln, .6),
        'chat.requestBackground': s, 'chat.slashCommandBackground': ln, 'chat.slashCommandForeground': hi,
        'chat.avatarBackground': ln, 'chat.avatarForeground': fg,
    }
    names = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white']
    for n in names:
        c['terminal.ansi' + n.capitalize()] = a[n]
        c['terminal.ansiBright' + n.capitalize()] = a['bright_' + n]
    return c


def syntax(r):
    a = r.a
    fg, ac, hi, cm = r.fg, r.accent, r.hi, r.comment
    S = [  # (scopes, foreground, fontStyle)
        (['comment', 'punctuation.definition.comment'], cm, 'italic'),
        (['comment.block.documentation', 'comment.block.javadoc', 'string.quoted.docstring'], cm, 'italic'),
        (['keyword', 'keyword.control', 'keyword.operator.new', 'keyword.operator.expression',
          'keyword.operator.logical.python', 'storage', 'storage.type', 'storage.modifier'], ac, ''),
        (['keyword.operator', 'keyword.operator.assignment', 'keyword.operator.arithmetic',
          'keyword.operator.comparison', 'keyword.operator.logical', 'keyword.operator.type'], fg, ''),
        (['punctuation', 'meta.brace', 'punctuation.separator', 'punctuation.terminator',
          'punctuation.accessor', 'meta.delimiter'], cm, ''),
        (['string', 'string.quoted', 'string.template', 'punctuation.definition.string'], a['green'], ''),
        (['string.regexp', 'constant.character.escape', 'constant.other.character-class.regexp'], a['bright_green'], ''),
        (['constant.numeric', 'constant.language', 'constant.character', 'constant.other', 'support.constant',
          'variable.other.constant', 'variable.language'], a['yellow'], ''),
        (['entity.name.type', 'entity.name.class', 'entity.name.namespace', 'entity.other.inherited-class',
          'support.type', 'support.class', 'entity.name.type.module', 'storage.type.class'], a['cyan'], ''),
        (['entity.name.function', 'support.function', 'meta.function-call entity.name.function',
          'meta.function-call.generic', 'entity.name.function.member'], hi, ''),
        (['variable', 'variable.other', 'variable.other.readwrite', 'meta.definition.variable'], fg, ''),
        (['variable.parameter', 'meta.parameters variable'], a['bright_white'], 'italic'),
        (['variable.other.property', 'variable.other.object.property', 'support.type.property-name',
          'meta.object-literal.key', 'entity.name.tag.yaml', 'variable.object.property'], a['bright_blue'], ''),
        (['entity.name.tag', 'entity.name.tag.html', 'punctuation.definition.tag'], a['red'], ''),
        (['entity.other.attribute-name', 'entity.other.attribute-name.html'], a['yellow'], 'italic'),
        (['entity.name.function.decorator', 'meta.decorator', 'punctuation.decorator', 'entity.name.function.macro',
          'support.function.magic', 'meta.preprocessor', 'keyword.control.directive', 'entity.name.label'], a['bright_blue'], ''),
        (['support.other.variable', 'string.other.link'], a['cyan'], ''),
        (['invalid', 'invalid.illegal'], a['red'], 'underline'),
        (['invalid.deprecated'], cm, 'strikethrough'),
        # markup
        (['markup.heading', 'entity.name.section', 'punctuation.definition.heading'], hi, 'bold'),
        (['markup.bold'], r.bright, 'bold'), (['markup.italic'], fg, 'italic'),
        (['markup.strikethrough'], cm, 'strikethrough'),
        (['markup.underline.link', 'string.other.link.title.markdown', 'markup.underline'], a['cyan'], 'underline'),
        (['markup.inline.raw', 'markup.fenced_code', 'markup.raw'], a['green'], ''),
        (['markup.quote'], cm, 'italic'), (['markup.list punctuation.definition.list', 'punctuation.definition.list.begin.markdown'], ac, ''),
        (['markup.inserted', 'meta.diff.header.to-file'], a['green'], ''),
        (['markup.deleted', 'meta.diff.header.from-file'], a['red'], ''),
        (['markup.changed', 'meta.diff.range'], a['yellow'], ''),
        # json / config keys
        (['support.type.property-name.json'], a['bright_blue'], ''),
    ]
    tokens = [{'scope': sc, 'settings': ({'foreground': col, 'fontStyle': fs} if fs else {'foreground': col})}
              for sc, col, fs in S]
    sem = {
        'comment': cm, 'keyword': ac, 'string': a['green'], 'number': a['yellow'], 'regexp': a['bright_green'],
        'operator': fg, 'type': a['cyan'], 'class': a['cyan'], 'interface': a['cyan'], 'enum': a['cyan'],
        'struct': a['cyan'], 'typeParameter': a['cyan'], 'namespace': a['cyan'],
        'function': hi, 'method': hi, 'macro': a['bright_blue'], 'decorator': a['bright_blue'],
        'variable': fg, 'parameter': {'foreground': a['bright_white'], 'italic': True},
        'property': a['bright_blue'], 'enumMember': a['yellow'], 'event': a['bright_blue'],
        'variable.defaultLibrary': a['yellow'], '*.deprecated': {'strikethrough': True},
        'variable.readonly': a['yellow'], 'variable.constant': a['yellow'],
    }
    return tokens, sem


def theme(r):
    tokens, sem = syntax(r)
    return {'$schema': 'vscode://schemas/color-theme', 'name': f'Carbonian {r.label}', 'type': 'dark',
            'semanticHighlighting': True, 'colors': workbench(r), 'tokenColors': tokens,
            'semanticTokenColors': sem}


def pairs(r):
    a = r.a
    return [
        ('editor text', r.fg, r.bg), ('comment (palette bright_black)', a['bright_black'], r.bg),
        ('comment (used)', r.comment, r.bg), ('line number (used)', r.comment, r.bg),
        ('active line number', r.hi, r.bg), ('text on selection', r.fg, r.sel),
        ('text on current line', r.fg, r.surface), ('keyword (accent)', r.accent, r.bg),
        ('function', r.hi, r.bg), ('string', a['green'], r.bg), ('number/constant', a['yellow'], r.bg),
        ('type', a['cyan'], r.bg), ('property', a['bright_blue'], r.bg), ('tag / error', a['red'], r.bg),
        ('status bar text (used)', r.quiet, r.surface), ('text on sidebar', r.fg, r.surface),
        ('button text', r.bg, r.accent), ('find match (text on the yellow wash)', r.fg,
                                                 mix(r.bg, a['yellow'], r.find)),
    ]


def report(rs):
    out = ['# Contrast of the VS Code themes\n',
           'Generated by `gen-vscode-theme.py --report` (WCAG ratios from `branding/palette/contrast.py`). '
           '4.5 reads comfortably as text, 3 is the least for icons and large text.\n',
           '`comment (used)` is the palette\'s bright black, lifted toward the text colour only as far as needed '
           'to reach 4.5:1; where the palette already reaches it, nothing changed. The same lift is applied to the '
           'quiet status-bar text (tones.idle_fg on the surface). The selection is tones.line, mixed back toward '
           'the background if the text on it would fall below 4.5.\n']
    names = [p[0] for p in pairs(rs[0])]
    out.append('| pair | ' + ' | '.join(r.name for r in rs) + ' |\n|---|' + '---|' * len(rs))
    for i, n in enumerate(names):
        cells = []
        for r in rs:
            _, f, b = pairs(r)[i]
            v = C.ratio(C.rgb(f), C.rgb(b))
            cells.append(f'{v:.1f}' + ('' if v >= 4.5 else ' (low)'))
        out.append(f'| {n} | ' + ' | '.join(cells) + ' |')
    out.append('\n## What was adjusted\n')
    for r in rs:
        raw = C.ratio(C.rgb(r.a['bright_black']), C.rgb(r.bg))
        new = C.ratio(C.rgb(r.comment), C.rgb(r.bg))
        qraw = C.ratio(C.rgb(r.t['idle_fg']), C.rgb(r.surface))
        out.append(f'- **{r.name}**: comment {r.a["bright_black"]} ({raw:.1f}) -> {r.comment} ({new:.1f}); '
                   f'status text {r.t["idle_fg"]} ({qraw:.1f}) -> {r.quiet}; selection {r.line} -> {r.sel}; find wash {r.find:.0%} yellow.')
    low = []
    for r in rs:
        for n, f, b in pairs(r):
            if C.ratio(C.rgb(f), C.rgb(b)) < 4.5 and n != 'comment (palette bright_black)':
                low.append(f'{r.name}: {n} {C.ratio(C.rgb(f), C.rgb(b)):.1f}')
    out.append('\n## Still under 4.5\n\n' + ('\n'.join('- ' + x for x in low) if low else 'Nothing.') +
               '\n\nThese come from the palette itself (Solarized dims its accent and red on its own background) and '
               'are not changed here: a palette\'s colours stay its own, see docs/contrast.md.\n')
    return '\n'.join(out) + '\n'


def main(argv):
    pal_dir, files, package, rep = DEFAULT_DIR, [], False, False
    it = iter(argv)
    for x in it:
        if x == '--palettes':
            pal_dir = Path(next(it))
        elif x == '--package':
            package = True
        elif x == '--report':
            rep = True
        elif x in ('-h', '--help'):
            print(__doc__)
            return 0
        else:
            files.append(Path(x))
    files = files or sorted(Path(pal_dir).glob('*.toml'))
    rs = [Roles(f) for f in files]
    (HERE / 'themes').mkdir(exist_ok=True)
    for r in rs:
        p = HERE / 'themes' / f'carbonian-{r.name}-color-theme.json'
        p.write_text(json.dumps(theme(r), indent=2) + '\n')
        print('wrote', p.relative_to(REPO))
    if package:
        pk = json.loads((HERE / 'package.json').read_text())
        pk['contributes']['themes'] = [
            {'label': f'Carbonian {r.label}', 'uiTheme': 'vs-dark', 'path': f'./themes/carbonian-{r.name}-color-theme.json'}
            for r in rs]
        (HERE / 'package.json').write_text(json.dumps(pk, indent=2) + '\n')
    if rep:
        (HERE / 'contrast-report.md').write_text(report(rs))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
