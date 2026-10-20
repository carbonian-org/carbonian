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
setopt auto_cd interactive_comments no_beep prompt_subst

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
# power commands without the wall message over the console (see carbonian-theme prompt.sh)
alias sudo='sudo '
alias reboot='systemctl reboot --no-wall'
alias poweroff='systemctl poweroff --no-wall'
alias halt='systemctl halt --no-wall'

# ---- fzf: Ctrl-R history, Ctrl-T files (previewed with bat), Alt-C directories ----
if (( $+commands[fzf] )); then
  (( $+commands[fdfind] )) && export FZF_DEFAULT_COMMAND='fdfind --type f --hidden --exclude .git' \
    FZF_CTRL_T_COMMAND='fdfind --type f --hidden --exclude .git' \
    FZF_ALT_C_COMMAND='fdfind --type d --hidden --exclude .git'
  (( $+commands[batcat] )) && export FZF_CTRL_T_OPTS="--preview 'batcat --color=always --style=numbers --line-range=:200 {}'"
  for f in /usr/share/doc/fzf/examples/key-bindings.zsh /usr/share/doc/fzf/examples/completion.zsh; do
    [[ -r $f ]] && . $f
  done
fi

# ---- prompt: user@host path [on branch] [exit status] ❯  (same as the bash one) ----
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

_carbonian_precmd() {
  local rc=$?
  [[ ${CARBONIAN_PROMPT:-1} == 0 ]] && return
  local sym='❯'
  [[ $TERM == linux ]] && sym='>'
  case $TERM in xterm*|tmux*|screen*|alacritty*|foot*|kitty*) print -Pn '\e]0;%n@%m: %~\a' ;; esac
  _carbonian_git
  local git= err=
  [[ -n $_carbonian_branch ]] && git=" %F{8}on %F{5}${_carbonian_branch}%f"
  (( rc )) && err=" %B%F{1}${rc}%f%b"
  PROMPT="%B%F{5}%n%f%b%F{8}@%f%B%F{5}%m%f%b %F{15}%~%f${git}${err} %B%(?.%F{5}.%F{1})%(!.#.${sym})%f%b "
}
autoload -Uz add-zsh-hook
add-zsh-hook precmd _carbonian_precmd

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
