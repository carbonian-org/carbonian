# Carbonian zsh: the Carbonian prompt, palette colours, history, completion and plugins.
# Sourced from /etc/zsh/zshrc by carbonian-zsh. ~/.zshrc runs after it and can override anything.
# Opt out of the prompt with CARBONIAN_PROMPT=0 in ~/.zshrc.

# Login shells: Debian's zsh does not read /etc/profile; do it once (PATH, profile.d, welcome)
if [[ -o login && -z $CARBONIAN_PROFILE_DONE ]]; then
  export CARBONIAN_PROFILE_DONE=1
  emulate sh -c '. /etc/profile'
fi

# ~/.local/bin on the PATH, as Debian's ~/.profile does for bash: user installs (pipx, native
# installers like Claude Code's) are found in every zsh, login or not
[[ -d ~/.local/bin && ":$PATH:" != *":$HOME/.local/bin:"* ]] && path=(~/.local/bin $path)

# ---- colours (one palette: branding/palette) ----
[[ -r /usr/share/carbonian/theme/colors.sh ]] && . /usr/share/carbonian/theme/colors.sh
if [[ ! -r ~/.dircolors ]] && (( $+commands[dircolors] )); then
  eval "$(dircolors -b /usr/share/carbonian/theme/dircolors)"
fi

# ---- history and options ----
HISTFILE=${HISTFILE:-~/.zsh_history}
HISTSIZE=10000
SAVEHIST=10000
setopt share_history inc_append_history extended_history hist_ignore_dups hist_ignore_space
setopt auto_cd interactive_comments no_beep prompt_subst transient_rprompt

# ---- completion ----
autoload -Uz compinit
mkdir -p ~/.cache
compinit -d ~/.cache/zcompdump
zstyle ':completion:*' menu select
zstyle ':completion:*' matcher-list 'm:{a-z}={A-Z}'
zstyle ':completion:*' list-colors ${(s.:.)LS_COLORS}
zstyle ':completion:*:descriptions' format '%F{8}-- %d --%f'
zstyle ':completion:*:warnings' format '%F{8}-- nothing --%f'

# a mistyped command: "did you mean ... from deb ..." (command-not-found)
[[ -r /etc/zsh_command_not_found ]] && . /etc/zsh_command_not_found

# ---- keys (emacs style, plus the usual Home/End/Delete and Ctrl-arrows) ----
bindkey -e
bindkey '^[[H' beginning-of-line '^[[1~' beginning-of-line '^[[F' end-of-line '^[[4~' end-of-line
bindkey '^[[3~' delete-char '^[[1;5C' forward-word '^[[1;5D' backward-word

# ---- the curated tools under their usual names ----
(( $+commands[batcat] )) && alias bat=batcat
(( $+commands[fdfind] )) && alias fd=fdfind
if (( $+commands[eza] )); then
  alias ls='eza --group-directories-first'
  alias ll='eza -l --git --group-directories-first'
  alias la='eza -la --git --group-directories-first'
  alias tree='eza --tree'
else
  alias ls='ls --color=auto'
fi
alias grep='grep --color=auto'
# the fun programs take their colour from the palette's accent (ANSI 5, "magenta" in every palette's file), not from
# their own defaults (cmatrix is green, tty-clock and pipes.sh are every colour)
# cmatrix: Carbonian's build (carbonian-palette patch) already defaults to the accent and reads cmatrix.conf, and
# an alias with -C would override that file (the command line wins). Debian's, still on machines until the archive
# has the patched one, is green: only that one gets -C. The test runs when cmatrix is called, not at every shell.
(( $+commands[cmatrix] )) && cmatrix() {
  if command cmatrix -h 2>&1 | grep -q Carbonian; then command cmatrix "$@"
  else command cmatrix -b -C magenta "$@"; fi
}
(( $+commands[tty-clock] )) && alias tty-clock='tty-clock -c -C 5'
(( $+commands[pipes.sh] )) && alias pipes.sh='pipes.sh -c 5 -c 6'

# power commands without the wall message over the console (see carbonian-theme prompt.sh)
alias sudo='sudo '
alias reboot='systemctl reboot --no-wall'
alias poweroff='systemctl poweroff --no-wall'
alias halt='systemctl halt --no-wall'

