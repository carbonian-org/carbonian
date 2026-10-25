#!/bin/bash
# factory/key-restore-drill.sh: prove a backup made by key-backup.sh restores (H3).
#
#   key-restore-drill.sh <backup directory> [<date YYYYMMDD>] [--no-secret]
#
# Everything happens in a scratch directory (removed at the end); the factory's own gpg home and
# archive are only read (the live dists/ to compare against). Steps:
#   1. SHA256SUMS match.
#   2. A scratch GNUPGHOME: the public keys and ownertrust; unless --no-secret, the secret keys,
#      decrypted with the passphrase you type (loopback, on this terminal) and piped into gpg
#      --import: no clear copy on disk.
#   3. A scratch reprepro dir from reprepro-state-<date>.tar.gz (conf/options' basedir dropped);
#      reprepro reads the db (lists the shell in each suite).
#   4. reprepro export into the scratch dir. With the secret keys it signs with the SignWith key,
#      and gpgv checks InRelease against the backed-up public key: the same key signs again.
#      With --no-secret the export is unsigned (SignWith dropped) and the live InRelease is
#      checked against the backed-up public key instead.
#   5. The regenerated Packages/Sources are compared with the live ones (differences only mean a
#      sync published after the backup).
# DRILL_KEY=<fingerprint> signs with another key (tests with a throwaway key only).
set -euo pipefail
. "$(dirname "$(readlink -f "$0")")/host.sh"
B=$BUILD_ROOT; LIVE=$B/carbonian/repo
src=${1:-}; [ -d "$src" ] || { echo "usage: key-restore-drill.sh <backup dir> [YYYYMMDD] [--no-secret]" >&2; exit 2; }
d=; secret=1
for a in "${@:2}"; do case $a in --no-secret) secret=0 ;; [0-9]*) d=$a ;; esac; done
[ -n "$d" ] || d=$(ls "$src"/SHA256SUMS-* | sed 's/.*SHA256SUMS-//' | sort | tail -1)
echo "drill of the backup of $d in $src"

w=$(mktemp -d); chmod 700 "$w"
export GNUPGHOME=$w/gnupg; mkdir -m700 "$GNUPGHOME"
trap 'gpgconf --kill gpg-agent 2>/dev/null; rm -rf "$w"' EXIT

echo "1. checksums"; (cd "$src" && sha256sum --quiet -c "SHA256SUMS-$d") && echo "   ok"

echo "2. keys into a scratch GNUPGHOME"
gpg --batch --quiet --import "$src/carbonian-archive-public-keys-$d.asc" 2>/dev/null
gpg --batch --quiet --import-ownertrust "$src/carbonian-archive-ownertrust-$d.txt" 2>/dev/null
if [ $secret = 1 ]; then
	[ -t 0 ] || { echo "the passphrase is typed on a terminal: run this interactively" >&2; exit 1; }
	gpg --pinentry-mode loopback --no-symkey-cache --quiet --decrypt "$src/carbonian-archive-secret-keys-$d.asc.gpg" \
		| gpg --batch --quiet --import 2>/dev/null
fi
gpg --batch --check-trustdb >/dev/null 2>&1 || true
gpg --batch --with-colons --list-secret-keys 2>/dev/null | awk -F: '$1=="sec"{print "   secret key " $5}'
gpg --batch --with-colons --list-keys 2>/dev/null | awk -F: '$1=="pub"{print "   public key " $5}'

echo "3. reprepro state into a scratch dir"
R=$w/repo; mkdir -p $R; tar -C $R -xzf "$src/reprepro-state-$d.tar.gz"
sed -i '/^basedir /d' $R/conf/options
key=${DRILL_KEY:-}
if [ $secret = 0 ]; then sed -i '/^SignWith:/d' $R/conf/distributions
elif [ -n "$key" ]; then sed -i "s/^SignWith:.*/SignWith: $key/" $R/conf/distributions; fi
signer=$(awk '/^SignWith:/{print $2; exit}' $R/conf/distributions)
suites=$(awk '/^Codename:/{print $2}' $R/conf/distributions)
for s in $suites; do
	v=$(reprepro -b $R --list-format '${version}\n' list $s carbonian-shell 2>/dev/null | head -1)
	echo "   $s: carbonian-shell ${v:-(none)}"
done

echo "4. export and signature"
reprepro -b $R --silent export >/dev/null
fail=0
for s in $suites; do
	if [ $secret = 1 ]; then
		gpg --batch --export "$signer" > $w/signer.gpg
		gpgv --keyring $w/signer.gpg $R/dists/$s/InRelease >/dev/null 2>&1 \
			&& echo "   $s: InRelease signed again by ${signer: -16}, verifies" \
			|| { echo "   $s: InRelease does NOT verify"; fail=1; }
	else
		gpg --batch --export > $w/all.gpg
		if [ -f $LIVE/dists/$s/InRelease ]; then
			gpgv --keyring $w/all.gpg $LIVE/dists/$s/InRelease >/dev/null 2>&1 \
				&& echo "   $s: the live InRelease verifies with the backed-up public key" \
				|| { echo "   $s: the live InRelease does NOT verify with the backed-up public key"; fail=1; }
		fi
	fi
done

echo "5. regenerated indexes against the live archive"
same=0; diff=0
for f in $(cd $R/dists && find . -name Packages -o -name Sources); do
	if [ -f $LIVE/dists/$f ] && cmp -s $R/dists/$f $LIVE/dists/$f; then same=$((same + 1))
	else diff=$((diff + 1)); echo "   differs: $f"; fi
done
echo "   $same identical, $diff different"
[ $fail = 0 ] && echo "DRILL OK" || { echo "DRILL FAILED"; exit 1; }
