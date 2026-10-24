# Generated from branding/palette by gen.py: do not edit by hand.
# Program colours by ANSI index, so they follow the terminal's palette (Carbonian's, on the console).
export GREP_COLORS='ms=01;35:mc=01;35:sl=:cx=:fn=35:ln=90:bn=90:se=90'
export FZF_DEFAULT_OPTS="--color=fg:7,bg:-1,hl:13:bold,fg+:15,bg+:-1,hl+:13:bold,info:8,prompt:5,pointer:13,marker:2,spinner:5,header:8,border:8,query:15,gutter:-1 --prompt='» ' --marker='+' --layout=reverse --height=40% --border=rounded --info=inline-right"
export BAT_THEME=ansi
export EZA_COLORS='ur=35:uw=35:ux=35:ue=35:gr=90:gw=90:gx=90:tr=90:tw=90:tx=90:da=90:sn=37:sb=90:uu=95:un=90:gu=90:gn=90:lp=36:cc=33'

# man pages: groff draws bold and underline as escape codes that less passes through, with no colour of its own.
# GROFF_NO_SGR makes it overstrike instead, and less then draws bold and underline with the LESS_TERMCAP_*
# codes: bold (headings, options) in the accent (ANSI magenta in every palette), underline (arguments) in cyan.
# ANSI slots, so a new palette repaints them. Done with variables: no patch of groff, man-db or less.
export GROFF_NO_SGR=1
export LESS_TERMCAP_md="$(printf '\033[1;35m')"
export LESS_TERMCAP_us="$(printf '\033[4;36m')"
export LESS_TERMCAP_so="$(printf '\033[7m')"
export LESS_TERMCAP_me="$(printf '\033[0m')"
export LESS_TERMCAP_ue="$(printf '\033[0m')"
export LESS_TERMCAP_se="$(printf '\033[0m')"
