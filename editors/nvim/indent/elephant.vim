if exists("b:did_indent")
  finish
endif
let b:did_indent = 1

setlocal indentexpr=GetElephantIndent(v:lnum)
setlocal indentkeys=0{,0},0),!^F,o,O

let b:undo_indent = "setl indentexpr< indentkeys<"

if exists("*GetElephantIndent")
  finish
endif

function! GetElephantIndent(lnum) abort
  let l:prev = prevnonblank(a:lnum - 1)
  if l:prev == 0
    return 0
  endif

  let l:prev_line = substitute(getline(l:prev), '//.*$', '', '')
  let l:curr_line = substitute(getline(a:lnum), '//.*$', '', '')
  let l:ind = indent(l:prev)

  if l:prev_line =~# '[{(\[]\s*$'
    let l:ind += shiftwidth()
  endif

  if l:curr_line =~# '^\s*[})\]]'
    let l:ind -= shiftwidth()
  endif

  return l:ind < 0 ? 0 : l:ind
endfunction
