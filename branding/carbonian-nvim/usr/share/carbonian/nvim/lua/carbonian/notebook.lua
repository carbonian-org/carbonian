-- Notebooks (.ipynb) in Neovim. The file opens as text in "percent" cells (`# %%`), through jupytext (python3-jupytext), and
-- saves back into the same .ipynb with `jupytext --update`, which keeps the outputs the notebook had saved. Cells run in a REPL
-- pane of tmux: carbonian-notebook's IPython for Python, R for R, the figures drawn as sixel (tmux with the sixel history shows
-- them again in the copy mode). A `# %%` Python or R file works the same way. Keys under <Space>n, shown by which-key.
local M = {}

local group = vim.api.nvim_create_augroup('carbonian_notebook', { clear = true })
local MARK = '^# %%%%'                      -- a cell starts at this line (a Lua pattern)
local VIM_MARK = '^# %%'                    -- the same for search()
local LANGS = {
  python = { ext = 'py', ft = 'python', repl = 'carbonian-notebook' },
  r = { ext = 'r', ft = 'r', repl = 'R --quiet --no-save', init = 'source("~/.config/carbonian/ggplot.R"); carbonian_sixel(TRUE)' },
  julia = { ext = 'jl', ft = 'julia', repl = 'julia' },
}

local function warn(msg) vim.notify('notebook: ' .. msg, vim.log.levels.WARN) end

local function need(cmd, hint)
  if vim.fn.executable(cmd) == 1 then return true end
  warn(cmd .. ' is not installed (' .. hint .. ')')
  return false
end

-- the language of a notebook, from its metadata
local function language_of(path)
  local ok, lines = pcall(vim.fn.readfile, path)
  if not ok then return nil end
  local okj, nb = pcall(vim.json.decode, table.concat(lines, '\n'))
  if not okj or type(nb) ~= 'table' or type(nb.metadata) ~= 'table' then return nil end
  local k, li = nb.metadata.kernelspec or {}, nb.metadata.language_info or {}
  return (k.language or li.name or 'python'):lower()
end

---------------------------------------------------------------------------- the file

