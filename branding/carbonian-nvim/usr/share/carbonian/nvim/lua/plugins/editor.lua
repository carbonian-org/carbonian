-- Completion (blink.cmp, pure Lua matching so it also runs on 32-bit ARM) and treesitter.
return {
  {
    'saghen/blink.cmp',
    version = '1.*',
    event = { 'InsertEnter', 'CmdlineEnter' },
    opts = {
      keymap = { preset = 'enter' },           -- Enter accepts, Tab/S-Tab jump in snippets
      appearance = { nerd_font_variant = 'mono' },
      completion = {
        documentation = { auto_show = true, auto_show_delay_ms = 300 },
        menu = { border = 'rounded' },
        ghost_text = { enabled = false },      -- Copilot owns the ghost text
      },
      signature = { enabled = true, window = { border = 'rounded' } },
      sources = {
        default = { 'lsp', 'path', 'snippets', 'buffer' },
        per_filetype = { lua = { inherit_defaults = true, 'lazydev' } },
        providers = {
          lazydev = { name = 'LazyDev', module = 'lazydev.integrations.blink', score_offset = 100 },
        },
      },
      fuzzy = { implementation = 'lua' },      -- no Rust binary to download
    },
  },

  {
    -- the `master` branch is the one for Neovim 0.10; parsers other than the ones bundled
    -- with Neovim (c, lua, vim, vimdoc, query, markdown) are compiled, so they need a C
    -- compiler (build-essential); without one only the bundled ones highlight
    'nvim-treesitter/nvim-treesitter',
    branch = 'master',
    event = { 'BufReadPost', 'BufNewFile' },
    cmd = { 'TSInstall', 'TSUpdate', 'TSInstallInfo' },
    build = function()
      if vim.fn.executable('cc') == 1 then vim.cmd('TSUpdate') end
    end,
    main = 'nvim-treesitter.configs',
    opts = function()
      local want = {}
      if vim.fn.executable('cc') == 1 then
        want = { 'bash', 'c', 'cpp', 'css', 'diff', 'html', 'javascript', 'json', 'lua', 'luadoc',
          'markdown', 'markdown_inline', 'python', 'query', 'regex', 'rust', 'toml', 'tsx',
          'typescript', 'vim', 'vimdoc', 'yaml', 'go' }
      end
      return {
        ensure_installed = want,
        auto_install = false,
        highlight = { enable = true },
        indent = { enable = true },
        incremental_selection = { enable = true, keymaps = {
          init_selection = '<C-space>', node_incremental = '<C-space>', node_decremental = '<BS>' } },
      }
    end,
  },
}
