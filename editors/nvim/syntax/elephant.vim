if exists("b:current_syntax")
  finish
endif

syn case match

syn keyword elephantStorage      pub mut
syn keyword elephantKeyword      fn type const let return import spawn defer
syn keyword elephantConditional  case if else
syn keyword elephantRepeat       while for in break continue
syn keyword elephantBoolean      True False
syn keyword elephantNil          Nil
syn keyword elephantBuiltinType  Int Float Bool String StrView Vec Slice Box Map Thread Chan WaitGroup DirEntry Option Result
syn keyword elephantBuiltinCtor  Some None Ok Err DirEntry
syn keyword elephantBuiltin      clone debug echo

syn match elephantModule "\v<(vec|box|str|view|slice|arr|io|int|float|bool|fs|os|map|time|thread|chan|wg|mem)>\ze\."

syn match elephantFnName "\v<fn>\s+\zs[a-z_][a-zA-Z0-9_]*"
syn match elephantFnCall "\v<[a-z_][a-zA-Z0-9_]*>\ze\("

syn match elephantType "\v<[A-Z][a-zA-Z0-9_]*>"

syn match elephantNumber "\v<\d[0-9_]*>"
syn match elephantFloat  "\v<\d[0-9_]*\.\d[0-9_]*>"

syn match elephantOperator  "\v\|\>|\-\>|\<\>|\.\.|\=\=|\!\=|\<\=|\>\=|\+\=|\-\=|\*\=|\/\=|\%\=|\&\&|\|\||[&+\-*/%!=<>?]"
syn match elephantDelimiter "[{}()\[\],:.;]"

syn match  elephantEscape contained "\\[ntr\\\"{}]"
syn region elephantString start=+"+ skip=+\\\\\|\\"+ end=+"+ contains=elephantEscape

syn keyword elephantTodo contained TODO FIXME NOTE XXX
syn match   elephantComment "//.*$" contains=elephantTodo

hi def link elephantComment     Comment
hi def link elephantTodo        Todo
hi def link elephantString      String
hi def link elephantEscape      SpecialChar
hi def link elephantNumber      Number
hi def link elephantFloat       Float
hi def link elephantStorage     StorageClass
hi def link elephantKeyword     Keyword
hi def link elephantConditional Conditional
hi def link elephantRepeat      Repeat
hi def link elephantBoolean     Boolean
hi def link elephantNil         Constant
hi def link elephantBuiltinType Type
hi def link elephantBuiltinCtor Constant
hi def link elephantType        Type
hi def link elephantModule      Include
hi def link elephantBuiltin     Function
hi def link elephantFnName      Function
hi def link elephantFnCall      Function
hi def link elephantOperator    Operator
hi def link elephantDelimiter   Delimiter

let b:current_syntax = "elephant"