# ---- skim (sk, Carbonian's fuzzy finder in place of fzf): Ctrl-R history, Ctrl-T files (previewed
# with bat), Alt-C directories, ** completion; its options and colours: SKIM_DEFAULT_OPTIONS (colors.sh).
# Typed in this shell, fzf runs sk (the habit); scripts call sk by its name. Without skim, fzf's own ----
if (( $+commands[sk] )); then
  (( $+commands[fdfind] )) && export SKIM_DEFAULT_COMMAND='fdfind --type f --hidden --exclude .git' \
    SKIM_CTRL_T_COMMAND='fdfind --type f --hidden --exclude .git' \
    SKIM_ALT_C_COMMAND='fdfind --type d --hidden --exclude .git'
  (( $+commands[batcat] )) && export SKIM_CTRL_T_OPTS="--preview 'batcat --color=always --style=numbers --line-range=:200 {}'"
  [[ -r /usr/share/skim/shell/key-bindings.zsh ]] && . /usr/share/skim/shell/key-bindings.zsh
  [[ -o interactive ]] && alias fzf=sk
elif (( $+commands[fzf] )); then
  (( $+commands[fdfind] )) && export FZF_DEFAULT_COMMAND='fdfind --type f --hidden --exclude .git' \
    FZF_CTRL_T_COMMAND='fdfind --type f --hidden --exclude .git' \
    FZF_ALT_C_COMMAND='fdfind --type d --hidden --exclude .git'
  (( $+commands[batcat] )) && export FZF_CTRL_T_OPTS="--preview 'batcat --color=always --style=numbers --line-range=:200 {}'"
  for f in /usr/share/doc/fzf/examples/key-bindings.zsh /usr/share/doc/fzf/examples/completion.zsh; do
    [[ -r $f ]] && . $f
  done
fi

