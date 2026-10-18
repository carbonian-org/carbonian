-- Language servers: nvim-lspconfig for the server definitions, Mason to fetch the ones you
-- want (nothing is downloaded until you run :CarbonianLsp or :Mason), conform for formatting.
-- A server is started only if its executable exists, from Mason or from the system.
-- lspconfig name -> { executable, settings }; more servers work the same way: add a line
local servers = {
  lua_ls = { exe = 'lua-language-server', config = {
    settings = { Lua = { workspace = { checkThirdParty = false },
      completion = { callSnippet = 'Replace' }, hint = { enable = true } } } } },
  bashls = { exe = 'bash-language-server', config = {} },
  clangd = { exe = 'clangd', config = {
    cmd = { 'clangd', '--background-index', '--clang-tidy', '--header-insertion=iwyu' } } },
  basedpyright = { exe = 'basedpyright-langserver', config = {} },
  ruff = { exe = 'ruff', config = {} },
  marksman = { exe = 'marksman', config = {} },
  jsonls = { exe = 'vscode-json-language-server', config = {} },
  yamlls = { exe = 'yaml-language-server', config = {} },
  rust_analyzer = { exe = 'rust-analyzer', config = {} },
  gopls = { exe = 'gopls', config = {} },
  ts_ls = { exe = 'typescript-language-server', config = {} },
  html = { exe = 'vscode-html-language-server', config = {} },
  cssls = { exe = 'vscode-css-language-server', config = {} },
}

local function diagnostics()
  local signs = vim.g.have_nerd_font and nil or {
    text = {
      [vim.diagnostic.severity.ERROR] = 'E', [vim.diagnostic.severity.WARN] = 'W',
      [vim.diagnostic.severity.INFO] = 'I', [vim.diagnostic.severity.HINT] = 'H',
    },
  }
  vim.diagnostic.config({
    severity_sort = true,
    update_in_insert = false,
    signs = signs,
    virtual_text = { spacing = 2, prefix = '●' },
    float = { border = 'rounded', source = true },
  })
end

local function on_attach(ev)
  local client = vim.lsp.get_client_by_id(ev.data.client_id)
  local function map(lhs, rhs, desc, mode)
    vim.keymap.set(mode or 'n', lhs, rhs, { buffer = ev.buf, desc = desc })
  end
  map('gd', vim.lsp.buf.definition, 'Go to definition')
  map('gD', vim.lsp.buf.declaration, 'Go to declaration')
  map('gr', function() Snacks.picker.lsp_references() end, 'References')
  map('gi', function() Snacks.picker.lsp_implementations() end, 'Implementations')
  map('gy', function() Snacks.picker.lsp_type_definitions() end, 'Type definition')
  map('K', vim.lsp.buf.hover, 'Hover')
  map('<C-s>', vim.lsp.buf.signature_help, 'Signature help', 'i')
  map('<leader>cr', vim.lsp.buf.rename, 'Rename')
  map('<leader>ca', vim.lsp.buf.code_action, 'Code action', { 'n', 'x' })
  map('<leader>cf', function() require('conform').format({ async = true, lsp_format = 'fallback' }) end, 'Format')
  map('<leader>cs', function() Snacks.picker.lsp_symbols() end, 'Symbols')
  map('<leader>cS', function() Snacks.picker.lsp_workspace_symbols() end, 'Workspace symbols')

  if client and client.supports_method('textDocument/inlayHint') then
    map('<leader>uh', function()
      vim.lsp.inlay_hint.enable(not vim.lsp.inlay_hint.is_enabled({ bufnr = ev.buf }), { bufnr = ev.buf })
    end, 'Toggle inlay hints')
  end
end

local function setup_servers()
  local caps = require('blink.cmp').get_lsp_capabilities()
  for name, spec in pairs(servers) do
    if vim.fn.executable(spec.exe) == 1 then
      local cfg = vim.tbl_deep_extend('force', { capabilities = caps }, spec.config)
      if vim.fn.has('nvim-0.11') == 1 then
        vim.lsp.config(name, cfg)
        vim.lsp.enable(name)
      else
        require('lspconfig')[name].setup(cfg)
      end
    end
  end
end

return {
  {
    'neovim/nvim-lspconfig',
    event = { 'BufReadPre', 'BufNewFile' },
    dependencies = {
      { 'mason-org/mason.nvim', cmd = { 'Mason', 'MasonInstall', 'MasonUpdate' }, opts = {
        ui = { border = 'rounded' } } },
      'saghen/blink.cmp',
    },
    config = function()
      require('mason')                       -- puts Mason's bin directory on PATH
      diagnostics()
      vim.api.nvim_create_autocmd('LspAttach', {
        group = vim.api.nvim_create_augroup('carbonian_lsp', { clear = true }),
        callback = on_attach,
      })
      setup_servers()
    end,
  },
  {
    'folke/lazydev.nvim',                    -- the Neovim API for lua_ls
    ft = 'lua',
    opts = { library = { { path = '${3rd}/luv/library', words = { 'vim%.uv' } } } },
  },
  {
    'stevearc/conform.nvim',
    event = 'BufWritePre',
    cmd = 'ConformInfo',
    opts = {
      formatters_by_ft = {
        lua = { 'stylua' },
        python = { 'ruff_format' },
        sh = { 'shfmt' }, bash = { 'shfmt' },
        javascript = { 'prettier' }, typescript = { 'prettier' },
        json = { 'prettier' }, yaml = { 'prettier' }, markdown = { 'prettier' },
        html = { 'prettier' }, css = { 'prettier' },
      },
      -- on save; a formatter that is not installed falls back to the language server
      format_on_save = function(buf)
        if vim.g.disable_autoformat or vim.b[buf].disable_autoformat then return end
        return { timeout_ms = 1000, lsp_format = 'fallback' }
      end,
    },
    init = function()
      vim.api.nvim_create_user_command('FormatToggle', function()
        vim.g.disable_autoformat = not vim.g.disable_autoformat
        vim.notify('Format on save: ' .. (vim.g.disable_autoformat and 'off' or 'on'))
      end, { desc = 'Toggle format on save' })
    end,
  },
}
