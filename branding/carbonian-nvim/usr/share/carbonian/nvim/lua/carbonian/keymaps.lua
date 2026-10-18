-- Keymaps that do not belong to a plugin. Plugin and LSP keys sit next to their plugin;
-- which-key shows all of them on <Space>.
local map = vim.keymap.set

map('i', 'kk', '<Esc>', { desc = 'Escape' })
map('n', '<Esc>', '<cmd>nohlsearch<CR>', { desc = 'Clear search highlight' })

map('n', '<C-h>', '<C-w>h', { desc = 'Window left' })
map('n', '<C-j>', '<C-w>j', { desc = 'Window down' })
map('n', '<C-k>', '<C-w>k', { desc = 'Window up' })
map('n', '<C-l>', '<C-w>l', { desc = 'Window right' })
map('n', '<leader>wv', '<C-w>v', { desc = 'Split right' })
map('n', '<leader>ws', '<C-w>s', { desc = 'Split below' })
map('n', '<leader>wd', '<C-w>c', { desc = 'Close window' })

map('n', '<leader>s', '<cmd>w<CR>', { desc = 'Save' })
map('n', '<leader>q', '<cmd>confirm qa<CR>', { desc = 'Quit' })

-- moving lines and keeping the selection while indenting
map('v', 'J', ":m '>+1<CR>gv=gv", { desc = 'Move lines down' })
map('v', 'K', ":m '<-2<CR>gv=gv", { desc = 'Move lines up' })
map('v', '<', '<gv')
map('v', '>', '>gv')

map('t', '<Esc><Esc>', '<C-\\><C-n>', { desc = 'Terminal normal mode' })

-- diagnostics
local function jump(count)
  return function()
    if vim.diagnostic.jump then
      vim.diagnostic.jump({ count = count, float = true })
    elseif count > 0 then
      vim.diagnostic.goto_next({ float = true })
    else
      vim.diagnostic.goto_prev({ float = true })
    end
  end
end
map('n', ']d', jump(1), { desc = 'Next diagnostic' })
map('n', '[d', jump(-1), { desc = 'Previous diagnostic' })
map('n', '<leader>cd', vim.diagnostic.open_float, { desc = 'Line diagnostics' })