# ---- prompt: [user@host]  path  branch  ... ❯, and on the right how long the last command took and
# its exit status. Settings: /etc/carbonian/prompt.conf, then ~/.config/carbonian/prompt.conf ----
zmodload zsh/datetime
typeset -gA _cp_conf
_cp_conf=(duration 2s host always time off glyphs auto symbol '❯')
_carbonian_prompt_conf() {
  local f line k v
  for f in /etc/carbonian/prompt.conf ${XDG_CONFIG_HOME:-~/.config}/carbonian/prompt.conf; do
    [[ -r $f ]] || continue
    while IFS= read -r line; do
      [[ $line == (\#*|'') ]] && continue
      k=${line%%[[:space:]=]*}; v=${line#"$k"}; v=${v##[[:space:]=]#}
      [[ -n $k && -n $v ]] && _cp_conf[$k]=$v
    done < $f
  done
}
_carbonian_prompt_conf
_cp_folder=$'\uf07b' _cp_branch=$'\ue0a0' _cp_clock=$'\uf017'   # Nerd Font glyphs

_carbonian_git() {
  _carbonian_branch=
  local d=$PWD head
  while :; do
    if [[ -f $d/.git/HEAD ]]; then
      head=$(<$d/.git/HEAD)
      if [[ $head == 'ref: refs/heads/'* ]]; then _carbonian_branch=${head#ref: refs/heads/}
      else _carbonian_branch=${head[1,7]}; fi
      return
    fi
    [[ -z $d || $d == / ]] && return
    d=${d%/*}
  done
}

# 2s, 1500ms or 3 (seconds) to milliseconds
_carbonian_ms() {
  case $1 in
    *ms) REPLY=${1%ms} ;;
    *s)  REPLY=$(( ${1%s} * 1000 )) ;;
    *)   REPLY=$(( ${1:-0} * 1000 )) ;;
  esac
  REPLY=${REPLY%.*}
}

_carbonian_preexec() { _carbonian_t0=$EPOCHREALTIME }

_carbonian_precmd() {
  local rc=$?
  [[ ${CARBONIAN_PROMPT:-1} == 0 ]] && return
  local sym=${_cp_conf[symbol]} gl=0 who= took= err= git= dir= right=
  [[ $TERM == linux ]] && sym='>'
  [[ ${_cp_conf[glyphs]} == on || ( ${_cp_conf[glyphs]} == auto && $TERM != linux ) ]] && gl=1
  case $TERM in xterm*|tmux*|screen*|alacritty*|foot*|kitty*) print -Pn '\e]0;%n@%m: %~\a' ;; esac

  # who and where: user@host (always, only over ssh, or never), the path, the branch
  case ${_cp_conf[host]} in
    never|off) ;;
    ssh) [[ -n $SSH_CONNECTION ]] && who="%B%F{5}%n%f%b%F{8}@%f%B%F{5}%m%f%b " ;;
    *)   who="%B%F{5}%n%f%b%F{8}@%f%B%F{5}%m%f%b " ;;
  esac
  dir="%F{15}%~%f"
  (( gl )) && dir="%F{8}${_cp_folder}%f %F{15}%~%f"
  _carbonian_git
  if [[ -n $_carbonian_branch ]]; then
    if (( gl )); then git=" %F{5}${_cp_branch} ${_carbonian_branch}%f"
    else git=" %F{8}on %F{5}${_carbonian_branch}%f"; fi
  fi

  # on the right: the last command's time (when it took long) and its status, then the clock
  if [[ -n $_carbonian_t0 ]]; then
    local ms; _carbonian_ms ${_cp_conf[duration]}; ms=$REPLY
    local spent=$(( (EPOCHREALTIME - _carbonian_t0) * 1000 ))
    spent=${spent%.*}
    if (( ms > 0 && spent >= ms )); then
      local sec=$(( spent / 1000 ))
      if (( sec >= 3600 )); then took="$(( sec / 3600 ))h$(( sec % 3600 / 60 ))m"
      elif (( sec >= 60 )); then took="$(( sec / 60 ))m$(( sec % 60 ))s"
      else took="${sec}.$(( spent % 1000 / 100 ))s"; fi
      (( gl )) && took="${_cp_clock} $took"
      right="%F{8}${took}%f"
    fi
    unset _carbonian_t0
  fi
  (( rc )) && right="${right:+$right }%B%F{1}${rc}%f%b"
  [[ ${_cp_conf[time]} == on ]] && right="${right:+$right }%F{8}%T%f"
  RPROMPT=$right

  PROMPT="${who}${dir}${git} %B%(?.%F{5}.%F{1})%(!.#.${sym})%f%b "
}
autoload -Uz add-zsh-hook
add-zsh-hook precmd _carbonian_precmd
add-zsh-hook preexec _carbonian_preexec

# ---- plugins: suggestions from history (muted), syntax highlighting (last) ----
if [[ -r /usr/share/zsh-autosuggestions/zsh-autosuggestions.zsh ]]; then
  ZSH_AUTOSUGGEST_HIGHLIGHT_STYLE='fg=8'
  ZSH_AUTOSUGGEST_STRATEGY=(history completion)
  . /usr/share/zsh-autosuggestions/zsh-autosuggestions.zsh
fi
if [[ -r /usr/share/zsh-syntax-highlighting/zsh-syntax-highlighting.zsh ]]; then
  . /usr/share/zsh-syntax-highlighting/zsh-syntax-highlighting.zsh
  typeset -gA ZSH_HIGHLIGHT_STYLES
  ZSH_HIGHLIGHT_STYLES[command]='fg=5,bold'
  ZSH_HIGHLIGHT_STYLES[builtin]='fg=5,bold'
  ZSH_HIGHLIGHT_STYLES[alias]='fg=5,bold'
  ZSH_HIGHLIGHT_STYLES[function]='fg=5,bold'
  ZSH_HIGHLIGHT_STYLES[reserved-word]='fg=13'
  ZSH_HIGHLIGHT_STYLES[precommand]='fg=5,underline'
  ZSH_HIGHLIGHT_STYLES[unknown-token]='fg=1,bold'
  ZSH_HIGHLIGHT_STYLES[path]='fg=15,underline'
  ZSH_HIGHLIGHT_STYLES[globbing]='fg=4'
  ZSH_HIGHLIGHT_STYLES[single-hyphen-option]='fg=6'
  ZSH_HIGHLIGHT_STYLES[double-hyphen-option]='fg=6'
  ZSH_HIGHLIGHT_STYLES[single-quoted-argument]='fg=3'
  ZSH_HIGHLIGHT_STYLES[double-quoted-argument]='fg=3'
  ZSH_HIGHLIGHT_STYLES[dollar-quoted-argument]='fg=3'
  ZSH_HIGHLIGHT_STYLES[comment]='fg=8'
  ZSH_HIGHLIGHT_STYLES[commandseparator]='fg=8'
  ZSH_HIGHLIGHT_STYLES[redirection]='fg=13'
fi
