# Self-Hosted Elephant Compiler — Session Handoff Notes

## 1. Current Status (`master` after Stage 5)
- **Completed stages (`ROADMAP.md`)**:
  - **Stage 0 `[x]`**: Compile-time `embed_str` in Rust reference compiler.
  - **Stage 1 `[x]`**: Front-end (`compiler/span/`, `compiler/ast/`, `compiler/lexer/`, `compiler/parser/`, `compiler/pkg/`).
  - **Stage 2 `[x]`**: Type system & typechecker (`compiler/types/`, `compiler/typecheck/`).
  - **Stage 3 `[x]`**: Borrow checker & monomorphizer (`compiler/borrowcheck/`, `compiler/mono/`).
  - **Stage 4 `[x]`**: C11 codegen & CLI (`compiler/codegen_c/`, `compiler/main.elph`).
  - **Stage 5 `[x]`**: 3-stage fixed-point self-hosted bootstrap verified.
- **Files in `compiler/borrowcheck/`**:
  - `ast.elph`, `state.elph`, `checker.elph`, `exprs.elph`, `borrowcheck_test.elph`
- **Files in `compiler/mono/`**:
  - `types.elph`, `subst.elph`, `collect.elph`, `mono.elph`, `mono_test.elph`
- **Files in `compiler/codegen_c/`**:
  - `state.elph`, `program.elph`, `types_defs.elph`, `containers.elph`, `traits_fns.elph`, `stmts_exprs.elph`, `patterns.elph`, `builtins_a.elph`, `builtins_b.elph`, `codegen_test.elph`
- **Verified baseline**:
  - 3-stage bootstrap (`stage0` → `stage1` → `stage2` → `stage3` → `stage4.c`): `stage2.c`, `stage3.c`, and `stage4.c` are byte-for-byte identical (`10,144,569` bytes, SHA-256 `b06c41156f8d3e7ee5734584f4e68281b67b650c47329a9dfb3f037ecba56d49`).
  - `stage3 test compiler/codegen_c --all --asan`: **30 passed, 0 failed** (0 ASan/LSan errors).
  - `stage3 test compiler/codegen_c --all --release`: **30 passed, 0 failed**.
  - `stage3` vs `stage0` parity: **12/12 examples** matched byte-for-byte (`hello`, `adt_tree`, `calc`, `generics`, `graph`, `nbody`, `records`, `stack_vm`, `vec_demo`, `wordfreq`, `workers`, `ckw`).
  - `cargo test`: **183/183** passing on `src/` (Rust reference compiler completely intact).

## 2. Project Rules & User Directives
- **Strict zero-comments policy (`AGENTS.md`)**: NEVER write comments (`//`, `///`, `//!`, `/* */`) in any `.elph`, `.rs`, `.h`, or `.c` file. Always audit new directories with `rg '(//|/\*)' <dir>` before committing.
- **Commit after every passing milestone**: Only commit after both `--all --asan` and `--all` (`-O2`) pass cleanly.
- **Keep Rust `src/` intact**: Do NOT delete any Rust compiler code in `src/` until Stage 5 proves full equivalence and fixed-point bootstrap (`stage2` C == `stage3` C byte-for-byte + full integration/ASan suite).
- **100% standalone executables**: Zero external runtime files (`runtime/elephant_rt.h` will be embedded at compile time via `embed_str` in Stage 4).

## 3. Elephant Idioms & Gotchas Learned
- **Per-file imports**: Odin-style directory packages share one flat top-level namespace across files, but `import` declarations are per-file.
- **No `case` on strings**: Pattern matching has no string literal patterns; use `if str.eq(...) else if ...`.
- **String concat is `<>`**, not `++`.
- **Cannot return `StrView`** from functions; return `String` or `Option(String)`.
- **No borrows in `let` or `==`**: `&` and `mut` borrows may only appear directly as function call arguments or `case` scrutinees (`let x = &arr[i]` and `&a == b` are invalid).
- **No partial field moves out of records**: Never move a Move field (`x.field`) out of a binding; destructure (`let Foo(a, b) = x`) or `clone(&x.field)`.
- **No moving a scrutinee while borrowed by `case &x`**: Call `clone(&x)` inside the arm or match by value.
- **No moving scrutinee variable in wildcard `_ ->` arms**: Match remaining leaf variants individually when transforming by value.
- **Avoid conditional partial-move ambiguity**: Extract `Option(String)` via `case &expr.kind { ... }` before returning rather than destructuring `expr` under an `if cond` branch whose fallback arm leaves `expr` moved.
- **`Box(T)` behavior**: `&Box(T)` auto-coerces to `&T` on function parameters, so `clone(&b)` clones `T` (NOT `Box(T)` — use `box.unbox(b)` + `box.new(clone(&inner))`), and `b.field` does NOT auto-deref (extract a tiny helper taking `&T`).
- **No `Option<&T>` or slice references**: Pass `&Option(T)` and `(items: &Vec(T), start_idx: Int, ...)`.
- **Closure kinds**: Non-escaping borrowed closures use `fn(...)`; escaping heap closures use `Fn(...)`. Calling an `Fn` variable requires `let mut f` since calling borrows it as `mut`.
- **Syntax details**: Statements are newline-delimited (no `;`), `thread.scope { ... }` takes no parentheses, and literal `{`/`}` inside string literals must be escaped as `{{`/`}}`.
- **Moving out of `mut` / `Vec`**: Use `mem.replace(mut place, dummy)` and `option.take(mut vec[i])`.
- **Exhaustiveness on nested `Option`**: After matching `Variant(Some(v))`, use `Variant(_)` instead of `Variant(None)`.
- **Memoize recursive ADT type walks**: Mutually recursive ADTs (`CheckedExpr`/`CheckedBlock`/`CheckedStmt`/`DropTarget`) must memoize visited types across calls rather than removing from `visiting` on exit, or traversal becomes exponential.
- **Avoid moving owned values inside short-circuit `&&` / `||` RHS**: Moving a local inside the RHS of `&&` when the LHS may short-circuit can skip initialization of the drop or leak on short-circuit; prepare/clone values into bindings before the `&&` expression.
- **No `Option(StrView)` & `path.stem`/`path.basename` return `StrView`**: Use `""` sentinel `StrView` (or `Option(String)`), and convert `path.stem`/`path.basename` via `str.to_string(...)` when an owned `String` is needed.
- **Float literals in C codegen**: `float.to_string` uses `%g` (6 sig digits); codegen uses full 16/15-digit `float.format` + scientific scaling so `nbody.elph` matches IEEE-754 double precision. Also remember the Elephant lexer rejects `1e15`/`e308` float suffixes without workarounds — use decimal literals (`1000000000000000.0`) and `v - v != 0.0` for `Inf`.

## 4. Next Steps (Start Here Next Session)
1. **Post-Bootstrap Ergonomics (`ROADMAP.md`)**:
   - `Box(T)` auto-deref on field access (`b.field`)
   - Scoped local `&` aliases (`let v = &vec[i]`, `let v = &m[&k]`)
   - Zero-copy map access combinators (`map.with` / `map.with_mut`)
   - In-place mutable pattern matching (`case mut x`)
