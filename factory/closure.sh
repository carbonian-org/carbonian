#!/bin/bash
# Runtime dependency closure: what installing these binary packages on an Carbonian Pi needs
# that the Carbonian archive does not have yet. Resolves like the Pi does: Carbonian first (pin
# 700), Raspbian underneath, empty dpkg status, no Recommends. Prints "build <source>" for
# armhf packages and "import <binary>" for Architecture: all ones.
# Usage: closure.sh <binary-package>...
set -e
. "$(dirname "$(readlink -f "$0")")/host.sh"
B=$BUILD_ROOT; T=$B/chroots/tools; R=$B/carbonian/repo; C=/etc/apt/carbonian-closure
[ $# -gt 0 ] || { echo "usage: $0 <binary-package>..."; exit 1; }

# a private apt configuration inside the tools chroot: Raspbian + the local Carbonian repo
mountpoint -q $T/carbonian-repo || { sudo mkdir -p $T/carbonian-repo; sudo mount --bind -o ro $R $T/carbonian-repo; }
sudo mkdir -p $T$C/lists/partial $T$C/parts
sudo cp $T/etc/apt/sources.list $T$C/sources.list 2>/dev/null || sudo touch $T$C/sources.list
echo "deb [trusted=yes] file:/carbonian-repo carbonian-pi2 main" | sudo tee $T$C/parts/carbonian.list >/dev/null
printf 'Package: *\nPin: release o=Carbonian\nPin-Priority: 700\n' | sudo tee $T$C/preferences >/dev/null
A="-o Dir::Etc::SourceList=$C/sources.list -o Dir::Etc::SourceParts=$C/parts \
   -o Dir::State::Lists=$C/lists -o Dir::Etc::Preferences=$C/preferences \
   -o Dir::Etc::PreferencesParts=/nonexistent -o Dir::Cache::pkgcache= -o Dir::Cache::srcpkgcache="
sudo chroot $T apt-get -q $A update >/dev/null 2>&1

# every name must resolve: apt's simulation below hides its errors, and a name it cannot find
# (mesa-utils is not in Raspbian) used to give an empty, complete-looking answer
bad=0
for p in "$@"; do
  sudo chroot $T apt-cache $A show "$p" >/dev/null 2>&1 || { echo "unknown $p" >&2; bad=1; }
done
[ $bad = 0 ] || exit 2

sudo chroot $T apt-get -s -q $A -o Dir::State::status=/dev/null -o APT::Install-Recommends=false \
  install "$@" 2>/dev/null | awk '/^Inst / && !/Carbonian/ {print $2}' | sort -u |
  while read -r b; do
    info=$(sudo chroot $T apt-cache $A show "$b" 2>/dev/null | awk '/^Architecture:/{a=$2} /^Source:/{s=$2} /^$/{exit} END{print a, s}')
    arch=${info%% *}; src=${info#* }; src=${src%% *}; [ -n "$src" ] && [ "$src" != "$arch" ] || src=$b
    if [ "$arch" = all ]; then echo "import $b"; else echo "build $src"; fi
  done | sort -u
