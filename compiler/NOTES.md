# Self-Hosted Elephant Compiler — Session Handoff Notes

## 1. Current Status (`master` after `5e42cf6`)
- **Completed stages (`ROADMAP.md`)**:
  - **Stage 0 `[x]`**: Compile-time `embed_str` in Rust reference compiler.
  - **Stage 1 `[x]`**: Front-end (`compiler/span/`, `compiler/ast/`, `compiler/lexer/`, `compiler/parser/`, `compiler/pkg/`).
  - **Stage 2 `[x]`**: Type system & typechecker (`compiler/types/`, `compiler/typecheck/`).
- **Files in `compiler/typecheck/`**:
  - `unify.elph`, `const_eval.elph`, `builtins.elph` (all 249 builtins), `core_test.elph`
  - `state.elph`, `passes.elph`, `passes_test.elph`
  - `checker.elph`, `stmt_expr.elph`, `calls.elph`, `patterns.elph`, `typecheck_test.elph`
- **Verified baseline**:
  - `cargo run --manifest-path /home/justin/Projects/elephant/Cargo.toml -- test /home/justin/Projects/elephant/compiler/typecheck --all --asan`: **20 passed, 0 failed** (including self-typechecking `examples/ckw` and all 7 `compiler/*` packages including `compiler/typecheck` itself).
  - `cargo run --manifest-path /home/justin/Projects/elephant/Cargo.toml -- test /home/justin/Projects/elephant/compiler/typecheck --all`: **20 passed, 0 failed** (`-O2`, zero GCC warnings/errors).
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
- **Closure kinds**: Non-escaping borrowed closures use `fn(...)`; escaping heap closures use `Fn(...)`.
- **Syntax details**: Statements are newline-delimited (no `;`), `thread.scope { ... }` takes no parentheses, and literal `{`/`}` inside string literals must be escaped as `{{`/`}}`.
- **Moving out of `mut` / `Vec`**: Use `mem.replace(mut place, dummy)` and `option.take(mut vec[i])`.
- **Exhaustiveness on nested `Option`**: After matching `Variant(Some(v))`, use `Variant(_)` instead of `Variant(None)`.

## 4. Next Steps (Start Here Next Session)
1. **Quick sanity check**:
   ```bash
   cargo run --manifest-path /home/justin/Projects/elephant/Cargo.toml -- test /home/justin/Projects/elephant/compiler/typecheck --all --asan
   ```
2. **Stage 3 — Borrow checker & monomorphizer**:
   - Port `src/borrowcheck.rs` (3,044 lines) -> `compiler/borrowcheck/` (ownership/move states, aliasing exclusivity, frozen `case &x`, view provenance, loop definite-reassignment, drop flags and drop schedules). Test positive cases, negative diagnostics, and self-borrowchecking `examples/ckw` + all `compiler/*` packages.
   - Port `src/mono.rs` (3,092 lines) -> `compiler/mono/` (reachable monomorphization, topological struct ordering, structural `eq`/`hash`/`clone`/`debug` instantiation). Test + self-monomorphize `examples/ckw` + `compiler/*`.
   - Verify `--all --asan`, `--all` (`-O2`), and zero comments; mark Stage 3 `[x]` in `ROADMAP.md`; commit.
3. **Stage 4 — C11 codegen & CLI**:
   - Port `src/codegen_c.rs` (9,425 lines) -> `compiler/codegen_c/` (embedding `runtime/elephant_rt.h` via `embed_str`).
   - Port `src/main.rs` (280 lines) -> `compiler/main.elph` (`check`, `build`, `run`, `test`, `--checked`/`--release`, `--asan`).
   - Verify, mark Stage 4 `[x]` in `ROADMAP.md`, commit.
4. **Stage 5 — 3-stage fixed-point bootstrap**:
   - Compile `stage0` (Rust) -> `stage1` -> `stage2` -> `stage3`, confirm byte-for-byte identical C output between `stage2` and `stage3`, run the full integration and ASan suite, mark Stage 5 `[x]` in `ROADMAP.md`, and commit.
