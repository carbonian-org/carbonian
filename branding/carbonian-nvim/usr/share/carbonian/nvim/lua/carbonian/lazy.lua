-- Plugin manager: lazy.nvim, bootstrapped from GitHub on first start. Plugins live in
-- lua/plugins/*.lua; the versions are pinned by lazy-lock.json (kept in the state directory,
-- seeded from the one Carbonian ships by `carbonian-nvim`; :Lazy update moves it forward).
local path = vim.fn.stdpath('data') .. '/lazy/lazy.nvim'
if not vim.uv.fs_stat(path) then
  local out = vim.fn.system({ 'git', 'clone', '--filter=blob:none', '--branch=stable',
    'https://github.com/folke/lazy.nvim.git', path })
  if vim.v.shell_error ~= 0 then
    vim.api.nvim_echo({ { 'lazy.nvim could not be cloned (no network?):\n' .. out, 'ErrorMsg' } }, true, {})
    return
  end
end
vim.opt.rtp:prepend(path)

local ui = { border = 'rounded' }
if not vim.g.have_nerd_font then
  ui.icons = {
    cmd = '>', config = '*', event = '!', favorite = '*', ft = '-', init = '*', import = '<',
    keys = 'k', lazy = 'z ', loaded = '+', not_loaded = '-', plugin = '#', runtime = 'v',
    require = 'r', source = 's', start = '>', task = '+', list = { '-', '>', '*', '-' },
  }
end

require('lazy').setup({
  spec = { { import = 'plugins' } },
  lockfile = vim.fn.stdpath('state') .. '/lazy-lock.json',
  install = { colorscheme = { 'carbonian', 'habamax' } },
  checker = { enabled = false },       -- nothing phones home on its own
  change_detection = { notify = false },
  ui = ui,
  -- lazy resets the runtimepath; the system site directory is where carbonian-theme puts the `carbonian` colour scheme
  -- (colors/) and the palette-change hook (plugin/), so it stays in
  performance = {
    rtp = {
      paths = { '/usr/local/share/nvim/site', '/usr/share/nvim/site' },
      disabled_plugins = { 'gzip', 'tarPlugin', 'tohtml', 'tutor', 'zipPlugin' },
    },
  },
})

local ok = pcall(vim.cmd.colorscheme, 'carbonian')   -- from carbonian-theme
if not ok then pcall(vim.cmd.colorscheme, 'habamax') end
