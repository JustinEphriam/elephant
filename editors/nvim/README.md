# Elephant Neovim Plugin

Provides filetype detection (`.elph` -> `elephant`), syntax highlighting, buffer-local comment/tab settings, and indentation for Elephant.

## Installation

### Using `lazy.nvim`

Add a local plugin spec pointing to this directory:

```lua
{
  dir = "/home/justin/Projects/elephant/editors/nvim",
  name = "elephant.nvim",
  ft = "elephant",
  -- Load ftdetect on startup so .elph files are recognized immediately
  lazy = false,
}
```

### Using `init.lua` directly

```lua
vim.opt.rtp:prepend("/home/justin/Projects/elephant/editors/nvim")
```

### Symlinking into `~/.config/nvim`

```bash
mkdir -p ~/.config/nvim/{ftdetect,syntax,ftplugin,indent}
ln -s /home/justin/Projects/elephant/editors/nvim/ftdetect/elephant.lua ~/.config/nvim/ftdetect/elephant.lua
ln -s /home/justin/Projects/elephant/editors/nvim/syntax/elephant.vim   ~/.config/nvim/syntax/elephant.vim
ln -s /home/justin/Projects/elephant/editors/nvim/ftplugin/elephant.lua ~/.config/nvim/ftplugin/elephant.lua
ln -s /home/justin/Projects/elephant/editors/nvim/indent/elephant.vim   ~/.config/nvim/indent/elephant.vim
```
