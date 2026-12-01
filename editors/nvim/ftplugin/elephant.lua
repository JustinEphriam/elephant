vim.bo.commentstring = "// %s"
vim.bo.comments = "://"
vim.bo.shiftwidth = 2
vim.bo.tabstop = 2
vim.bo.softtabstop = 2
vim.bo.expandtab = true
vim.opt_local.iskeyword:remove("-")

vim.b.undo_ftplugin = "setl commentstring< comments< shiftwidth< tabstop< softtabstop< expandtab< iskeyword<"
