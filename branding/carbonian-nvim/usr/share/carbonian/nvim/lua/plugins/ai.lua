-- AI for coding. Both pieces switch on only when their program exists: Copilot needs
-- node (20 or newer), Claude Code needs the `claude` CLI. Sign in to Copilot with :Copilot auth.
return {
  {
    -- inline suggestions as ghost text. Alt+l accepts, Alt+n / Alt+p cycle, Alt+e dismisses
    -- (not Alt+[ : it is how a terminal starts an escape sequence)
    'zbirenbaum/copilot.lua',
    cmd = 'Copilot',
    event = 'InsertEnter',
    cond = function() return vim.fn.executable('node') == 1 end,
    opts = {
      panel = { enabled = false },
      suggestion = {
        enabled = true,
        auto_trigger = true,
        keymap = { accept = '<M-l>', next = '<M-n>', prev = '<M-p>', dismiss = '<M-e>' },
      },
      filetypes = { markdown = true, gitcommit = false, help = false, ['.'] = false },
    },
  },

  {
    -- Claude Code in a terminal split, talking to the editor (selection, open files, diffs)
    'coder/claudecode.nvim',
    dependencies = { 'folke/snacks.nvim' },
    cond = function() return vim.fn.executable('claude') == 1 end,
    opts = { terminal = { provider = 'snacks' } },
    keys = {
      { '<leader>ac', '<cmd>ClaudeCode<CR>', desc = 'Claude Code (toggle)' },
      { '<leader>af', '<cmd>ClaudeCodeFocus<CR>', desc = 'Claude Code (focus)' },
      { '<leader>ab', '<cmd>ClaudeCodeAdd %<CR>', desc = 'Add this file' },
      { '<leader>as', '<cmd>ClaudeCodeSend<CR>', mode = 'v', desc = 'Send selection' },
      { '<leader>aa', '<cmd>ClaudeCodeDiffAccept<CR>', desc = 'Accept the diff' },
      { '<leader>ad', '<cmd>ClaudeCodeDiffDeny<CR>', desc = 'Deny the diff' },
    },
  },
}
