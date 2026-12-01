# AGENTS.md

Guidelines for coding agents working in the Elephant (`.elph`) repository.

## 1. No Comments Policy (Strict Rule)

- **Do NOT write comments in any code file** (`.rs`, `.elph`, `.h`, `.c`, `.lua`, `.vim`) or in generated C output.
  - Forbidden: `//`, `///`, `//!`, `/* ... */`, `--` (Lua comments), and Vimscript `"` comment lines.
  - Rationale: comments drift out of sync with code, misdirect readers and agents, and consume context window tokens without adding executable truth.
- Express intent through clear symbol names, small single-purpose functions, `SPEC.md`, and tests.

## 2. Project Overview & Constraints

- **Language**: Elephant (`.elph`) — a Gleam-inspired native language with zero-GC single-owner move semantics, implicit RAII `drop`, and second-class borrows (no `'a` lifetimes, no references stored in ADTs or returned from functions).
- **Dependencies**:
  - Rust compiler crate (`Cargo.toml`): pure `std` only — do not add external Cargo dependencies.
  - C11 runtime (`runtime/elephant_rt.h`): standard C11 + libc only.
- **Documentation**: Language semantics live in `SPEC.md`. Keep `SPEC.md` aligned whenever syntax, type rules, or built-ins change.

## 3. Repository Layout

- `src/span.rs` — `Span`, `Diagnostic`, and source-snippet error formatting
- `src/lexer.rs` — tokenizer with `newline_before` tracking
- `src/ast.rs` — untyped AST definitions
- `src/parser.rs` — recursive-descent + Pratt expression parser
- `src/types.rs` — `Type`, `TypeEnv`, `is_copy`, cycle checks, typed AST
- `src/typecheck.rs` — unification type inference, coercions, exhaustiveness checking
- `src/borrowcheck.rs` — ownership states, aliasing checks, frozen `case &x`, drop-flag & drop-schedule analysis
- `src/mono.rs` — reachable monomorphization and topological struct ordering
- `src/package.rs` — Odin-style multi-file directory package loader and visibility/import rewriter
- `src/codegen_c.rs` — standard C11 code generator
- `src/lib.rs` / `src/main.rs` — library entrypoints and CLI (`check`, `build`, `run`)
- `runtime/elephant_rt.h` — inline C11 + POSIX runtime (`ElNil`, `ElString`, `ElWaitGroup`, `fs`/`os`/`time` helpers)
- `examples/*.elph` & `examples/ckw/` — runnable example programs and multi-threaded C keyword analyzer
- `tests/integration.rs` — end-to-end compile/run, ASan, and negative compile-error tests
- `editors/nvim/` — Neovim filetype, syntax, ftplugin, and indent support
- `ROADMAP.md` — planned ergonomics, runtime, and tooling improvements

## 4. Core Compiler Invariants

- **Single-writer exclusivity**: a variable borrowed as `mut` in a call cannot alias any other `mut`, `&`, or by-value argument in the same call.
- **Borrowed `case &x`**: binds `Copy` fields by copy and Move fields as `&` borrows while freezing `x` against moves, `mut` borrows, and reassignment inside the arms.
- **Deterministic RAII drops**: every owned Move binding, unused Move expression result, `TempBorrow` rvalue, overwritten `let mut` value, ignored Move wildcard in owned `case`, and live Move local on early `return` must be dropped exactly once.
- **ISO C11 compliance**: generated C must compile cleanly with `cc -std=c11 -O2 -Wall -Wextra -Werror -Wno-unused-parameter -Wno-unused-variable -pthread` (no GNU extensions).

## 5. Verification Commands

Run from `/home/justin/Projects/elephant`:

```bash
cargo test
cargo run -- check examples/adt_tree.elph
cargo run -- run examples/hello.elph
cargo run -- run examples/vec_demo.elph
cargo run -- run examples/adt_tree.elph
```
