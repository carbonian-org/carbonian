#!/bin/bash
# factory/key-backup.sh: back up what the archive cannot be rebuilt without (H3).
#
#   key-backup.sh <destination>... [--no-secret]
#
# Each <destination> is a local directory (an offline USB stick: /mnt/e/carbonian-keys) or an scp
# target (carbonian-nas:carbonian/backup/keys). The files are made once, in a private staging
# directory, and copied to every destination; each gets, stamped with today's date:
#   carbonian-archive-secret-keys-<date>.asc.gpg  every secret key of $GNUPGHOME (armoured),
#                                                 encrypted with a passphrase you type now
#   carbonian-archive-revocs-<date>.tar.gpg       the revocation certificates, encrypted the same way
#   carbonian-archive-apk-key-<date>.tar.gpg      the Android release key ($B/carbonian/apk: keystore and its password
#                                                 file; carbonian-vr-phone's APK), encrypted the same way: Android only
#                                                 updates an app signed with the same key, so it is not remade
#   carbonian-archive-public-keys-<date>.asc      the public keys (public)
#   carbonian-archive-ownertrust-<date>.txt       gpg's ownertrust (public)
#   reprepro-state-<date>.tar.gz                  reprepro conf/ and db/ (not secret)
#   SHA256SUMS-<date>
# --no-secret leaves the two encrypted files out (nothing secret is touched).
#
# The passphrase is asked by gpg itself (loopback pinentry on this terminal), never taken from the
# command line or the environment, never stored. The secret keys go from gpg --export-secret-keys
# straight into gpg --symmetric through a pipe: no clear copy is ever written. Each encrypted file
# is decrypted once more right away (you type the passphrase again) and checked, so a mistyped
# passphrase is caught now and not on restore day. Four prompts in all, the same passphrase.
# Restore and drill: factory/key-backup.md, factory/key-restore-drill.sh.
set -euo pipefail
. "$(dirname "$(readlink -f "$0")")/host.sh"
B=$BUILD_ROOT; REPO=$B/carbonian/repo
export GNUPGHOME=${GNUPGHOME:-$B/carbonian/gnupg}
secret=1; dests=()
for a in "$@"; do case $a in --no-secret) secret=0 ;; *) dests+=("$a") ;; esac; done
[ ${#dests[@]} -gt 0 ] || { echo "usage: key-backup.sh <directory | host:path>... [--no-secret]" >&2; exit 2; }
d=$(date +%Y%m%d)
isremote() { [[ "$1" == *:* && ! -d "$1" ]]; }
for t in "${dests[@]}"; do   # refuse before asking anything: every destination must be usable
	if isremote "$t"; then ssh -o BatchMode=yes "${t%%:*}" "mkdir -p '${t#*:}' && ! ls '${t#*:}'/*-$d* >/dev/null 2>&1" 		|| { echo "$t: unreachable, or it already has a backup of $d" >&2; exit 1; }
	else mkdir -p "$t"; ! ls "$t"/*-"$d"* >/dev/null 2>&1 || { echo "$t already has a backup of $d: move it away first" >&2; exit 1; }; fi
done
umask 077
out=$(mktemp -d); sym=
trap '[ -n "$sym" ] && { gpgconf --homedir "$sym" --kill gpg-agent 2>/dev/null; rm -rf "$sym"; }; rm -rf "$out"' EXIT

if [ $secret = 1 ]; then
	[ -t 0 ] && [ -t 1 ] || { echo "the passphrase is typed on a terminal: run this interactively" >&2; exit 1; }
	# the symmetric step runs in an empty, throwaway gpg home: nothing is cached in the archive's agent
	sym=$(mktemp -d); chmod 700 "$sym"
	expect=$(gpg --batch --with-colons --list-secret-keys | awk -F: '$1=="fpr"{print $10}' | sort -u)
	[ -n "$expect" ] || { echo "no secret key in $GNUPGHOME" >&2; exit 1; }
	echo "Secret keys to back up:"; gpg --batch --list-secret-keys --keyid-format long | grep -E '^(sec|uid|      [0-9A-F])' || true
	echo
	echo "Choose a long passphrase and keep it apart from the backup (a password manager)."
	f=carbonian-archive-secret-keys-$d.asc.gpg
	# no --batch and no --passphrase on the symmetric side: with loopback, gpg asks on /dev/tty, once
	# (loopback does not ask for a repeat: the decrypt check below is the confirmation)
	gpg --batch --export-secret-keys --armor \
		| gpg --homedir "$sym" --no-symkey-cache --pinentry-mode loopback --symmetric \
			--cipher-algo AES256 --s2k-mode 3 --s2k-digest-algo SHA512 --s2k-count 65011712 \
			--output "$out/$f"
	echo "Check: decrypt it again (type the same passphrase)."
	got=$(gpg --homedir "$sym" --no-symkey-cache --pinentry-mode loopback --quiet --decrypt "$out/$f" \
		| gpg --homedir "$sym" --batch --with-colons --import-options show-only --import 2>/dev/null \
		| awk -F: '$1=="fpr"{print $10}' | sort -u)
	for k in $expect; do grep -qx "$k" <<< "$got" || { echo "CHECK FAILED: $k is not in $f" >&2; exit 1; }; done
	echo "ok: $f holds the $(wc -w <<< "$expect") secret keys (primary and subkey fingerprints)"
	if ls "$GNUPGHOME"/openpgp-revocs.d/*.rev >/dev/null 2>&1; then
		r=carbonian-archive-revocs-$d.tar.gpg
		echo "The revocation certificates: the same passphrase, twice more (encrypt, then check)."
		tar -C "$GNUPGHOME" -cf - openpgp-revocs.d \
			| gpg --homedir "$sym" --no-symkey-cache --pinentry-mode loopback --symmetric \
				--cipher-algo AES256 --s2k-mode 3 --s2k-digest-algo SHA512 --s2k-count 65011712 \
				--output "$out/$r"
		n=$(gpg --homedir "$sym" --no-symkey-cache --pinentry-mode loopback --quiet --decrypt "$out/$r" | tar -tf - | grep -c '[.]rev$')
		[ "$n" -gt 0 ] || { echo "CHECK FAILED: $r does not decrypt to the certificates" >&2; exit 1; }
		echo "ok: $r holds $n revocation certificates"
	fi
	if [ -f "$B/carbonian/apk/carbonian-release.keystore" ]; then
		k=carbonian-archive-apk-key-$d.tar.gpg
		echo "The Android release key: the same passphrase, twice more (encrypt, then check)."
		tar -C "$B/carbonian" -cf - apk \
			| gpg --homedir "$sym" --no-symkey-cache --pinentry-mode loopback --symmetric \
				--cipher-algo AES256 --s2k-mode 3 --s2k-digest-algo SHA512 --s2k-count 65011712 \
				--output "$out/$k"
		n=$(gpg --homedir "$sym" --no-symkey-cache --pinentry-mode loopback --quiet --decrypt "$out/$k" | tar -tf - | grep -c -E 'apk/(carbonian-release.keystore|keystore.pass)$')
		[ "$n" = 2 ] || { echo "CHECK FAILED: $k does not decrypt to the keystore and its password" >&2; exit 1; }
		echo "ok: $k holds the Android release keystore and its password"
	fi
fi

gpg --batch --export --armor > "$out/carbonian-archive-public-keys-$d.asc"
gpg --batch --export-ownertrust > "$out/carbonian-archive-ownertrust-$d.txt"
# reprepro's db is Berkeley DB: copy it while no sync runs (the sync's lock)
flock -w 900 $B/sync/.lock tar -C "$REPO" -czf "$out/reprepro-state-$d.tar.gz" conf db
(cd "$out" && sha256sum carbonian-archive-*-"$d".* reprepro-state-"$d".tar.gz > "SHA256SUMS-$d")
chmod 600 "$out"/*-"$d"* 2>/dev/null || true

echo "Files:"; (cd "$out" && ls -l -- *-"$d"*)
for t in "${dests[@]}"; do
	if isremote "$t"; then scp -q -p "$out"/*-"$d"* "$t"/ && ssh -o BatchMode=yes "${t%%:*}" "cd '${t#*:}' && sha256sum --quiet -c SHA256SUMS-$d"
	else cp -p "$out"/*-"$d"* "$t"/ && (cd "$t" && sha256sum --quiet -c "SHA256SUMS-$d"); fi
	echo "copied to $t, checksums ok"
done
echo "Public key fingerprints (public):"
gpg --batch --with-colons --list-keys | awk -F: '$1=="pub"{p=1; next} $1=="fpr"&&p{print "  " $10; p=0}'
