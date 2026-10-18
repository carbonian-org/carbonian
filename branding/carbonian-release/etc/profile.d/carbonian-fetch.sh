# Carbonian: greet interactive login shells.
#  - Pi console (TERM=linux): the login screen already showed the banner, so clear it and
#    print one welcome line; motd and "Last login" are hushed for console logins.
#  - ssh and other terminals: fastfetch (small logo under 80 columns).
#  - inside tmux, only the login's pane: carbonian-shell marks the session it creates with
#    CARBONIAN_LOGIN_PANE, and the first shell clears it (tmux outlives a logout, so pane ids
#    say nothing about which pane the login opened). Every other pane is a login shell too,
#    and the banner there is just noise.
# Opt out with ~/.hushlogin or CARBONIAN_NO_FETCH=1.
case $- in
  *i*)
    if [ -t 1 ] && [ -z "$CARBONIAN_NO_FETCH" ] && [ ! -e "$HOME/.hushlogin" ] && [ "${TERM:-dumb}" != dumb ] &&
       { [ -z "$TMUX" ] || [ -n "$CARBONIAN_LOGIN_PANE" ]; }; then
      if [ -n "$CARBONIAN_LOGIN_PANE" ]; then   # the login's pane greets once; the session forgets it
        tmux set-environment -u CARBONIAN_LOGIN_PANE 2>/dev/null
        unset CARBONIAN_LOGIN_PANE
      fi
      if [ "$TERM" = linux ]; then
        __t=$(awk '{ printf "%.0f°C", $1 / 1000 }' /sys/class/thermal/thermal_zone0/temp 2>/dev/null)
        printf '\033[H\033[2J\n  \033[1;35m»\033[0m \033[97mwelcome, %s\033[0m \033[90m· %s\033[0m  \033[90m%s · up %s%s\033[0m\n\n' \
          "${USER:-$(id -un)}" "$(basename "$(tty)")" "$(. /etc/os-release && echo "$PRETTY_NAME")" \
          "$(uptime -p | sed 's/^up //')" "${__t:+ · $__t}"
        unset __t
        # on logout keep the screen (carbonian-greet dissolves it), just no blinking cursor
        trap 'printf "\033[?25l"' EXIT
      elif command -v fastfetch >/dev/null 2>&1; then
        __cols=$(stty size 2>/dev/null | cut -d' ' -f2)
        if [ "${__cols:-80}" -lt 80 ]; then
          fastfetch --logo-type file --logo /usr/share/carbonian/logo-small.txt
        else
          fastfetch
        fi
        unset __cols
      fi
    fi
    ;;
esac
