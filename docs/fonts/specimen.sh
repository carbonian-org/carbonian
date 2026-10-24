#!/bin/sh
# what a font has to carry: accents, boxes and blocks, icons, a braille map
printf '\033[H\033[2J'
printf '\033[1;32m%s\033[0m\n\n' "$FONT_NAME  (14 pt)"
printf 'Olá, ação, coração — Sérgio, pão, ÇÃO, 0O 1lI |  {}[]() => != ->\n'
printf ' ┌─┬─┐  ▀▄█▓▒░  \357\200\205 \357\203\247 \357\211\200   \363\260\210\222   \356\202\260\n\n'
carbonian-map --once --size 100x13 --zoom 12.2 --center -23.62365,-46.61747 --pin "-23.62365,-46.61747,CEP 04158-030" --ansi
sleep 600
