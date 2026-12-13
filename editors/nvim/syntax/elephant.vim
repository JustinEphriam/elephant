if exists("b:current_syntax")
  finish
endif

syn case match

syn keyword elephantStorage      pub mut
syn keyword elephantKeyword      fn type const let return import spawn defer test
syn keyword elephantConditional  case if else
syn keyword elephantRepeat       while for in break continue
syn keyword elephantBoolean      True False
syn keyword elephantNil          Nil
syn keyword elephantBuiltinType  Int I8 I16 I32 I64 U8 Byte U16 U32 U64 Float F32 F64 Bool Never String StrView Vec Slice Box Map Pool Handle Arena ArenaRef ArenaSlice ArenaStr ArenaMark Mutex Thread Chan WaitGroup DirEntry Option Result
syn keyword elephantBuiltinCtor  Some None Ok Err DirEntry
syn keyword elephantBuiltin      clone debug echo assert assert_eq assert_ne
syn match   elephantBuiltin      "\v<(i8|i16|i32|i64|int|u8|byte|u16|u32|u64|f32|f64|float)>\ze\("

syn match elephantModule "\v<(vec|box|str|slice|arr|io|int|float|bool|fs|os|map|pool|arena|mutex|option|result|time|thread|chan|wg|mem|bit)>\ze\."

syn match elephantFnName "\v<fn>\s+\zs[a-z_][a-zA-Z0-9_]*"
syn match elephantFnCall "\v<[a-z_][a-zA-Z0-9_]*>\ze\("

syn match elephantType "\v<[A-Z][a-zA-Z0-9_]*>"

syn match elephantNumber "\v<\d[0-9_]*([iu](8|16|32|64))?>"
syn match elephantNumber "\v<0[xX][0-9a-fA-F_]+([iu](8|16|32|64))?>"
syn match elephantNumber "\v<0[bB][01_]+([iu](8|16|32|64))?>"
syn match elephantNumber "\v<0[oO][0-7_]+([iu](8|16|32|64))?>"
syn match elephantFloat  "\v<\d[0-9_]*(\.\d[0-9_]*)?([eE][+-]?\d[0-9_]*)?(f(32|64))?>"

syn match elephantOperator  "\v\|\>|\-\>|\<\>|\.\.\<|\.\.\=|\.\.|\=\=|\!\=|\<\=|\>\=|\+\=|\-\=|\*\=|\/\=|\%\=|\&\&|\|\||[&|+\-*/%!=<>?]"
syn match elephantDelimiter "[{}()\[\],:.;]"

syn match  elephantEscape contained "\\[ntr\\\"{}]"
syn region elephantString start=+"+ skip=+\\\\\|\\"+ end=+"+ contains=elephantEscape
syn match  elephantCharEscape contained "\\[ntr0\\'\"]\|\\x[0-9a-fA-F]\{2}"
syn region elephantChar start=+'+ skip=+\\\\\|\\'+ end=+'+ contains=elephantCharEscape oneline

syn keyword elephantTodo contained TODO FIXME NOTE XXX
syn match   elephantComment "//.*$" contains=elephantTodo

hi def link elephantComment     Comment
hi def link elephantTodo        Todo
hi def link elephantString      String
hi def link elephantEscape      SpecialChar
hi def link elephantChar        Character
hi def link elephantCharEscape  SpecialChar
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
