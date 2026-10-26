-- Interface: snacks.nvim (dashboard, picker, explorer, terminal, notifications, indent
-- guides), which-key, mini (statusline, icons), gitsigns.
local function logo()
  local f = io.open('/usr/share/carbonian/logo-small.txt')
  if not f then return 'O B S I A N' end
  local s = f:read('*a')
  f:close()
  return s
end

return {
  {
    'folke/snacks.nvim',
    priority = 1000,
    lazy = false,
    opts = {
      bigfile = { enabled = true },
      quickfile = { enabled = true },
      input = { enabled = true },
      notifier = { enabled = true, style = 'compact' },
      indent = { enabled = true, animate = { enabled = false } },
      scope = { enabled = true },
      words = { enabled = true },
      explorer = { enabled = true },
      picker = { enabled = true },
      terminal = { enabled = true },
      lazygit = { enabled = true },
      dashboard = {
        enabled = true,
        preset = {
          header = logo(),
          keys = {
            { key = 'f', desc = 'Find file', action = ':lua Snacks.dashboard.pick("files")' },
            { key = 'r', desc = 'Recent files', action = ':lua Snacks.dashboard.pick("oldfiles")' },
            { key = 'g', desc = 'Grep', action = ':lua Snacks.dashboard.pick("live_grep")' },
            { key = 'e', desc = 'Explorer', action = ':lua Snacks.explorer()' },
            { key = 'p', desc = 'Plugins', action = ':Lazy' },
            { key = 'q', desc = 'Quit', action = ':qa' },
          },
        },
        sections = {
          { section = 'header' },
          { section = 'keys', gap = 1, padding = 1 },
          { section = 'startup' },
        },
      },
    },
    keys = {
      { '<leader><space>', function() Snacks.picker.smart() end, desc = 'Find file (smart)' },
      { '<leader>ff', function() Snacks.picker.files() end, desc = 'Files' },
      { '<leader>fr', function() Snacks.picker.recent() end, desc = 'Recent' },
      { '<leader>fb', function() Snacks.picker.buffers() end, desc = 'Buffers' },
      { '<leader>fg', function() Snacks.picker.grep() end, desc = 'Grep' },
      { '<leader>fw', function() Snacks.picker.grep_word() end, desc = 'Word under cursor', mode = { 'n', 'x' } },
      { '<leader>fh', function() Snacks.picker.help() end, desc = 'Help' },
      { '<leader>fk', function() Snacks.picker.keymaps() end, desc = 'Keymaps' },
      { '<leader>fd', function() Snacks.picker.diagnostics() end, desc = 'Diagnostics' },
      { '<leader>fR', function() Snacks.picker.resume() end, desc = 'Resume last picker' },
      { '<leader>e', function() Snacks.explorer() end, desc = 'Explorer' },
      { '<leader>gg', function() Snacks.lazygit() end, desc = 'Lazygit' },
      { '<leader>gl', function() Snacks.picker.git_log() end, desc = 'Git log' },
      { '<leader>gs', function() Snacks.picker.git_status() end, desc = 'Git status' },
      { '<leader>un', function() Snacks.notifier.show_history() end, desc = 'Notifications' },
      { '<C-/>', function() Snacks.terminal() end, desc = 'Terminal', mode = { 'n', 't' } },
      { '<C-_>', function() Snacks.terminal() end, desc = 'Terminal', mode = { 'n', 't' } },
    },
  },

  {
    'folke/which-key.nvim',
    event = 'VeryLazy',
    opts = {
      preset = 'helix',
      delay = 300,
      icons = { mappings = false },
      spec = {
        { '<leader>a', group = 'ai' },
        { '<leader>c', group = 'code' },
        { '<leader>f', group = 'find' },
        { '<leader>g', group = 'git' },
        { '<leader>n', group = 'notebook' },
        { '<leader>u', group = 'ui' },
        { '<leader>w', group = 'windows' },
      },
    },
    keys = {
      { '<leader>?', function() require('which-key').show({ global = false }) end, desc = 'Buffer keymaps' },
    },
  },

  {
    'echasnovski/mini.nvim',
    event = 'VeryLazy',
    config = function()
      local nerd = vim.g.have_nerd_font
      require('mini.icons').setup({ style = nerd and 'glyph' or 'ascii' })
      MiniIcons.mock_nvim_web_devicons()
      require('mini.statusline').setup({ use_icons = nerd })
      require('mini.pairs').setup()
      require('mini.surround').setup()                         -- gsa gsd gsr
      require('mini.ai').setup({ n_lines = 300 })              -- more text objects: a/i f, a, q
      require('mini.comment').setup()                          -- gc
    end,
  },

  {
    'lewis6991/gitsigns.nvim',
    event = { 'BufReadPost', 'BufNewFile' },
    opts = {
      signs = { add = { text = '+' }, change = { text = '~' }, delete = { text = '_' },
        topdelete = { text = '‾' }, changedelete = { text = '~' }, untracked = { text = '┆' } },
      on_attach = function(buf)
        local gs = require('gitsigns')
        local function map(lhs, rhs, desc) vim.keymap.set('n', lhs, rhs, { buffer = buf, desc = desc }) end
        map(']h', function() gs.nav_hunk('next') end, 'Next hunk')
        map('[h', function() gs.nav_hunk('prev') end, 'Previous hunk')
        map('<leader>gp', gs.preview_hunk, 'Preview hunk')
        map('<leader>gb', function() gs.blame_line({ full = true }) end, 'Blame line')
        map('<leader>gr', gs.reset_hunk, 'Reset hunk')
        map('<leader>gS', gs.stage_hunk, 'Stage hunk')
      end,
    },
  },
}
