" Carbonian defaults for neovim (carbonian-theme), loaded as a plugin after the user's init:
" the colour scheme only applies if init.vim/init.lua did not pick one.
if !exists('g:colors_name')
  silent! colorscheme carbonian
endif
