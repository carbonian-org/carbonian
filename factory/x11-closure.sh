#!/bin/bash
# factory/x11-closure.sh: the X11 packages a fresh install of Carbonian pulls in, per port of factory/ports.conf.
# Resolves like a new machine: empty dpkg status, no recommends (Carbonian's apt.conf.d/99carbonian), the
# port's suite pinned at 700 over its base (Debian trixie, or Raspbian for pi2), and the roots installed at once:
# carbonian-desktop and every carbonian-* package of the suite (carbonian-dev-tools, -home, -notebook...).
# Carbonian is Wayland only: an X server, XWayland or an X client library in that set is a defect, unless
# factory/x11-allow.conf lists it for the port, with the reason (what still needs it).
#   x11-closure.sh [--check] [port...]   (default: every port)
#   prints, per port: "ok x11:<port> (<n> allowed: ...)" or "FAIL x11:<port>: <pkg> <- <who depends on it>..."
#   --check: exit 1 when a port fails. Without it, also lists every X package with what depends on it.
# The apt state lives in $BUILD_ROOT/sync/x11-apt/<port> (lists refreshed each run: If-Modified-Since, cheap).
# Raspbian's and the local archive's indexes are read with trusted=yes: nothing is installed, only simulated.
set -uo pipefail
F=$(dirname "$(readlink -f "$0")"); . "$F/host.sh"; . "$F/ports.sh"
B=$BUILD_ROOT; R=$B/carbonian/repo
check=0; [ "${1:-}" = --check ] && { check=1; shift; }
# what counts as X11: servers, XWayland, the X client libraries, GLX, Tk (a toolkit drawn in X windows)
XRE='^(xserver-.*|xwayland|xorg|xinit|x11-common|x11-utils|x11-xserver-utils|xauth|libx11-.*|libxcb.*|libxext6|libxrender1|libxt6.*|libsm6|libice6|libxft2|libxss1|libxmu.*|libxaw7|libxi6|libxtst6|libxrandr2|libxinerama1|libxcursor1|libxcomposite1|libxdamage1|libxfixes3|libxkbfile1|libxpm4|libxv1|libxxf86.*|libxau6|libxdmcp6|libxshmfence1|libxkbcommon-x11-0|libxcvt0|libxpresent1|libxres1|libvdpau1|libgl1|libglx.*|libgl1-mesa-glx|libtk8.6|tk8.6.*|libgtk2.0-0.*)$'
ports=("$@"); [ ${#ports[@]} -gt 0 ] || mapfile -t ports < <(ports)
rc=0
for port in "${ports[@]}"; do
	pv=$(port_vars "$port") || { echo "FAIL x11:$port: no such port"; rc=1; continue; }; eval "$pv"
	# a frozen port gets no rebuilds (factory/ports.conf), so its closure cannot follow: not checked
	if [ "$P_FROZEN" = yes ]; then echo "ok x11:$port (frozen: not checked)"; continue; fi
	W=$B/sync/x11-apt/$port; mkdir -p $W/lists/partial $W/cache/archives/partial $W/parts; : > $W/status
	if [ "$P_BASE" = raspbian ]; then
		echo "deb [trusted=yes arch=$P_ARCH] http://raspbian.raspberrypi.com/raspbian/ trixie main contrib non-free rpi" > $W/sources.list
	else
		printf 'deb [arch=%s] http://deb.debian.org/debian trixie main\ndeb [arch=%s] http://deb.debian.org/debian trixie-updates main\ndeb [arch=%s] http://security.debian.org/debian-security trixie-security main\n' \
			$P_ARCH $P_ARCH $P_ARCH > $W/sources.list
	fi
	echo "deb [trusted=yes arch=$P_ARCH] file:$R $P_SUITE main" >> $W/sources.list
	printf 'Package: *\nPin: release o=Carbonian\nPin-Priority: 700\n' > $W/preferences
	A=(-o APT::Architecture=$P_ARCH -o APT::Architectures::=$P_ARCH -o Dir::Etc::SourceList=$W/sources.list
	   -o Dir::Etc::SourceParts=$W/parts -o Dir::State::Lists=$W/lists -o Dir::Etc::Preferences=$W/preferences
	   -o Dir::Etc::PreferencesParts=$W/parts -o Dir::Cache=$W/cache -o Dir::Cache::pkgcache= -o Dir::Cache::srcpkgcache=
	   -o Dir::State::status=$W/status -o APT::Install-Recommends=false -o APT::Install-Suggests=false
	   -o Debug::NoLocking=1 -o Acquire::AllowInsecureRepositories=1 -q)
	apt-get "${A[@]}" update >$W/update.log 2>&1 || { echo "FAIL x11:$port: apt update failed ($W/update.log)"; rc=1; continue; }
	roots=$(apt-cache "${A[@]}" pkgnames carbonian- 2>/dev/null | sort)
	sim=$(apt-get "${A[@]}" -s install $roots 2>&1)
	inst=$(echo "$sim" | awk '/^Inst /{print $2}' | sort)
	left=""; n=0
	# a root that cannot be installed on this port (e.g. carbonian-nvim without neovim 0.11, and then
	# carbonian-desktop, which depends on it) is left out, and said, so the answer still covers the rest
	while [ -z "$inst" ] && [ $n -lt 4 ]; do
		# apt's two ways of naming them: " pkg : Depends: ...", and the 3.0 solver's "N. pkg:arch=ver is selected for install"
		new=$(echo "$sim" | sed -n -e 's/^ \([a-z0-9.+-]*\) : .*/\1/p' -e 's/^ *[0-9]*\. \([a-z0-9.+-]*\):[^ ]* is selected for install.*/\1/p' |
			sort -u | grep -Fx -f <(echo "$roots"))
		[ -n "$new" ] || break
		left="$left $(echo $new)"; n=$((n + 1))
		roots=$(echo "$roots" | grep -Fvx -f <(echo "$new"))
		sim=$(apt-get "${A[@]}" -s install $roots 2>&1)
		inst=$(echo "$sim" | awk '/^Inst /{print $2}' | sort)
	done
	if [ -z "$inst" ]; then
		echo "FAIL x11:$port: the carbonian-* packages do not resolve together: $(echo "$sim" | grep -E '^ [a-z0-9.+-]+ :' | head -3 | tr -s ' ' | tr '\n' ';')"
		rc=1; continue
	fi
	[ -z "$left" ] || left="; not installable here, left out:$left"
	x=$(echo "$inst" | grep -E "$XRE")
	allowed=$(awk -v p="$port" '!/^[[:space:]]*(#|$)/ { n = split($1, a, ","); for (i = 1; i <= n; i++) if (a[i] == p || a[i] == "*") print $2 }' "$F/x11-allow.conf" | sort -u)
	bad=$(comm -23 <(echo "$x" | sed '/^$/d') <(echo "$allowed" | sed '/^$/d'))
	ok=$(comm -12 <(echo "$x" | sed '/^$/d') <(echo "$allowed" | sed '/^$/d'))
	# "<dependency> <package>" for every (Pre-)Depends of the candidate versions in the set (alternatives and
	# virtual packages' providers included: an over-approximation of what pulled it, never an omission)
	edges=$(apt-cache "${A[@]}" depends --no-recommends --no-suggests --no-conflicts --no-breaks --no-replaces --no-enhances $inst 2>/dev/null |
		awk '/^[^ ]/ {p = $1; sub(/:.*/, "", p); next}
		     /^  \|?(Pre)?Depends:/ {d = $2; gsub(/[<>]/, "", d); sub(/:.*/, "", d); print d, p; next}
		     /^    [^ ]/ {d = $1; sub(/:.*/, "", d); print d, p}' | sort -u)
	why() {   # why <pkg>: the packages of the install set that depend on it directly
		echo "$edges" | awk -v t="$1" '$1 == t && $2 != t {print $2}' | grep -Fxf <(echo "$inst") | tr '\n' ' '
	}
	if [ -n "$bad" ]; then
		echo "FAIL x11:$port: $(for p in $bad; do printf '%s <- %s; ' $p "$(why $p)"; done)${left:+(${left#; })}"; rc=1
	else
		echo "ok x11:$port ($(echo "$inst" | wc -l) packages; $(echo "$ok" | sed '/^$/d' | wc -l) X packages, all allowed by x11-allow.conf${left})"
	fi
	if [ $check = 0 ]; then for p in $x; do echo "  $port: $p <- $(why $p)"; done; fi
done
exit $rc
