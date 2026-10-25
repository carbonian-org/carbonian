#!/bin/bash
# shellcheck disable=SC2088  # "~/..." in messages is meant literally
# factory/rebuild.sh: make the Carbonian factory on a fresh WSL Debian 13 from the repositories, or
# compare a live factory with what it would make (H5). factory/INVENTORY.md lists every part, why
# it is there and how it was first made.
#
#   rebuild.sh --check            report each part: ok, DIFF, MISSING or info; change nothing.
#                                 Exit 1 when something is DIFF or MISSING. Safe on the live factory.
#   rebuild.sh [options]          make what is missing; what exists is left alone (idempotent)
#     --restore DIR               the archive from a key backup (factory/key-backup.md): the signing
#                                 keys (gpg asks the passphrase on this terminal), reprepro conf/ and db/;
#                                 then the pool from the NAS. Only into an empty place: never over keys or a db.
#     --disk DEV                  a new, empty build disk: its fstab line by UUID (format it first:
#                                 sudo mkfs.ext4 -L carbonian-build DEV)
#     --no-chroots                skip the chroot recipes (hours: the Raspbian mirror and the baked chroot)
#
# The Windows side is printed, never done: the VHDX (H:\wsl\build.vhdx, attached by
# host/mount-build.ps1) and the scheduled tasks (host/scheduled-tasks.ps1).
# Contents (units, conf, manifests, package list) come from the checkout this script is in; the
# links in /srv/build point at the factory's own clones in $CARBONIAN_SRC (~/src), as they must.
# Environment: CARBONIAN_SRC (~/src), CHROOT_ARCHES (the plain Debian sbuild tarballs; default: the
# arch of every debian port in factory/ports.conf).
set -uo pipefail
R=$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)
SRC=${CARBONIAN_SRC:-$HOME/src}; FS=$SRC/carbonian/factory
B=/srv/build; C=$B/chroots; CACHE=$HOME/.cache/sbuild; REPO=$B/carbonian/repo
GNUPG=$B/carbonian/gnupg; NAS=carbonian-nas; NASDIR=carbonian/www/carbonian
CONTROL=/mnt/d/dev/carbonian
ports_debian() { awk '!/^#/ && NF >= 5 && $5 == "debian" {print $3}' "$R/factory/ports.conf" 2>/dev/null | tr '\n' ' '; }
CHROOT_ARCHES=${CHROOT_ARCHES:-$(ports_debian)}; CHROOT_ARCHES=${CHROOT_ARCHES:-amd64 arm64}
REPOS="carbonian shell packaging website"
# /srv/build/<name> links: required for sync.sh (the Windows task runs /srv/build/sync.sh) and for
# every factory file a script calls as $B/<name>; the other top-level files may have a link (old
# habits, typing /srv/build/x.sh by hand) and are checked only when they do. Scripts that find
# their siblings themselves (readlink -f "$0") need none; these are run from the repo:
NOLINK="doctor.sh key-backup.sh key-restore-drill.sh rebuild.sh mk-chroot.sh"
UNITS="build-mirror carbonian-repo-http"

CHECK=0; RESTORE=; DISK=; CHROOTS=1
while [ $# -gt 0 ]; do
	case $1 in
		--check) CHECK=1 ;;
		--restore) RESTORE=${2:?--restore DIR}; shift ;;
		--disk) DISK=${2:?--disk DEV}; shift ;;
		--no-chroots) CHROOTS=0 ;;
		-h|--help) sed -n '3,/^set -uo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
		*) echo "rebuild.sh: unknown option $1 (--help)" >&2; exit 2 ;;
	esac; shift
done

