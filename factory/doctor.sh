#!/bin/bash
# shellcheck disable=SC2086  # $B, $R, $K...: paths from host.sh, without spaces (/srv/build)
# factory/doctor.sh: is the factory healthy? One line per check:
#   ok <check>            FAIL <check>: <reason>            skip <check>
# Exit status 0 when every check that ran is ok, 1 otherwise.
#
# Checks: tools (dch and friends), chroot:<tarball> (the sbuild tarballs in ~/.cache/sbuild, and
# sbuild's max_age kept off), clone:<repo> (no modified tracked file, can fast-forward), disk
# (/srv/build mounted, enough free space), archive-http (the local server answers), nas (ssh
# carbonian-nas, BatchMode), key (every SignWith key of reprepro has its secret key and can sign;
# nothing secret is printed), synclog (the same FAIL/WARN item in several recent sync runs), rust
# (rustup, every toolchain the carbonian clone's rust-toolchain.toml files pin, with the Rust target
# of every port of factory/ports.conf), x11:<port> (factory/x11-closure.sh: a fresh install of the
# carbonian-* packages pulls no X11 package that factory/x11-allow.conf does not list; the sync runs it
# once an hour, with the NAS check).
#
# doctor.sh --track also keeps a count of consecutive failures per check in
# $DOCTOR_STATE and, at the 3rd failure in a row, appends ONE entry to the control repository's
# inbox/pc.md, commits and pushes it (as "Carbonian Build"). It does not report the same check
# again until it has recovered. factory/sync.sh runs it on every sync (the NAS check once an hour).
#
# Overrides (for tests and odd setups), all optional:
#   DOCTOR_SKIP        names of checks not to run, e.g. "nas synclog"
#   DOCTOR_CACHE       sbuild tarball directory (~/.cache/sbuild)
#   DOCTOR_TARBALLS    tarball names (default: the chroot field of factory/ports.conf)
#   DOCTOR_CLONES      clone paths (~/src/{carbonian,shell,packaging,website,foot})
#   DOCTOR_NOFETCH=1   do not fetch; compare with the remote-tracking branch as it is
#   DOCTOR_STRICT_HEAD=1  a clone behind its upstream is a failure (right after the sync's pull)
#   DOCTOR_MIN_GB      free space wanted on /srv/build (20)
#   DOCTOR_URL         local archive URL (http://127.0.0.1:8089/carbonian.asc)
#   DOCTOR_NAS         ssh host (NAS_HOST of the host configuration: carbonian-nas)
#   DOCTOR_LOG, DOCTOR_RUNS, DOCTOR_REPEAT  sync.log, how many recent runs (6), how many of them (3)
#   DOCTOR_STATE       counters file (/srv/build/sync/doctor.state)
#   DOCTOR_THRESHOLD   consecutive failures before the inbox entry (3)
#   DOCTOR_CONTROL     control repository (CONTROL_REPO of the host configuration: /mnt/d/dev/carbonian
#                      on WSL); DOCTOR_INBOX=0 only logs
# The host configuration (factory/host.sh reads /etc/carbonian-factory.conf) gives the build disk
# (BUILD_ROOT, /srv/build), the clones, the control repository and the NAS; without it, the WSL defaults.
set -uo pipefail
# shellcheck source=host.sh
. "$(dirname "$(readlink -f "$0")")/host.sh"
# shellcheck source=ports.sh
PORTS_CONF=${PORTS_CONF:-$(dirname "$(readlink -f "$0")")/ports.conf}; . "$(dirname "$(readlink -f "$0")")/ports.sh"
B=$BUILD_ROOT
export GNUPGHOME=${GNUPGHOME:-$B/carbonian/gnupg}
SKIP=" ${DOCTOR_SKIP:-} "
CACHE=${DOCTOR_CACHE:-$HOME/.cache/sbuild}
# the chroot field of every port in factory/ports.conf, next to this script
TARBALLS=${DOCTOR_TARBALLS:-$(awk '!/^[[:space:]]*(#|$)/{printf "%s ", $4}' "$(dirname "$(readlink -f "$0")")/ports.conf" 2>/dev/null)}
TARBALLS=${TARBALLS:-trixie-amd64.tar trixie-armhf.tar trixie-arm64.tar}
CLONES=${DOCTOR_CLONES:-$CARBONIAN_SRC/carbonian $CARBONIAN_SRC/shell $CARBONIAN_SRC/packaging $CARBONIAN_SRC/website $CARBONIAN_SRC/foot}
MIN_GB=${DOCTOR_MIN_GB:-20}
URL=${DOCTOR_URL:-http://127.0.0.1:8089/carbonian.asc}
NAS=${DOCTOR_NAS:-$NAS_HOST}
LOG=${DOCTOR_LOG:-$B/logs/sync.log}
RUNS=${DOCTOR_RUNS:-6}; REPEAT=${DOCTOR_REPEAT:-3}
REPO=$B/carbonian/repo

ok() { echo "ok $1"; }
bad() { echo "FAIL $1: $2"; }
skipped() { case "$SKIP" in *" $1 "*|*" ${1%%:*} "*) echo "skip $1"; return 0 ;; esac; return 1; }

