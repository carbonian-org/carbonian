-- What :CarbonianLsp installs with Mason (Mason package names): language servers and formatters.
-- Servers that are not here still work if their executable is on the PATH (see plugins/lsp.lua).
return {
  'lua-language-server', 'bash-language-server', 'clangd', 'basedpyright', 'ruff',
  'marksman', 'json-lsp', 'yaml-language-server', 'stylua', 'shfmt',
}