nd=0
ok()   { printf 'ok       %s\n' "$*"; }
bad()  { printf 'DIFF     %s\n' "$*"; nd=$((nd + 1)); }
miss() { printf 'MISSING  %s\n' "$*"; nd=$((nd + 1)); }
info() { printf 'info     %s\n' "$*"; }
made() { printf 'made     %s\n' "$*"; }
manual() { printf 'MANUAL   %s\n' "$*"; nd=$((nd + 1)); }
section() { printf '\n== %s\n' "$*"; }
# fix <what> <command...>: in --check, report what would be done; otherwise do it
fix() { local what=$1; shift; if [ $CHECK = 1 ]; then return 0; fi; if "$@"; then made "$what"; nd=$((nd - 1)); else echo "FAILED   $what"; return 1; fi; }
same() { [ -f "$1" ] && [ -f "$2" ] && cmp -s "$1" "$2"; }

# --- 1. the distribution -------------------------------------------------------------------
os() {
	section "WSL Debian"
	case $(cat /etc/debian_version 2>/dev/null) in 13*) ok "Debian $(cat /etc/debian_version)" ;; *) bad "Debian $(cat /etc/debian_version 2>/dev/null): the factory is made on Debian 13 (trixie)" ;; esac
	if grep -Eq '^\s*systemd\s*=\s*true' /etc/wsl.conf 2>/dev/null; then ok "systemd on (/etc/wsl.conf)"
	else miss "systemd=true in /etc/wsl.conf [boot] (then wsl --shutdown)"
		fix "systemd=true in /etc/wsl.conf" sh -c 'printf "[boot]\nsystemd=true\n" | sudo tee -a /etc/wsl.conf >/dev/null'; fi
	if sudo -n true 2>/dev/null; then ok "sudo without a password"
	else manual "sudo without a password: echo '$USER ALL=(ALL) NOPASSWD: ALL' | sudo tee /etc/sudoers.d/90-$USER-nopasswd"; fi
}

packages() {
	section "packages (host/packages.txt)"
	local want missing p
	want=$(sed 's/#.*//' "$R/host/packages.txt" | tr -s ' \t' '\n' | grep -v '^$')
	missing=$(for p in $want; do dpkg-query -W -f='${db:Status-Abbrev}' "$p" 2>/dev/null | grep -q '^ii' || echo "$p"; done)
	if [ -z "$missing" ]; then ok "$(echo $want | wc -w) packages installed"
	else miss "packages: $(echo $missing)"
		fix "packages installed" sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q $missing; fi
}

system() {
	section "users and emulation"
	if grep -q "^$USER:" /etc/subuid 2>/dev/null && grep -q "^$USER:" /etc/subgid 2>/dev/null; then ok "subuid/subgid for $USER (sbuild unshare)"
	else miss "subuid/subgid for $USER"; fix "subuid/subgid" sudo usermod --add-subuids 100000-165535 --add-subgids 100000-165535 "$USER"; fi
	if id -nG | tr ' ' '\n' | grep -qx sbuild; then ok "$USER in group sbuild"
	else miss "$USER in group sbuild"; fix "group sbuild" sudo usermod -aG sbuild "$USER"; fi
	local a
	for a in arm aarch64 riscv64; do
		if grep -qx enabled /proc/sys/fs/binfmt_misc/qemu-$a 2>/dev/null; then ok "binfmt qemu-$a"
		else miss "binfmt qemu-$a (qemu-user-binfmt)"; fix "binfmt" sudo systemctl restart systemd-binfmt; fi
	done
}