local function read_ipynb(ev)
  local path = vim.fn.fnamemodify(ev.match, ':p')
  if vim.fn.filereadable(path) == 0 then   -- a notebook that does not exist yet: an empty Python one, made when it is written
    vim.b[ev.buf].carbonian_notebook = { path = path, ext = 'py', new = true }
    vim.bo[ev.buf].filetype = 'python'
    vim.bo[ev.buf].modified = false
    M.attach(ev.buf)
    return
  end
  local lang = LANGS[language_of(path) or '']
  if not lang or not need('jupytext', 'sudo apt install python3-jupytext') then
    local ok, lines = pcall(vim.fn.readfile, path)    -- as it is: JSON
    vim.api.nvim_buf_set_lines(ev.buf, 0, -1, false, ok and lines or {})
    vim.bo[ev.buf].filetype = 'json'
    vim.bo[ev.buf].modified = false
    return
  end
  local res = vim.system({ 'jupytext', '--to', lang.ext .. ':percent', '--output', '-', path }, { text = true }):wait()
  if res.code ~= 0 then
    warn('jupytext failed: ' .. vim.trim(res.stderr or ''))
    return
  end
  local lines = vim.split(res.stdout, '\n', { plain = true })
  if lines[#lines] == '' then table.remove(lines) end
  vim.api.nvim_buf_set_lines(ev.buf, 0, -1, false, lines)
  vim.b[ev.buf].carbonian_notebook = { path = path, ext = lang.ext }
  vim.bo[ev.buf].filetype = lang.ft
  vim.bo[ev.buf].modified = false
  M.attach(ev.buf)
end

local function write_ipynb(ev)
  local nb = vim.b[ev.buf].carbonian_notebook
  if not nb then return end   -- a notebook that was opened as JSON is not written as text
  local tmp = vim.fn.tempname() .. '.' .. nb.ext
  vim.fn.writefile(vim.api.nvim_buf_get_lines(ev.buf, 0, -1, false), tmp)
  local cmd = { 'jupytext', '--update', '--to', 'ipynb', tmp, '--output', nb.path }
  if nb.new then vim.list_extend(cmd, { '--set-kernel', '-' }) end   -- a new notebook gets the kernel of its language
  local res = vim.system(cmd, { text = true }):wait()
  vim.fn.delete(tmp)
  if res.code ~= 0 then
    warn('jupytext failed, nothing written: ' .. vim.trim(res.stderr or ''))
    return
  end
  nb.new = nil
  vim.bo[ev.buf].modified = false
  vim.notify('written ' .. vim.fn.fnamemodify(nb.path, ':t') .. ' (the saved outputs kept)')
end

vim.api.nvim_create_autocmd('BufReadCmd', { group = group, pattern = '*.ipynb', callback = read_ipynb })
vim.api.nvim_create_autocmd('BufWriteCmd', { group = group, pattern = '*.ipynb', callback = write_ipynb })

---------------------------------------------------------------------------- cells

-- the lines of the cell the cursor is in: first and last (the marker line is not part of the code)
function M.cell_range(buf, lnum)
  local total = vim.api.nvim_buf_line_count(buf)
  local first, last = 1, total
  for i = lnum, 1, -1 do
    if vim.fn.getline(i):match(MARK) then first = i + 1; break end
  end
  for i = lnum + 1, total do
    if vim.fn.getline(i):match(MARK) then last = i - 1; break end
  end
  return first, last
end

local function jump(dir)
  return function()
    local flags = dir > 0 and 'W' or 'bW'
    vim.fn.search(VIM_MARK, flags)
  end
end

local function new_cell(below, markdown)
  local buf = vim.api.nvim_get_current_buf()
  local first, last = M.cell_range(buf, vim.fn.line('.'))
  local marker = markdown and '# %% [markdown]' or '# %%'
  local body = markdown and { '# ' } or { '' }
  local lines = { '', marker }
  vim.list_extend(lines, body)
  if below then
    vim.api.nvim_buf_set_lines(buf, last, last, false, lines)
    vim.api.nvim_win_set_cursor(0, { last + #lines, markdown and 2 or 0 })
  else
    local at = first > 1 and first - 2 or 0            -- 0-based: the marker line of this cell
    local above = { marker }
    vim.list_extend(above, body)
    above[#above + 1] = ''
    vim.api.nvim_buf_set_lines(buf, at, at, false, above)
    vim.api.nvim_win_set_cursor(0, { at + 2, markdown and 2 or 0 })
  end
  vim.cmd('startinsert!')
end

---------------------------------------------------------------------------- the REPL pane in tmux

local function language_of_buffer(buf)
  local nb = vim.b[buf].carbonian_notebook
  for name, l in pairs(LANGS) do
    if (nb and nb.ext == l.ext) or vim.bo[buf].filetype == l.ft then return name, l end
  end
end

local function tmux(args, opts)
  return vim.system(vim.list_extend({ 'tmux' }, args), opts or { text = true }):wait()
end

local function pane_alive(id)
  return id and tmux({ 'display-message', '-p', '-t', id, '#{pane_id}' }).code == 0
end

-- the REPL of this buffer's language (one per buffer), started beside the editor if it is not there
function M.repl(buf, focus)
  buf = buf or vim.api.nvim_get_current_buf()
  if not vim.env.TMUX then warn('the REPL needs tmux (this Neovim is not in a tmux pane)'); return end
  local name, lang = language_of_buffer(buf)
  if not lang then warn('no REPL for this file type'); return end
  local cmd = lang.repl:match('^%S+')
  if vim.fn.executable(cmd) == 0 then warn(cmd .. ' is not installed'); return end
  local id = vim.b[buf].carbonian_repl
  if not pane_alive(id) then
    local nb = vim.b[buf].carbonian_notebook
    local dir = vim.fn.fnamemodify(nb and nb.path or vim.api.nvim_buf_get_name(buf), ':p:h')
    local res = tmux({ 'split-window', '-h', '-d', '-P', '-F', '#{pane_id}', '-c', dir, lang.repl })
    if res.code ~= 0 then warn('tmux: ' .. vim.trim(res.stderr or '')); return end
    id = vim.trim(res.stdout)
    vim.b[buf].carbonian_repl = id
    if lang.init and vim.fn.filereadable(vim.fn.expand('~/.config/carbonian/ggplot.R')) == 1 then
      vim.defer_fn(function() M.send(id, lang.init) end, 900)   -- figures as sixel in R
    end
  end
  if focus then tmux({ 'select-pane', '-t', id }) end
  return id
end

-- bracketed paste, so a cell of several lines reaches IPython or R as one piece, then Enter
function M.send(id, text)
  if not text:match('\n$') then text = text .. '\n' end
  tmux({ 'load-buffer', '-b', 'carbonian-nb', '-' }, { text = true, stdin = text })
  tmux({ 'paste-buffer', '-p', '-d', '-b', 'carbonian-nb', '-t', id })
  tmux({ 'send-keys', '-t', id, 'Enter' })
end

local function run_lines(first, last)
  local buf = vim.api.nvim_get_current_buf()
  local text = table.concat(vim.api.nvim_buf_get_lines(buf, first - 1, last, false), '\n')
  if vim.trim(text) == '' then return end
  local id = M.repl(buf)
  if id then M.send(id, text) end
end

function M.run_cell(advance)
  local buf = vim.api.nvim_get_current_buf()
  local first, last = M.cell_range(buf, vim.fn.line('.'))
  run_lines(first, last)
  if advance and vim.fn.search(VIM_MARK, 'W') > 0 then vim.cmd('normal! j') end   -- into the next cell
end

function M.run_selection()
  local a, b = vim.fn.line('v'), vim.fn.line('.')
  vim.api.nvim_feedkeys(vim.keycode('<Esc>'), 'nx', false)
  run_lines(math.min(a, b), math.max(a, b))
end

function M.run_above()
  local buf = vim.api.nvim_get_current_buf()
  local _, last = M.cell_range(buf, vim.fn.line('.'))
  run_lines(1, last)
end

function M.run_all() run_lines(1, vim.api.nvim_buf_line_count(vim.api.nvim_get_current_buf())) end

-- the notebook as carbonian-notebook shows it, in a pane beside the editor: what it saved (--last), or run in full
local function view(last)
  local nb = vim.b.carbonian_notebook
  if not nb then warn('this is not a notebook (.ipynb)'); return end
  if not vim.env.TMUX then warn('the viewer needs tmux'); return end
  if last == false and vim.bo.modified then vim.cmd('write') end
  local cmd = 'carbonian-notebook --nav ' .. (last and '--last ' or '') .. vim.fn.shellescape(nb.path) .. '; read -r _ 2>/dev/null'
  tmux({ 'split-window', '-h', '-c', vim.fn.fnamemodify(nb.path, ':h'), 'sh -c ' .. vim.fn.shellescape(cmd) })
end

---------------------------------------------------------------------------- the look of the cells

-- Each `# %%` line is a bar with the cell's label on the right (In [n], numbered as carbonian-notebook shows them, or markdown),
-- a rule across the window lies above it, and a Markdown cell has a tint of its own. The colours come from the colour scheme
-- (the palette's: the accent, the bright and the dim text, mixed with the background) and are made again when the scheme changes.
local ns = vim.api.nvim_create_namespace('carbonian_notebook')

local function mix(a, b, t)
  local function ch(n, s) return math.floor(n / s) % 256 end
  local function m(s) return math.floor(ch(a, s) + (ch(b, s) - ch(a, s)) * t + 0.5) end
  return m(65536) * 65536 + m(256) * 256 + m(1)
end

local function hl(name, key, fallback)
  return vim.api.nvim_get_hl(0, { name = name, link = false })[key] or fallback
end

function M.set_colors()
  local bg = hl('Normal', 'bg', hl('StatusLineNC', 'bg', 0x002b36))
  local accent, light = hl('Statement', 'fg', 0x6c71c4), hl('Function', 'fg', 0x9a9ee6)
  local dim, bright = hl('Comment', 'fg', 0x586e75), hl('Title', 'fg', 0xeee8d5)
  local bar = mix(bg, accent, 0.30)
  vim.api.nvim_set_hl(0, 'CarbonianCellMarker', { fg = light, bg = bar })
  vim.api.nvim_set_hl(0, 'CarbonianCellLabel', { fg = bright, bg = bar, bold = true })
  vim.api.nvim_set_hl(0, 'CarbonianCellRule', { fg = mix(bg, dim, 0.7) })
  vim.api.nvim_set_hl(0, 'CarbonianMarkdownCell', { bg = mix(bg, accent, 0.10) })
end
M.set_colors()
vim.api.nvim_create_autocmd('ColorScheme', { group = group, callback = M.set_colors })

function M.decorate(buf)
  if not vim.api.nvim_buf_is_valid(buf) then return end
  vim.api.nvim_buf_clear_namespace(buf, ns, 0, -1)
  local width = vim.o.columns
  local n, markdown = 0, false
  for i, line in ipairs(vim.api.nvim_buf_get_lines(buf, 0, -1, false)) do
    if line:match(MARK) then
      markdown = line:find('[markdown]', 1, true) ~= nil
      local label = 'markdown'
      if not markdown then n = n + 1; label = 'In [' .. n .. ']' end
      local opts = {
        line_hl_group = 'CarbonianCellMarker',
        virt_text = { { ' ' .. label .. ' ', 'CarbonianCellLabel' } },
        virt_text_pos = 'right_align',
        priority = 20,
      }
      if i > 1 then
        opts.virt_lines = { { { string.rep('─', width), 'CarbonianCellRule' } } }
        opts.virt_lines_above = true
      end
      vim.api.nvim_buf_set_extmark(buf, ns, i - 1, 0, opts)
    elseif markdown then
      vim.api.nvim_buf_set_extmark(buf, ns, i - 1, 0, { line_hl_group = 'CarbonianMarkdownCell', priority = 10 })
    end
  end
end

---------------------------------------------------------------------------- keys

function M.attach(buf)
  if vim.b[buf].carbonian_notebook_keys then return end
  vim.b[buf].carbonian_notebook_keys = true
  M.decorate(buf)
  vim.api.nvim_create_autocmd({ 'TextChanged', 'TextChangedI', 'BufEnter', 'VimResized' }, {
    group = group, buffer = buf, callback = function() M.decorate(buf) end,
  })
  local function map(mode, lhs, rhs, desc) vim.keymap.set(mode, lhs, rhs, { buffer = buf, desc = desc }) end
  map('n', ']]', jump(1), 'Next cell')
  map('n', '[[', jump(-1), 'Previous cell')
  map('n', '<leader>nk', function() M.repl(buf, true) end, 'REPL (start or go to)')
  map('n', '<leader>nr', function() M.run_cell(false) end, 'Run cell')
  map('n', '<leader>nj', function() M.run_cell(true) end, 'Run cell, next')
  map('x', '<leader>nr', M.run_selection, 'Run selection')
  map('n', '<leader>na', M.run_above, 'Run cells up to here')
  map('n', '<leader>nA', M.run_all, 'Run all cells')
  map('n', '<leader>no', function() new_cell(true, false) end, 'New cell below')
  map('n', '<leader>nO', function() new_cell(false, false) end, 'New cell above')
  map('n', '<leader>nm', function() new_cell(true, true) end, 'New Markdown cell')
  map('n', '<leader>nl', function() view(true) end, 'Saved output (last run)')
  map('n', '<leader>nv', function() view(false) end, 'Run it all in the viewer')
end

-- a plain `# %%` Python or R file gets the same keys
vim.api.nvim_create_autocmd('FileType', {
  group = group,
  pattern = { 'python', 'r' },
  callback = function(ev)
    for _, l in ipairs(vim.api.nvim_buf_get_lines(ev.buf, 0, 200, false)) do
      if l:match(MARK) then M.attach(ev.buf); return end
    end
  end,
})

return M
