local function group(name) return vim.api.nvim_create_augroup('carbonian_' .. name, { clear = true }) end

vim.api.nvim_create_autocmd('TextYankPost', {
  group = group('yank'),
  callback = function() vim.highlight.on_yank({ timeout = 150 }) end,
})

-- back to where the file was left
vim.api.nvim_create_autocmd('BufReadPost', {
  group = group('lastpos'),
  callback = function(ev)
    local mark = vim.api.nvim_buf_get_mark(ev.buf, '"')
    if mark[1] > 0 and mark[1] <= vim.api.nvim_buf_line_count(ev.buf) then
      pcall(vim.api.nvim_win_set_cursor, 0, mark)
    end
  end,
})

-- files changed outside (a git checkout in another pane) show up when the window gets focus
vim.api.nvim_create_autocmd({ 'FocusGained', 'TermClose', 'TermLeave' }, {
  group = group('checktime'),
  callback = function()
    if vim.o.buftype ~= 'nofile' then vim.cmd('checktime') end
  end,
})

vim.api.nvim_create_autocmd('VimResized', {
  group = group('resize'),
  callback = function() vim.cmd('tabdo wincmd =') end,
})

-- :w into a directory that does not exist yet creates it
vim.api.nvim_create_autocmd('BufWritePre', {
  group = group('mkdir'),
  callback = function(ev)
    if ev.match:match('^%w%w+:[\\/][\\/]') then return end
    vim.fn.mkdir(vim.fn.fnamemodify(vim.uv.fs_realpath(ev.match) or ev.match, ':p:h'), 'p')
  end,
})

-- q closes the read-only helper windows
vim.api.nvim_create_autocmd('FileType', {
  group = group('close_q'),
  pattern = { 'help', 'qf', 'man', 'checkhealth', 'lspinfo', 'notify' },
  callback = function(ev)
    vim.bo[ev.buf].buflisted = false
    vim.keymap.set('n', 'q', '<cmd>close<CR>', { buffer = ev.buf, silent = true })
  end,
})

vim.api.nvim_create_autocmd('TermOpen', {
  group = group('term'),
  callback = function()
    vim.wo.number, vim.wo.relativenumber, vim.wo.signcolumn = false, false, 'no'
  end,
})