# --- 2. the build disk ---------------------------------------------------------------------
disk() {
	section "build disk /srv/build"
	local line; line=$(cat "$R/host/fstab.srv-build")
	if [ -n "$DISK" ]; then
		local uuid; uuid=$(sudo blkid -s UUID -o value "$DISK") || { echo "FAILED   blkid $DISK"; exit 1; }
		line="UUID=$uuid /srv/build ext4 defaults,noatime,nofail 0 0"
	fi
	if grep -qF "$line" /etc/fstab; then ok "fstab: $line"
	elif grep -q ' /srv/build ' /etc/fstab; then bad "fstab names another disk for /srv/build than host/fstab.srv-build (a new disk: --disk DEV)"
	else miss "fstab line for /srv/build"
		fix "fstab line" sh -c "sudo mkdir -p /srv/build && echo '$line' | sudo tee -a /etc/fstab >/dev/null"; fi
	if mountpoint -q $B; then ok "/srv/build mounted ($(df -h --output=size,avail $B | tail -1 | tr -s ' '))"
	else
		manual "/srv/build is not mounted. Windows, elevated: copy host\\mount-build.ps1 to H:\\wsl\\, then
         Start-ScheduledTask 'WSL build disk' (or run the script). A new disk: New-VHD H:\\wsl\\build.vhdx
         -SizeBytes 200GB -Dynamic; wsl --mount --vhd H:\\wsl\\build.vhdx --bare; in WSL lsblk, mkfs.ext4, --disk DEV"
		[ $CHECK = 1 ] || { echo "rebuild.sh: nothing more can be made without /srv/build"; exit 1; }
		return
	fi
	[ "$(stat -c %U $B)" = "$USER" ] && ok "/srv/build owned by $USER" || { bad "/srv/build owned by $(stat -c %U $B)"; fix "owner of /srv/build" sudo chown "$USER:" $B; }
	if [ -e /mnt/h/wsl/mount-build.ps1 ]; then
		same /mnt/h/wsl/mount-build.ps1 "$R/host/mount-build.ps1" && ok "H:\\wsl\\mount-build.ps1 = host/mount-build.ps1" || bad "H:\\wsl\\mount-build.ps1 differs from host/mount-build.ps1"
	else info "H:\\wsl\\mount-build.ps1 not visible from WSL (/mnt/h)"; fi
}

# --- 3. the clones -------------------------------------------------------------------------
clones() {
	section "clones in $SRC"
	local r url
	for r in $REPOS; do
		url=https://github.com/carbonian-org/$r.git
		if [ -d "$SRC/$r/.git" ]; then
			[ "$(git -C "$SRC/$r" remote get-url origin 2>/dev/null)" = "$url" ] && ok "$r ($url, $(git -C "$SRC/$r" rev-parse --abbrev-ref HEAD))" || bad "$r: origin is $(git -C "$SRC/$r" remote get-url origin), not $url"
		else miss "$SRC/$r"; fix "clone of $r" git clone -q "$url" "$SRC/$r"; fi
	done
	if git config --global --get-regexp '^credential\..*github\.com.*helper' >/dev/null 2>&1 || git config --global --get credential.helper >/dev/null 2>&1; then ok "git credential helper for github.com (the repositories are private)"
	else manual "a git credential helper for https://github.com (a token that reads carbonian-org and pushes the control repo)"; fi
}

