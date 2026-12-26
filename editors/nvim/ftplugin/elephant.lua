vim.bo.commentstring = "// %s"
vim.bo.comments = "://"
vim.bo.tabstop = 4
vim.bo.shiftwidth = 0
vim.bo.softtabstop = 0
vim.bo.expandtab = false
vim.opt_local.iskeyword:remove("-")

vim.b.undo_ftplugin = "setl commentstring< comments< shiftwidth< tabstop< softtabstop< expandtab< iskeyword<"
