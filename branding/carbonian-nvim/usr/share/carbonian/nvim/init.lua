-- Carbonian Neovim: a small, modern setup (lazy.nvim, built-in LSP, treesitter, completion,
-- Copilot and Claude Code). Started by `carbonian-nvim`, in its own NVIM_APPNAME, so it never
-- touches ~/.config/nvim. Needs Neovim 0.10 or newer.
if vim.fn.has('nvim-0.10') == 0 then
  vim.api.nvim_echo({ { 'carbonian-nvim needs Neovim 0.10 or newer\n', 'ErrorMsg' } }, true, {})
  return
end

require('carbonian.options')
require('carbonian.keymaps')
require('carbonian.autocmds')
require('carbonian.notebook')
require('carbonian.lazy')
require('carbonian.doctor')
