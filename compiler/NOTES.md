# Self-Hosted Elephant Compiler — Session Handoff Notes

## 1. Current Status (`master` — Pure Self-Hosted Elephant)
- **Completed stages (`ROADMAP.md`)**:
  - **Stage 0 `[x]`**: Compile-time `embed_str` support.
  - **Stage 1 `[x]`**: Front-end (`compiler/span/`, `compiler/ast/`, `compiler/lexer/`, `compiler/parser/`, `compiler/pkg/`).
  - **Stage 2 `[x]`**: Type system & typechecker (`compiler/types/`, `compiler/typecheck/`).
  - **Stage 3 `[x]`**: Borrow checker & monomorphizer (`compiler/borrowcheck/`, `compiler/mono/`).
  - **Stage 4 `[x]`**: C11 codegen & CLI (`compiler/codegen_c/`, `compiler/main.elph`).
  - **Stage 5 `[x]`**: 3-stage fixed-point self-hosted bootstrap verified; Rust `src/`, `Cargo.toml`, `Cargo.lock`, and `tests/integration.rs` retired.
- **Compiler & test layout**:
  - `./elephant` is the standalone self-hosted compiler binary (`./elephant1` preserved as initial Rust-seeded bootstrap history).
  - `compiler/borrowcheck/`: `ast.elph`, `state.elph`, `checker.elph`, `exprs.elph`, `borrowcheck_test.elph`
  - `compiler/mono/`: `types.elph`, `subst.elph`, `collect.elph`, `mono.elph`, `mono_test.elph`
  - `compiler/codegen_c/`: `state.elph`, `needed.elph`, `program.elph`, `types_defs.elph`, `containers.elph`, `traits_fns.elph`, `stmts_exprs.elph`, `patterns.elph`, `builtins_a.elph`, `builtins_b.elph`, `codegen_test.elph`
  - `tests/`: native `.elph` integration suite (`runtime_test.elph`, `cli_test.elph`)
- **Verified baseline (`8d5511a`)**:
  - `./elephant` binary size: `3.6 MB`; `./elephant check`: `0.52 s`; `--emit-c`: `0.69 s`; cold dev (`-O0`) build: `1.94 s`; cold `--release`: `8.64 s`; warm `--release`: `0.76 s`.
  - `./elephant test tests --asan` / `tests` / `tests --release`: **15 passed, 0 failed** in all 3 modes (0 ASan/LSan errors).
  - `./elephant test compiler/codegen_c --all`: **32 passed, 0 failed**.
- **Next Session Goal**:
  - Plan a new self-hosted native backend in `.elph` to remove the external `gcc`/`cc` dependency (tracked in `ROADMAP.md` under *Next Session: Native Backend (Divorce `cc`/`gcc`)*).

## 2. Project Rules & User Directives
- **Strict zero-comments policy (`AGENTS.md`)**: NEVER write comments (`//`, `///`, `//!`, `/* */`) in any `.elph`, `.h`, or `.c` file. Always audit new directories with `rg '(//|/\*)' <dir>` before committing.
- **Commit after every passing milestone**: Only commit after both `--all --asan` and `--all` (`-O2`) pass cleanly.
- **Pure Elephant codebase**: Rust `src/` has been retired; `./elephant` builds `compiler/main.elph` directly, and `tests/` holds the native `.elph` integration suite.
- **100% standalone executables**: Zero external runtime files (`runtime/elephant_rt.h` is embedded at compile time via `embed_str`).

## 3. Elephant Idioms & Gotchas Learned
- **Per-file imports**: Odin-style directory packages share one flat top-level namespace across files, but `import` declarations are per-file.
- **No `case` on strings**: Pattern matching has no string literal patterns; use `if str.eq(...) else if ...`.
- **String concat is `<>`**, not `++`.
- **Cannot return `StrView`** from functions; return `String` or `Option(String)`.
- **Local borrows & `==`**: Read-only scoped local `&` aliases (`let v = &place`) freeze their source until block end; `let v = mut x` and `&a == b` remain invalid (`case mut x` binds disjoint `mut` payload borrows in place).
- **No partial field moves out of records**: Never move a Move field (`x.field`) out of a binding; destructure (`let Foo(a, b) = x`) or `clone(&x.field)`.
- **No moving a scrutinee while borrowed by `case &x`**: Call `clone(&x)` inside the arm or match by value.
- **No moving scrutinee variable in wildcard `_ ->` arms**: Match remaining leaf variants individually when transforming by value.
- **Avoid conditional partial-move ambiguity**: Extract `Option(String)` via `case &expr.kind { ... }` before returning rather than destructuring `expr` under an `if cond` branch whose fallback arm leaves `expr` moved.
- **`Box(T)` behavior**: `&Box(T)` auto-coerces to `&T` on function parameters, so `clone(&b)` clones `T` (NOT `Box(T)` — use `box.unbox(b)` + `box.new(clone(&inner))`), and `b.field` / `b.field = val` / `&b.field` / `mut b.field` auto-deref through `Box(T)` (including nested `Box(Box(T))`).
- **No `Option<&T>` or slice references**: Pass `&Option(T)` and `(items: &Vec(T), start_idx: Int, ...)`.
- **Closure kinds**: Non-escaping borrowed closures use `fn(...)`; escaping heap closures use `Fn(...)`. Calling an `Fn` variable requires `let mut f` since calling borrows it as `mut`.
- **Syntax details**: Statements are newline-delimited (no `;`), `thread.scope { ... }` takes no parentheses, and literal `{`/`}` inside string literals must be escaped as `{{`/`}}`.
- **Moving out of `mut` / `Vec`**: Use `mem.replace(mut place, dummy)` and `option.take(mut vec[i])`.
- **Exhaustiveness on nested `Option`**: After matching `Variant(Some(v))`, use `Variant(_)` instead of `Variant(None)`.
- **Memoize recursive ADT type walks**: Mutually recursive ADTs (`CheckedExpr`/`CheckedBlock`/`CheckedStmt`/`DropTarget`) must memoize visited types across calls rather than removing from `visiting` on exit, or traversal becomes exponential.
- **Avoid moving owned values inside short-circuit `&&` / `||` RHS**: Moving a local inside the RHS of `&&` when the LHS may short-circuit can skip initialization of the drop or leak on short-circuit; prepare/clone values into bindings before the `&&` expression.
- **No `Option(StrView)` & `path.stem`/`path.basename` return `StrView`**: Use `""` sentinel `StrView` (or `Option(String)`), and convert `path.stem`/`path.basename` via `str.to_string(...)` when an owned `String` is needed.
- **Float literals in C codegen**: `float.to_string` uses `%g` (6 sig digits); codegen uses full 16/15-digit `float.format` + scientific scaling so `nbody.elph` matches IEEE-754 double precision. Also remember the Elephant lexer rejects `1e15`/`e308` float suffixes without workarounds — use decimal literals (`1000000000000000.0`) and `v - v != 0.0` for `Inf`.

## 4. Post-Bootstrap Ergonomics Completed
- **`Box(T)` auto-deref on field access** (`b.field`, `b.field = val`, `&b.field`, `mut b.field`)
- **Scoped local `&` aliases** (`let v = &vec[i]`, `let v = &m[&k]`, `let f = &rec.field`)
- **Zero-copy map access combinators** (`map.with`, `map.with_mut`)
- **In-place mutable pattern matching** (`case mut x`)
