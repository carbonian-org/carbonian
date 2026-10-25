# factory/ports.sh: read factory/ports.conf. Sourced (sh or bash) after setting F to the factory
# directory; PORTS_CONF overrides the file (tests).
#   ports                     the port names, in file order
#   port_get <port> <field>   one field (see ports.conf); exit 1 for an unknown port
#   port_vars <port>          P_NAME=... P_SUITE=... P_ARCH=... P_CHROOT=... P_BASE=... P_BUILD=...
#                             P_ARCHALL=... P_FROZEN=... P_BRANDING=... P_CROSS=... P_PLATFORM=...
#                             for eval "$(port_vars x86)"
#   port_table                the port lines, comments and blank lines dropped
PORTS_CONF=${PORTS_CONF:-$F/ports.conf}
PORT_FIELDS="name suite arch chroot base build archall frozen branding cross platform"

port_table() { awk '!/^[[:space:]]*(#|$)/' "$PORTS_CONF"; }
ports() { port_table | awk '{print $1}'; }
port_get() {
	port_table | awk -v p="$1" -v f="$2" -v h="$PORT_FIELDS" '
		BEGIN { n = split(h, a, " "); for (i = 1; i <= n; i++) c[a[i]] = i
			if (!(f in c)) { print "ports.sh: no field " f > "/dev/stderr"; bad = 1; exit 2 } }
		$1 == p { print $c[f]; found = 1; exit }
		END { if (bad) exit 2; if (!found) exit 1 }'
}
port_vars() {
	port_table | awk -v p="$1" -v h="$PORT_FIELDS" '
		$1 == p { n = split(h, a, " "); for (i = 1; i <= n; i++) printf "P_%s=%s ", toupper(a[i]), $i; print ""; found = 1; exit }
		END { if (!found) exit 1 }'
}