# --- 4. /srv/build layout and links ------------------------------------------------------------
expected_links() {   # "<link> <target> <required|optional>" per line
	local f n need
	need=" sync.sh $(find "$R/factory" "$R/branding" -name '*.sh' -not -path '*/attic/*' -exec cat {} + 2>/dev/null \
		| grep -oE '(\$B|/srv/build)/[A-Za-z0-9_.+-]+' | sed 's|.*/||' | sort -u | tr '\n' ' ')"
	for f in "$R"/factory/*; do
		[ -f "$f" ] || continue; n=$(basename "$f")
		case $n in *.sh|*.txt|*.config|*.conf) ;; *) continue ;; esac
		case " $NOLINK " in *" $n "*) continue ;; esac
		case $need in *" $n "*) echo "$B/$n $FS/$n required" ;; *) echo "$B/$n $FS/$n optional" ;; esac
	done
	echo "$B/overrides $FS/overrides required"
	echo "$B/patches $SRC/packaging/patches required"
	echo "$B/obsian carbonian required"
	echo "$HOME/.sbuildrc $FS/sbuildrc required"
}

layout() {
	section "/srv/build layout"
	local d missing=
	for d in tmp work work-x86 work-arm64 logs logs/sbuild logs/sbuild-x86 logs/sbuild-arm64 src src-arm64 locks mirror deps chroots carbonian sync kernel-x86; do
		[ -d $B/$d ] || missing="$missing $d"
	done
	[ -z "$missing" ] && ok "directories" || { miss "directories:$missing"; fix "directories" sh -c "cd $B && mkdir -p$missing"; }

	section "links (scripts run from the clones: what runs is what is versioned)"
	local l t kind cur nok=0 nopt=0 names=" "
	while read -r l t kind; do
		names="$names$l "
		cur=$(readlink "$l" 2>/dev/null)
		if [ "$cur" = "$t" ]; then nok=$((nok + 1))
		elif [ -e "$l" ] && [ ! -L "$l" ]; then bad "$l is a file, not a link to $t"
		elif [ -n "$cur" ]; then bad "$l -> $cur (want $t)"; fix "$l -> $t" ln -sfn "$t" "$l"
		elif [ "$kind" = optional ]; then nopt=$((nopt + 1))
		else miss "$l -> $t"; fix "$l -> $t" ln -sfn "$t" "$l"; fi
	done < <(expected_links)
	ok "$nok links as expected ($nopt factory scripts without a link, not needed: they are run from the repo)"
	for l in $B/*; do
		[ -L "$l" ] || continue
		case " $names " in *" $l "*) continue ;; esac
		t=$(readlink "$l")
		case $t in "$SRC"/*) ;; *) continue ;; esac
		if [ ! -e "$l" ]; then bad "$l -> $t: dangling (a script that left factory/)"; fix "removed dangling $l" rm -f "$l"
		else bad "$l -> $t: not a factory script of this checkout (factory/attic? remove the link)"; fi
	done
	for l in $B/*.sh; do [ -f "$l" ] && [ ! -L "$l" ] && info "local script, not in git: $l"; done
	# the base's data: the manifests are the versioned copy
	same $B/all-sources.txt "$R/manifests/all-sources.txt" && ok "all-sources.txt = manifests/" \
		|| { [ -f $B/all-sources.txt ] && bad "all-sources.txt differs from manifests/all-sources.txt (mk-baked.sh reads it)" || { miss "all-sources.txt"; fix "all-sources.txt" cp "$R/manifests/all-sources.txt" $B/; }; }
	same $B/deps/freq.txt "$R/manifests/freq.txt" && ok "deps/freq.txt = manifests/" \
		|| { [ -f $B/deps/freq.txt ] && bad "deps/freq.txt differs from manifests/freq.txt" || { miss "deps/freq.txt"; fix "deps/freq.txt" cp "$R/manifests/freq.txt" $B/deps/; }; }
}

# --- 5. services ---------------------------------------------------------------------------
services() {
	section "services"
	local u port
	for u in $UNITS; do
		if same /etc/systemd/system/$u.service "$R/host/$u.service"; then ok "$u.service = host/$u.service"
		elif [ -f /etc/systemd/system/$u.service ]; then bad "$u.service differs from host/$u.service"
		else miss "$u.service"; fix "$u.service" sh -c "sudo install -m644 '$R/host/$u.service' /etc/systemd/system/ && sudo systemctl daemon-reload"; fi
		if [ "$(systemctl is-enabled $u 2>/dev/null)" = enabled ] && systemctl is-active -q $u; then ok "$u enabled and running"
		else miss "$u not enabled/running"; fix "$u enabled" sudo systemctl enable --now $u; fi
	done
	for port in 8088/Packages 8089/carbonian.asc; do
		curl -fsS --max-time 5 -o /dev/null http://127.0.0.1:$port && ok "http://127.0.0.1:$port answers" || bad "http://127.0.0.1:$port does not answer"
	done
	systemctl is-active -q apt-cacher-ng 2>/dev/null && info "apt-cacher-ng runs (cache /srv/build/apt-cache, last written 13/10): nothing in the factory uses it; rebuild does not install it"
}

# --- 6. chroots ----------------------------------------------------------------------------
istar() { [ -s "$1" ] && [ -n "$(tar -tf "$1" 2>/dev/null | head -n1)" ]; }
chroots() {
	section "chroots (factory/mk-chroot.sh)"
	local mk="$R/factory/mk-chroot.sh" a
	run() { [ $CHROOTS = 1 ] && fix "chroot $*" "$mk" "$@"; }
	istar $C/raspbian-trixie-armhf.tar && ok "raspbian-trixie-armhf.tar" || { miss "chroots/raspbian-trixie-armhf.tar"; run raspbian; }
	if sudo -n test -x $C/tools/usr/bin/apt-get 2>/dev/null; then
		sudo -n grep -qs '^deb-src ' $C/tools/etc/apt/sources.list.d/src.list && ok "tools chroot (deb-src)" || bad "tools chroot has no deb-src line"
	else miss "chroots/tools"; run tools; fi
	[ -x $B/xgcc/usr/local/bin/gcc ] && [ -d $B/xgcc/opt/xgcc ] && ok "xgcc (native armhf cross gcc bundle)" || { miss "xgcc"; run xgcc; }
	if [ -s $B/mirror/Packages ]; then ok "mirror: $(grep -c '^Package:' $B/mirror/Packages) entries, $(find $B/mirror -maxdepth 1 -name '*.deb' | wc -l) .debs"
	else miss "mirror (Raspbian build-deps)"; run mirror; fi
	istar $C/raspbian-trixie-armhf-baked.tar && ok "raspbian-trixie-armhf-baked.tar" || { miss "chroots/raspbian-trixie-armhf-baked.tar"; run baked; }
	[ "$(readlink $CACHE/trixie-armhf.tar 2>/dev/null)" = $C/raspbian-trixie-armhf-baked.tar ] && ok "~/.cache/sbuild/trixie-armhf.tar -> baked" \
		|| { miss "~/.cache/sbuild/trixie-armhf.tar -> $C/raspbian-trixie-armhf-baked.tar"; fix "trixie-armhf.tar link" sh -c "mkdir -p $CACHE && ln -sfn $C/raspbian-trixie-armhf-baked.tar $CACHE/trixie-armhf.tar"; }
	for a in $CHROOT_ARCHES; do
		istar $CACHE/trixie-$a.tar && ok "~/.cache/sbuild/trixie-$a.tar" || { miss "~/.cache/sbuild/trixie-$a.tar"; run debian $a; }
	done
	for a in $CACHE/trixie-*.tar; do
		[ -e "$a" ] || continue; a=$(basename "$a" .tar); a=${a#trixie-}
		case " armhf $CHROOT_ARCHES " in *" $a "*) ;; *) info "also in ~/.cache/sbuild: trixie-$a.tar* (CHROOT_ARCHES does not list it)" ;; esac
	done
	sudo -n test -d $C/dev 2>/dev/null && info "chroots/dev ($(sudo -n du -sh $C/dev 2>/dev/null | cut -f1)): devchroot.sh's, now in factory/attic; can be removed"
}

# --- 7. the archive ------------------------------------------------------------------------
restore_keys() {   # restore_keys DIR DATE: key-backup.md "Restoring for real", step 2
	local dir=$1 d=$2 f
	[ -t 0 ] || { echo "rebuild.sh: the passphrase is typed on a terminal: run --restore interactively"; return 1; }
	install -d -m700 $GNUPG
	GNUPGHOME=$GNUPG gpg --pinentry-mode loopback --decrypt "$dir/carbonian-archive-secret-keys-$d.asc.gpg" | GNUPGHOME=$GNUPG gpg --batch --import
	GNUPGHOME=$GNUPG gpg --batch --import-ownertrust "$dir/carbonian-archive-ownertrust-$d.txt"
	GNUPGHOME=$GNUPG gpg --pinentry-mode loopback --decrypt "$dir/carbonian-archive-revocs-$d.tar.gpg" | tar -C $GNUPG -xf -
	for f in $(awk '/^SignWith:/{print $2}' $REPO/conf/distributions 2>/dev/null "$R/repo/conf/distributions" | sort -u); do
		GNUPGHOME=$GNUPG gpg --fingerprint "$f" | sed 's/^/    /'
	done
	echo "    compare these fingerprints with the table in factory/key-backup.md"
}

archive() {
	section "archive $REPO"
	local d='' f fprs s nl nr
	if [ -n "$RESTORE" ]; then
		d=$(ls "$RESTORE"/SHA256SUMS-* 2>/dev/null | sed 's/.*SHA256SUMS-//' | sort | tail -1)
		[ -n "$d" ] || { echo "rebuild.sh: no SHA256SUMS-<date> in $RESTORE"; exit 1; }
		(cd "$RESTORE" && sha256sum --quiet -c "SHA256SUMS-$d") || { echo "rebuild.sh: the backup of $d does not match its SHA256SUMS"; exit 1; }
		info "restoring from the backup of $d in $RESTORE"
	fi
	mkdir -p $REPO 2>/dev/null || true
	# conf/ and db/: from the backup when there is one, else conf/ from repo/conf (an empty archive)
	if [ -f $REPO/db/packages.db ]; then ok "reprepro db"
	elif [ -n "$RESTORE" ]; then miss "reprepro db"; fix "conf/ and db/ from reprepro-state-$d.tar.gz" tar -C $REPO -xzf "$RESTORE/reprepro-state-$d.tar.gz"
	else miss "reprepro db (--restore DIR brings it back; without it the sync starts an empty archive)"; fi
	if same $REPO/conf/distributions "$R/repo/conf/distributions"; then ok "conf/distributions = repo/conf/distributions ($(grep -c '^Codename:' $REPO/conf/distributions) suites)"
	elif [ -f $REPO/conf/distributions ]; then bad "conf/distributions differs from repo/conf/distributions (a suite added on the factory only? copy it to the repo)"
	else miss "conf/distributions"; fix "conf/ from repo/conf" cp -r "$R/repo/conf" $REPO/; fi
	if same $REPO/conf/options "$R/repo/conf/options"; then ok "conf/options"
	elif [ -f $REPO/conf/options ]; then bad "conf/options: $(grep basedir $REPO/conf/options) (repo/conf: $(grep basedir "$R/repo/conf/options")); the same place through the obsian link"
	fi
	same $REPO/carbonian.asc "$R/repo/carbonian.asc" && ok "carbonian.asc = repo/carbonian.asc" \
		|| { [ -f $REPO/carbonian.asc ] && bad "carbonian.asc differs from repo/carbonian.asc" || { miss "carbonian.asc"; fix "carbonian.asc" sh -c "cp '$R/repo/carbonian.asc' $REPO/ && gpg --dearmor < $REPO/carbonian.asc > $REPO/carbonian.gpg"; }; }
	# the signing keys: only listed, never exported
	fprs=$(awk '/^SignWith:/{print $2}' $REPO/conf/distributions 2>/dev/null | sort -u)
	if [ -d $GNUPG ] && [ "$(stat -c %a $GNUPG)" = 700 ]; then ok "gnupg home (mode 700)"; else miss "gnupg home $GNUPG"; fi
	for f in $fprs; do
		if GNUPGHOME=$GNUPG gpg --batch --with-colons --list-secret-keys "$f" 2>/dev/null | grep -q '^sec'; then ok "secret key ${f: -16} (SignWith)"
		elif [ -n "$RESTORE" ]; then miss "secret key ${f: -16}"; fix "the signing keys from the backup of $d" restore_keys "$RESTORE" "$d"
		else miss "secret key ${f: -16}: factory/key-backup.md, or --restore DIR"; fi
	done
	# dists/ and pool/: the NAS has the published copy
	for s in $(awk '/^Codename:/{print $2}' $REPO/conf/distributions 2>/dev/null); do
		[ -f $REPO/dists/$s/InRelease ] || miss "dists/$s/InRelease"
	done
	nl=$(find $REPO/pool -type f 2>/dev/null | wc -l)
	nr=$(timeout 30 ssh -o BatchMode=yes -o ConnectTimeout=8 $NAS "find $NASDIR/pool -type f | wc -l" </dev/null 2>/dev/null)
	if [ "$nl" -gt 0 ] && [ "$nl" = "$nr" ]; then ok "pool: $nl files, the same count on the NAS"
	elif [ "$nl" -gt 0 ]; then bad "pool: $nl files here, ${nr:-?} on the NAS ($NAS:$NASDIR; the sync rsyncs after each publish)"
	else miss "pool (the NAS has ${nr:-?} files)"
		[ -f $REPO/db/packages.db ] && fix "pool and dists from the NAS" sh -c "rsync -a $NAS:$NASDIR/pool $NAS:$NASDIR/dists $REPO/ && reprepro -b $REPO check && reprepro -b $REPO checkpool fast && GNUPGHOME=$GNUPG reprepro -b $REPO export"
	fi
	[ -d $B/carbonian/key-backup ] && info "carbonian/key-backup/ exists (made 18/10, before key-backup.sh; not read here)"
}

# --- 8. access and the Windows side -----------------------------------------------------------
access() {
	section "access (names only, nothing secret is read)"
	local h
	for h in carbonian-nas carbonian-pi carbonian-dell; do
		grep -Eq "^\s*Host\s+(.*\s)?$h(\s|$)" ~/.ssh/config 2>/dev/null && ok "~/.ssh/config: Host $h" || manual "~/.ssh/config: Host $h (CLAUDE.md has the address; the key is the user's)"
	done
	timeout 20 ssh -o BatchMode=yes -o ConnectTimeout=8 $NAS true </dev/null >/dev/null 2>&1 && ok "ssh $NAS (publishing)" || bad "ssh $NAS does not answer (BatchMode)"
	git -C $CONTROL rev-parse --git-dir >/dev/null 2>&1 && ok "control repository $CONTROL (the doctor's inbox)" || manual "control repository at $CONTROL (doctor.sh --track reports there)"
}

windows() {
	section "Windows scheduled tasks (host/scheduled-tasks.ps1; printed, never registered)"
	local ps=$R/host/scheduled-tasks.ps1 name var want have
	if ! command -v powershell.exe >/dev/null 2>&1; then info "powershell.exe not reachable from WSL: compare by hand"; return; fi
	for name in "WSL build disk:DiskArgs" "Carbonian factory sync:SyncArgs" "Carbonian kernel follow:KernelArgs"; do
		var=${name##*:}; name=${name%:*}
		want=$(awk -v v="\$$var = @'" '$0==v{f=1; next} f&&/^'"'"'@/{exit} f' "$ps")
		have=$(powershell.exe -NoProfile -NonInteractive -Command "(Get-ScheduledTask -TaskName '$name' -ErrorAction SilentlyContinue).Actions[0].Arguments" 2>/dev/null | tr -d '\r')
		if [ -z "$have" ]; then miss "task '$name'"
		elif [ "$have" = "$want" ]; then ok "task '$name'"
		else bad "task '$name': its action differs from host/scheduled-tasks.ps1"; printf '         live: %s\n         repo: %s\n' "$have" "$want"; fi
	done
	[ $CHECK = 1 ] || { [ $nd -gt 0 ] && echo "         to register them: elevated PowerShell, powershell -ExecutionPolicy Bypass -File host\\scheduled-tasks.ps1"; }
}

echo "rebuild.sh $([ $CHECK = 1 ] && echo --check || echo make) at $(date -Is); contents from $R, links into $SRC"
os; packages; system; disk; clones; layout; services; chroots; archive; access; windows
if [ $CHECK = 0 ] && mountpoint -q $B && [ -x "$R/factory/doctor.sh" ]; then
	section "doctor"; "$R/factory/doctor.sh" || true
fi
printf '\n%s\n' "$([ $nd = 0 ] && echo "rebuild.sh: everything as expected" || echo "rebuild.sh: $nd item(s) DIFF, MISSING or MANUAL")"
[ $nd = 0 ]
