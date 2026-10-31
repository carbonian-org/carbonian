# Carbonian bash prompt, ls/grep colours. Sourced from /etc/bash.bashrc (interactive shells).
# The prompt is rebuilt before every command, so it wins over the PS1 set in ~/.bashrc.
# Opt out: put CARBONIAN_PROMPT=0 in ~/.bashrc.

[ -n "${BASH_VERSION-}" ] || return 0

# program colours (grep, sk, fzf, bat, eza) from the Carbonian palette
[ -r /usr/share/carbonian/theme/colors.sh ] && . /usr/share/carbonian/theme/colors.sh

# Branch of the enclosing git repo without forking git (the Pi 2 is slow at that).
__carbonian_git() {
  __carbonian_branch=
  local d=$PWD head
  while :; do
    if [ -f "$d/.git/HEAD" ]; then
      read -r head < "$d/.git/HEAD"
      case $head in
        "ref: refs/heads/"*) __carbonian_branch=${head#ref: refs/heads/} ;;
        *) __carbonian_branch=${head:0:7} ;;
      esac
      return
    fi
    [ -z "$d" ] || [ "$d" = / ] && return
    d=${d%/*}
  done
}

__carbonian_prompt() {
  local rc=$?
  [ "${CARBONIAN_PROMPT:-1}" = 0 ] && return $rc

  # ~/.bashrc evals dircolors after us; apply ours once, unless the user has ~/.dircolors.
  if [ -z "${__carbonian_ls-}" ]; then
    __carbonian_ls=1
    [ -r ~/.dircolors ] || eval "$(dircolors -b /usr/share/carbonian/theme/dircolors)"
  fi

  local m='\[\e[1;35m\]' d='\[\e[0;90m\]' w='\[\e[0;97m\]' p='\[\e[0;35m\]' r='\[\e[1;31m\]' o='\[\e[0m\]'
  local sym='❯' title=
  case $TERM in
    linux) sym='>' ;;
    xterm*|tmux*|screen*|alacritty*|foot*) title='\[\e]0;\u@\h: \w\a\]' ;;
  esac
  [ "$EUID" -eq 0 ] && sym='#'

  __carbonian_git
  local git= err=
  [ -n "$__carbonian_branch" ] && git=" ${d}on ${p}${__carbonian_branch}"
  [ $rc -ne 0 ] && err=" ${r}${rc}"
  local c=$m; [ $rc -ne 0 ] && c=$r

  PS1="${title}${debian_chroot:+($debian_chroot) }${m}\u${d}@${m}\h ${w}\w${git}${err} ${c}${sym}${o} "
  return $rc
}

# Power commands without the "The system will reboot now!" wall message, which would print
# over the login screen and the shutdown animation (systemctl re-enables it on every call).
# "sudo " with a trailing space lets aliases expand after sudo.
alias sudo='sudo '
alias reboot='systemctl reboot --no-wall'
alias poweroff='systemctl poweroff --no-wall'
alias halt='systemctl halt --no-wall'

case ";${PROMPT_COMMAND-};" in
  *";__carbonian_prompt;"*) ;;
  *) PROMPT_COMMAND="__carbonian_prompt${PROMPT_COMMAND:+;$PROMPT_COMMAND}" ;;
esac