check_tools() {
	skipped tools && return
	local t miss=
	for t in dch dpkg-source dpkg-parsechangelog sbuild mmdebstrap reprepro rsync gpg curl flock; do
		command -v $t >/dev/null 2>&1 || miss="$miss $t"
	done
	[ -z "$miss" ] && ok tools || bad tools "missing:$miss"
}

check_chroots() {
	local n f
	for n in $TARBALLS; do
		skipped chroot:$n && continue
		f=$CACHE/$n
		if [ -L "$f" ] && [ ! -e "$f" ]; then bad chroot:$n "dangling symlink to $(readlink "$f")"
		elif [ ! -e "$f" ]; then bad chroot:$n "$f does not exist"
		elif [ ! -r "$f" ]; then bad chroot:$n "$f is not readable"
		elif [ ! -s "$f" ]; then bad chroot:$n "$f is empty"
		elif [ -z "$(tar -tf "$f" 2>/dev/null | head -n1)" ]; then bad chroot:$n "$f is not a readable tar"
		else ok chroot:$n; fi
	done
	# sbuild rebuilds a tarball it thinks too old from plain Debian unless max_age is -1 (it did once)
	skipped chroot:sbuildrc && return
	if grep -Eq '^\s*\$unshare_mmdebstrap_max_age\s*=\s*-1' ~/.sbuildrc 2>/dev/null; then ok chroot:sbuildrc
	else bad chroot:sbuildrc "~/.sbuildrc does not set \$unshare_mmdebstrap_max_age = -1"; fi
}

check_clones() {
	local c n dirty up behind
	for c in $CLONES; do
		n=clone:$(basename "$c")
		skipped $n && continue
		if ! git -C "$c" rev-parse --git-dir >/dev/null 2>&1; then bad $n "$c is not a git clone"; continue; fi
		dirty=$(git -C "$c" status --porcelain --untracked-files=no 2>/dev/null | awk '{print $NF}' | head -3 | tr '\n' ' ')
		if [ -n "$dirty" ]; then bad $n "modified tracked files: ${dirty% }"; continue; fi
		if ! up=$(git -C "$c" rev-parse --abbrev-ref --symbolic-full-name '@{u}' 2>/dev/null); then
			bad $n "no upstream branch"; continue; fi
		if [ "${DOCTOR_NOFETCH:-0}" != 1 ] && ! GIT_TERMINAL_PROMPT=0 timeout 60 git -C "$c" fetch -q 2>/dev/null; then
			bad $n "git fetch failed"; continue; fi
		if ! git -C "$c" merge-base --is-ancestor HEAD "$up" 2>/dev/null; then
			bad $n "HEAD has diverged from $up: cannot fast-forward"; continue; fi
		behind=$(git -C "$c" rev-list --count "HEAD..$up" 2>/dev/null)
		if [ "${DOCTOR_STRICT_HEAD:-0}" = 1 ] && [ "${behind:-0}" -gt 0 ]; then
			bad $n "$behind commits behind $up after the pull"; continue; fi
		ok $n
	done
}

check_disk() {
	skipped disk && return
	local free
	if ! build_root_ready; then
		if [ "$HOST_KIND" = native ]; then bad disk "$B is not mounted (sudo mount $B)"
		else bad disk "$B is not mounted (Start-ScheduledTask 'WSL build disk')"; fi
		return
	fi
	free=$(df --output=avail -BG $B | tail -1 | tr -dc 0-9)
	[ "${free:-0}" -ge "$MIN_GB" ] && ok disk || bad disk "only ${free}G free on $B (want ${MIN_GB}G)"
}

