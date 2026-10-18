-- :CarbonianDoctor says what this setup finds on the machine and what it is missing.
-- :CarbonianLsp installs the default language servers and formatters with Mason.
local tools = {
  { 'git', 'plugins, gitsigns', true },
  { 'rg', 'search (ripgrep)', true },
  { { 'fd', 'fdfind' }, 'file picker (fd-find)', true },
  { { 'cc', 'gcc' }, 'treesitter parsers beyond the bundled ones (build-essential)', false },
  { 'node', 'Copilot and some language servers (nodejs)', false },
  { 'unzip', 'Mason packages shipped as zip (unzip)', false },
  { 'claude', 'Claude Code integration (<leader>a)', false },
  { 'lazygit', 'lazygit window (<leader>gg)', false },
}

local function has(names)
  for _, n in ipairs(type(names) == 'table' and names or { names }) do
    if vim.fn.executable(n) == 1 then return n end
  end
end

vim.api.nvim_create_user_command('CarbonianDoctor', function()
  local lines = { 'Carbonian Neovim ' .. tostring(vim.version()), '' }
  for _, t in ipairs(tools) do
    local found = has(t[1])
    local name = type(t[1]) == 'table' and t[1][1] or t[1]
    local mark = found and 'ok     ' or (t[3] and 'MISSING' or '--     ')
    lines[#lines + 1] = string.format('  %s %-8s %s%s', mark, name, t[2],
      found and '' or (t[3] and ' (needed)' or ' (optional)'))
  end
  lines[#lines + 1] = ''
  lines[#lines + 1] = '  nerd font icons: '
    .. (vim.g.have_nerd_font and 'on' or 'off (CARBONIAN_NERD_FONT=1 turns them on)')
  vim.api.nvim_echo({ { table.concat(lines, '\n') } }, true, {})
end, { desc = 'Check what this Neovim setup finds' })

vim.api.nvim_create_user_command('CarbonianLsp', function()
  pcall(function() require('lazy').load({ plugins = { 'mason.nvim' } }) end)
  local ok, registry = pcall(require, 'mason-registry')
  if not ok then
    return vim.notify('Mason is not loaded yet; try :Lazy sync', vim.log.levels.WARN)
  end
  local wanted = require('carbonian.packages')
  registry.refresh(function()
    for _, name in ipairs(wanted) do
      local found, pkg = pcall(registry.get_package, name)
      if found and not pkg:is_installed() then
        vim.notify('Mason: installing ' .. name)
        pkg:install()
      end
    end
  end)
end, { desc = 'Install the default language servers and formatters' })
