# shellcheck shell=bash
# factory/host.sh: what differs between factory hosts, sourced by the factory scripts (not run).
# It reads the host configuration, then fills in every value the file leaves out with today's
# WSL defaults, so a host with no file behaves exactly as the WSL factory always has.
#
# The file (shell syntax, VAR=value lines; factory/host.conf.example lists every variable):
#   $CARBONIAN_FACTORY_CONF when set (tests), else /etc/carbonian-factory.conf and then
#   ~/.config/carbonian-factory.conf (both read when both exist; the second wins).
# CARBONIAN_SRC set in the environment wins over the file (rebuild.sh has always honoured it).
_hc_src_env=${CARBONIAN_SRC:-}
if [ -n "${CARBONIAN_FACTORY_CONF:-}" ]; then
	# shellcheck source=/dev/null
	. "$CARBONIAN_FACTORY_CONF"
else
	for _hc_f in /etc/carbonian-factory.conf "$HOME/.config/carbonian-factory.conf"; do
		# shellcheck source=/dev/null
		if [ -r "$_hc_f" ]; then . "$_hc_f"; fi
	done
	unset _hc_f
fi
if [ -n "$_hc_src_env" ]; then CARBONIAN_SRC=$_hc_src_env; fi
unset _hc_src_env

HOST_KIND=${HOST_KIND:-wsl}                         # wsl | native
BUILD_ROOT=${BUILD_ROOT:-/srv/build}                # the build disk
CONTROL_REPO=${CONTROL_REPO:-/mnt/d/dev/carbonian}  # the control repository clone (the doctor's inbox)
CARBONIAN_SRC=${CARBONIAN_SRC:-$HOME/src}           # the factory's clones of carbonian-org
NAS_HOST=${NAS_HOST:-carbonian-nas}                 # ssh alias of the NAS that serves the archive
NAS_DIR=${NAS_DIR:-carbonian/www/carbonian}         # the archive's directory on the NAS
FACTORY_USER=${FACTORY_USER:-$(id -un)}             # who runs the builds (User= of the units)
# the clone URL of a carbonian-org repository; every %s becomes the repository's name (e.g.
# git@github.com:carbonian-org/%s.git, or one ssh alias per deploy key: git@gh-%s:carbonian-org/%s.git)
CARBONIAN_GIT=${CARBONIAN_GIT:-https://github.com/carbonian-org/%s.git}
# build_root_ready: the build disk is there. On WSL it must be mounted (the VHDX); on native it may
# also be a plain directory on the root filesystem (a host with no disk of its own for the factory).
build_root_ready() {
	mountpoint -q "$BUILD_ROOT" && return 0
	[ "$HOST_KIND" = native ] && [ -d "$BUILD_ROOT/carbonian/repo" ] && [ "$(stat -c %d "$BUILD_ROOT")" = "$(stat -c %d /)" ]
}
carbonian_git_url() { printf '%s\n' "${CARBONIAN_GIT//%s/$1}"; }
export CARBONIAN_BUILD_ROOT=$BUILD_ROOT   # for sbuildrc (perl), read by every sbuild a script runs
case $HOST_KIND in wsl|native) ;; *) echo "factory/host.sh: HOST_KIND=$HOST_KIND (want wsl or native); using wsl" >&2; HOST_KIND=wsl ;; esac
