#!/bin/sh
# Put the font in place before dpkg-deb: Nerd Fonts 3.4.0 "Symbols Only", checked by sha256.
set -e
D=$(cd "$(dirname "$0")" && pwd)
V=3.4.0
SUM=7f8c090da3b0eaa7108646bf34cbbb6ed13d5358a72460522108b06c7ecd716a
T=$(mktemp -d)
curl -fsSL -o "$T/s.tar.xz" "https://github.com/ryanoasis/nerd-fonts/releases/download/v$V/NerdFontsSymbolsOnly.tar.xz"
echo "$SUM  $T/s.tar.xz" | sha256sum -c --quiet
mkdir -p "$D/usr/share/fonts/truetype/carbonian-symbols" "$D/usr/share/doc/fonts-carbonian-symbols"
tar xf "$T/s.tar.xz" -C "$T" SymbolsNerdFontMono-Regular.ttf LICENSE
install -m644 "$T/SymbolsNerdFontMono-Regular.ttf" "$D/usr/share/fonts/truetype/carbonian-symbols/"
install -m644 "$T/LICENSE" "$D/usr/share/doc/fonts-carbonian-symbols/copyright"
rm -rf "$T"
