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
  - Nail down the Elephant language spec and eliminate remaining spec/compiler inconsistencies (before considering any native backend).

## 2. Project Rules & User Directives
- **Strict zero-comments policy (`AGENTS.md`)**: NEVER write comments (`//`, `///`, `//!`, `/* */`) in any `.elph`, `.h`, or `.c` file. Always audit new directories with `rg '(//|/\*)' <dir>` before committing.
- **Commit after every passing milestone**: Only commit after both `--all --asan` and `--all` (`-O2`) pass cleanly.
- **Pure Elephant codebase**: Rust `src/` has been retired; `./elephant` builds `compiler/main.elph` directly, and `tests/` holds the native `.elph` integration suite.
- **100% standalone executables**: Zero external runtime files (`runtime/elephant_rt.h` is embedded at compile time via `embed_str`).

## 3. Elephant Idioms & Gotchas Learned
- **Per-file imports**: Odin-style directory packages share one flat top-level namespace across files, but `import` declarations are per-file.
- **String concat is `<>`**, not `++`.
- **Bare `StrView` / `Slice(a)` function returns** are supported (zero `'a` annotations; returns may only derive from static literals or `&`/`mut`/view params; call sites freeze the union of borrowed/view args). Compound types containing views (`Option(StrView)`, tuples, structs, containers) remain banned.
- **Local borrows & `mut`**: Read-only (`let v = &place`) and exclusive mutable (`let r = mut place`) scoped local aliases freeze their field path until block end; `case mut x` binds disjoint `mut` payload borrows in place.
- **No partial field moves out of records**: Never move a Move field (`x.field`) out of a binding; destructure (`let Foo(a, b) = x`) or `clone(&x.field)`.
- **No moving a scrutinee while borrowed by `case &x`**: Call `clone(&x)` inside the arm or match by value.
- **Avoid conditional partial-move ambiguity**: Extract `Option(String)` via `case &expr.kind { ... }` before returning rather than destructuring `expr` under an `if cond` branch whose fallback arm leaves `expr` moved.
- **`Box(T)` behavior**: `&Box(T)` auto-coerces to `&T` for concrete parameters (`f(x: &T)`), while unconstrained generic parameters (`clone(&b)`) preserve `Box(T)` so `clone(&b)` returns `Box(T)` directly; `b.field` / `b.field = val` / `&b.field` / `mut b.field` auto-deref through `Box(T)` (including nested `Box(Box(T))`).
- **No `Option<&T>` or slice references**: Pass `&Option(T)` and `(items: &Vec(T), start_idx: Int, ...)`.
- **Closure kinds**: Non-escaping borrowed closures use `fn(...)` (inline or scoped `let f = fn(...) { ... }`, callable without `mut`); escaping heap closures use `Fn(...)`. Calling an `Fn` variable requires `let mut f` since calling borrows it as `mut`. Local non-capturing `fn helper(...) { ... }` declarations are allowed inside blocks and hoisted for mutual recursion.
- **Syntax details**: Statements are newline-delimited (no `;`), `thread.scope { ... }` takes no parentheses, and literal `{`/`}` inside string literals must be escaped as `{{`/`}}`.
- **Moving out of `mut` / `Vec`**: Use `mem.take(mut place)` for `Option`/`Vec`/`String`/`Map`, or `mem.replace(mut place, dummy)` for other types.
- **Memoize recursive ADT type walks**: Mutually recursive ADTs (`CheckedExpr`/`CheckedBlock`/`CheckedStmt`/`DropTarget`) must memoize visited types across calls rather than removing from `visiting` on exit, or traversal becomes exponential.
- **No `Option(StrView)` & `path.stem`/`path.basename` return `StrView`**: Use `""` sentinel `StrView` (or `Option(String)`), and convert `path.stem`/`path.basename` via `str.to_string(...)` when an owned `String` is needed.
- **Float formatting**: `float.to_string` uses `%g` (6 sig digits); codegen uses full 16/15-digit `float.format` + scientific scaling so `nbody.elph` matches IEEE-754 double precision. Use `v - v != 0.0` for `Inf`.

## 4. Post-Bootstrap Ergonomics Completed
- **`Box(T)` auto-deref on field access** (`b.field`, `b.field = val`, `&b.field`, `mut b.field`)
- **Scoped local `&` aliases** (`let v = &vec[i]`, `let v = &m[&k]`, `let f = &rec.field`)
- **Zero-copy map access combinators** (`map.with`, `map.with_mut`)
- **In-place mutable pattern matching** (`case mut x`)
- **Mutable owned parameters** (`fn f(mut x: T)`, `fn(mut acc, x)`, `Fn(mut x: T) -> R`), keeping `x: mut T` as exclusive borrow
- **Two-phase borrows & pure `Copy` field reads with moves** (`vec.push(mut v, vec.len(&v))`, `vec.push(mut v, v[0])`, `Node(scrut, scrut.span)`)
- **Local nested `fn` helpers & scoped `let`-bound closures** (`fn helper(...) { ... }` hoisted inside blocks, non-capturing; `let f = fn(...) { ... }` stack-allocated with transitive capture aliasing and `defer` pinning)