check_http() {
	skipped archive-http && return
	if curl -fsS --max-time 5 "$URL" 2>/dev/null | grep -q 'BEGIN PGP PUBLIC KEY BLOCK'; then ok archive-http
	else bad archive-http "$URL does not answer with the public key"; fi
}

check_nas() {
	skipped nas && return
	if timeout 20 ssh -o BatchMode=yes -o ConnectTimeout=8 "$NAS" true </dev/null >/dev/null 2>&1; then ok nas
	else bad nas "ssh $NAS does not answer (BatchMode, 8 s)"; fi
}

check_key() {
	skipped key && return
	local fprs f why=
	fprs=$(awk '/^SignWith:/{print $2}' $REPO/conf/distributions 2>/dev/null | sort -u)
	[ -n "$fprs" ] || { bad key "no SignWith in $REPO/conf/distributions"; return; }
	for f in $fprs; do
		# only the colon listing's validity field is looked at; nothing is exported or printed
		case "$(gpg --batch --with-colons --list-secret-keys "$f" 2>/dev/null | awk -F: '$1=="sec"{print $2; exit}')" in
			'') why="$why ${f: -16}: no secret key in $GNUPGHOME;" ; continue ;;
			e|r|d|i) why="$why ${f: -16}: expired, revoked or invalid;" ; continue ;;
		esac
		echo doctor | gpg --batch --pinentry-mode error -u "$f" --clearsign >/dev/null 2>&1 \
			|| why="$why ${f: -16}: cannot sign unattended;"
	done
	[ -z "$why" ] && ok key || bad key "${why% ;}"
}

check_synclog() {
	skipped synclog && return
	[ -r "$LOG" ] || { bad synclog "$LOG is not readable"; return; }
	local rep
	# runs end with "=== <date> sync done"; an item is "FAIL x" or "WARN x" (its first two words)
	rep=$(tail -n 4000 "$LOG" | awk -v runs="$RUNS" -v need="$REPEAT" '
		/^(FAIL|WARN) / { k = $1 " " $2; sub(/:$/, "", k); cur[k] = 1; next }
		/^=== .* sync done/ { n++; for (k in cur) seen[n, k] = 1; delete cur; next }
		END {
			for (key in seen) { split(key, p, SUBSEP); if (p[1] > n - runs) cnt[p[2]]++ }
			for (k in cnt) if (cnt[k] >= need) printf "%s (%d of the last %d runs); ", k, cnt[k], runs
		}')
	[ -z "$rep" ] && ok synclog || bad synclog "repeated: ${rep%; }"
}

check_rust() {
	skipped rust && return
	local ru=${CARGO_HOME:-$HOME/.cargo}/bin/rustup pin have t miss='' targets
	[ -x "$ru" ] || ru=$(command -v rustup || echo "$ru")   # Debian's rustup package: /usr/bin/rustup
	[ -x "$ru" ] || { bad rust "no rustup ($ru): factory/rebuild.sh installs it"; return; }
	targets=$(for a in $(port_table | awk '{print $3}' | sort -u); do rust_target "$a"; done)
	for pin in $(rust_pins "$CARBONIAN_SRC/carbonian"); do
		have=$("$ru" target list --installed --toolchain "$pin" 2>/dev/null)
		[ -n "$have" ] || { miss="$miss $pin"; continue; }
		for t in $targets; do grep -qx "$t" <<< "$have" || miss="$miss $pin:$t"; done
	done
	[ -z "$miss" ] && ok rust || bad rust "missing toolchains or targets:$miss (factory/rebuild.sh installs them)"
}

check_x11() {
	local p any=0
	for p in $(ports); do skipped "x11:$p" || any=1; done   # one counter per port, kept while skipped
	[ $any = 1 ] || return
	local out
	out=$(timeout 240 "$(dirname "$(readlink -f "$0")")/x11-closure.sh" --check $(for p in $(ports); do case "$SKIP" in *" x11 "*|*" x11:$p "*) ;; *) echo "$p" ;; esac; done) 2>&1)
	grep -E '^(ok|FAIL) x11:' <<< "$out" || bad x11 "x11-closure.sh gave no answer (timeout?): $(tail -1 <<< "$out")"
}

