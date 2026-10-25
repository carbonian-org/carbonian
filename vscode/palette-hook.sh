#!/bin/sh
# A carbonian-palette hook: VS Code takes the new palette's colour theme (the layout is left alone).
# Install: cp palette-hook.sh ~/.config/carbonian/palette.d/50-vscode && chmod +x ~/.config/carbonian/palette.d/50-vscode
# The theme extension must be installed (apply.sh --with-extension); "$1" is the palette's name.
exec "${CARBONIAN_VSCODE:-$HOME/dev/carbonian/carbonian/vscode}/apply.sh" --apply --no-preset --palette "$1"
