-- carbonian-theme: a running neovim follows a palette change. carbonian-palette sends SIGUSR1 after
-- it has made the new scheme (/var/lib/carbonian/palette/carbonian.vim, behind colors/carbonian.vim).
vim.api.nvim_create_autocmd('Signal', {
  pattern = 'SIGUSR1',
  callback = function()
    if vim.g.colors_name == 'carbonian' then
      vim.cmd.colorscheme('carbonian')
      vim.cmd.redraw({ bang = true })   -- a signal is no keypress: the screen is not redrawn by itself
    end
  end,
})