run_checks() {
	check_tools; check_chroots; check_clones; check_disk; check_http; check_nas; check_key; check_synclog; check_rust; check_x11
}

# --track: counters, and the inbox entry at the threshold
track() {
	local state=${DOCTOR_STATE:-$B/sync/doctor.state} thr=${DOCTOR_THRESHOLD:-3}
	local ctl=${DOCTOR_CONTROL:-$CONTROL_REPO} out line st name reason cnt rep new
	out=$(run_checks); echo "$out"
	mkdir -p "$(dirname "$state")"; touch "$state"
	new=$(mktemp)
	# state lines: <check> <consecutive failures> <reported 0|1>
	while read -r st name reason; do
		name=${name%:}
		[ "$st" = skip ] && { awk -v n="$name" '$1==n' "$state" >> "$new"; continue; }
		read -r cnt rep < <(awk -v n="$name" '$1==n{print $2, $3}' "$state")
		cnt=${cnt:-0}; rep=${rep:-0}
		if [ "$st" = ok ]; then
			[ "$rep" = 1 ] && echo "doctor: $name recovered (it had been reported to inbox/pc.md)"
			continue
		fi
		cnt=$((cnt + 1))
		if [ "$cnt" -ge "$thr" ] && [ "$rep" = 0 ]; then
			if report "$ctl" "$name" "$reason" "$cnt"; then rep=1; fi
		fi
		echo "$name $cnt $rep" >> "$new"
	done <<< "$out"
	mv "$new" "$state"
	# an entry committed but not pushed (network down): push it now
	[ -f "$state.push" ] && [ "${DOCTOR_INBOX:-1}" = 1 ] && ctlgit "$ctl" push -q 2>/dev/null && rm -f "$state.push"
	! grep -q '^FAIL ' <<< "$out"
}

ctlgit() { local c=$1; shift; GIT_TERMINAL_PROMPT=0 timeout 120 git -C "$c" -c user.name="Carbonian Build" -c user.email="carbonian@localhost" "$@"; }

report() {   # report <control repo> <check> <reason> <count>
	local ctl=$1 name=$2 reason=$3 cnt=$4 state=${DOCTOR_STATE:-$B/sync/doctor.state} srcs=$CARBONIAN_SRC
	[ "$srcs" != "$HOME/src" ] || srcs='~/src'   # as the docs name it
	if [ "${DOCTOR_INBOX:-1}" != 1 ]; then echo "doctor: $name failed $cnt times in a row (inbox off)"; return 0; fi
	[ -f "$ctl/inbox/pc.md" ] || { echo "doctor: cannot report $name: no $ctl/inbox/pc.md"; return 1; }
	ctlgit "$ctl" pull -q --rebase --autostash >/dev/null 2>&1 || echo "doctor: pull of $ctl failed (committing anyway)"
	printf '\n## %s from factory: %s failing\n%s\nIt failed %s factory syncs in a row (one every 10 min). Details: %s/sync/doctor.out; run\n%s/carbonian/factory/doctor.sh by hand to see every check. No new entry for this check until it recovers.\nack:\n' \
		"$(date '+%d/%m %H:%M')" "$name" "$reason" "$cnt" "$B" "$srcs" >> "$ctl/inbox/pc.md"
	if ! ctlgit "$ctl" commit -q -m "inbox/pc: factory: $name failing" -- inbox/pc.md >/dev/null 2>&1; then
		echo "doctor: commit of the inbox entry for $name failed"; return 1
	fi
	echo "doctor: reported $name to inbox/pc.md"
	if ! ctlgit "$ctl" push -q >/dev/null 2>&1; then
		ctlgit "$ctl" pull -q --rebase --autostash >/dev/null 2>&1
		ctlgit "$ctl" push -q >/dev/null 2>&1 || { echo "doctor: push failed, retried next run"; touch "$state.push"; }
	fi
	return 0
}

case "${1:-}" in
	--track) track ;;
	'') out=$(run_checks); echo "$out"; ! grep -q '^FAIL ' <<< "$out" ;;
	*) echo "usage: doctor.sh [--track]" >&2; exit 2 ;;
esac
