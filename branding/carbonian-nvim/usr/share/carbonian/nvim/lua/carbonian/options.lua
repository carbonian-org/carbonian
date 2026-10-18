-- Options. Only what differs from the Neovim defaults (see :help nvim-defaults).
vim.g.mapleader = ' '
vim.g.maplocalleader = ','
-- icons need a Nerd Font, which the Carbonian console and foot do not ship: opt in with
-- CARBONIAN_NERD_FONT=1 once a terminal font has the glyphs
vim.g.have_nerd_font = vim.env.CARBONIAN_NERD_FONT == '1'

local o = vim.o
o.number = true
o.relativenumber = true
o.signcolumn = 'yes'
o.cursorline = true
o.colorcolumn = '80'
o.scrolloff = 8
o.sidescrolloff = 8
o.showmode = false          -- the statusline shows the mode
o.laststatus = 3            -- one global statusline
o.termguicolors = vim.env.TERM ~= 'linux'   -- the HDMI console keeps its 16 colours
o.pumheight = 12
o.confirm = true
o.list = true
vim.opt.listchars = { tab = '» ', trail = '·', nbsp = '␣' }
vim.opt.fillchars = { eob = ' ', fold = ' ', foldsep = ' ' }
vim.opt.shortmess:append('sIcW')
if vim.fn.has('nvim-0.11') == 1 then o.winborder = 'rounded' end

o.mouse = 'a'
o.undofile = true
o.swapfile = false
o.updatetime = 250
o.timeoutlen = 400
o.jumpoptions = 'view'
o.virtualedit = 'block'
o.inccommand = 'split'
o.grepprg = 'rg --vimgrep --smart-case'
o.grepformat = '%f:%l:%c:%m'
vim.opt.diffopt:append({ 'algorithm:histogram', 'linematch:60' })

o.ignorecase = true
o.smartcase = true
o.splitright = true
o.splitbelow = true
o.splitkeep = 'screen'
o.wrap = true
o.linebreak = true
o.breakindent = true

o.expandtab = true
o.shiftwidth = 4
o.tabstop = 4
o.shiftround = true

-- folds from treesitter (open by default); no parser means no folds
o.foldmethod = 'expr'
o.foldexpr = 'v:lua.vim.treesitter.foldexpr()'
o.foldlevel = 99
o.foldlevelstart = 99
o.foldtext = ''

o.completeopt = 'menu,menuone,noselect'

-- the clipboard: the system one when a tool exists, otherwise OSC 52 through the terminal
-- (foot and tmux pass it on); paste then reads the unnamed register, as most terminals do
-- not answer OSC 52 queries
if vim.fn.executable('wl-copy') == 0 and vim.fn.executable('xclip') == 0 and vim.fn.executable('xsel') == 0 then
  local osc52 = require('vim.ui.clipboard.osc52')
  local function paste() return { vim.fn.split(vim.fn.getreg(''), '\n'), vim.fn.getregtype('') } end
  vim.g.clipboard = {
    name = 'OSC 52',
    copy = { ['+'] = osc52.copy('+'), ['*'] = osc52.copy('*') },
    paste = { ['+'] = paste, ['*'] = paste },
  }
end
o.clipboard = 'unnamedplus'
