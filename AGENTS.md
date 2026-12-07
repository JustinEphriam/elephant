# AGENTS.md

Guidelines for coding agents working in the Elephant (`.elph`) repository.

## 1. No Comments Policy (Strict Rule)

- **Do NOT write comments in any code file** (`.elph`, `.h`, `.c`, `.lua`, `.vim`) or in generated C output.
  - Forbidden: `//`, `///`, `//!`, `/* ... */`, `--` (Lua comments), and Vimscript `"` comment lines.
  - Rationale: comments drift out of sync with code, misdirect readers and agents, and consume context window tokens without adding executable truth.
- Express intent through clear symbol names, small single-purpose functions, `SPEC.md`, and tests.

## 2. Project Overview & Constraints

- **Language**: Elephant (`.elph`) — a Gleam-inspired native language with zero-GC single-owner move semantics, implicit RAII `drop`, and second-class borrows (no `'a` lifetimes, no references stored in ADTs or returned from functions).
- **Dependencies**:
  - Self-hosted Elephant compiler (`compiler/`, built by `./elephant`): pure `.elph` with zero external dependencies.
  - C11 runtime (`runtime/elephant_rt.h`): standard C11 + libc only.
- **Documentation**: Language semantics live in `SPEC.md`. Keep `SPEC.md` aligned whenever syntax, type rules, or built-ins change.

## 3. Repository Layout

- `compiler/span/` — `Span`, `Diagnostic`, and source-snippet error formatting
- `compiler/lexer/` — tokenizer with `newline_before` tracking
- `compiler/ast/` — untyped AST definitions
- `compiler/parser/` — recursive-descent + Pratt expression parser
- `compiler/types/` — `Type`, `TypeEnv`, `is_copy`, cycle checks, typed AST
- `compiler/typecheck/` — unification type inference, coercions, exhaustiveness checking
- `compiler/borrowcheck/` — ownership states, aliasing checks, frozen `case &x`, drop-flag & drop-schedule analysis
- `compiler/mono/` — reachable monomorphization and topological struct ordering
- `compiler/pkg/` — Odin-style multi-file directory package loader and visibility/import rewriter
- `compiler/codegen_c/` — standard C11 code generator
- `compiler/main.elph` — CLI entrypoint (`check`, `build`, `run`, `test`)
- `runtime/elephant_rt.h` — inline C11 + POSIX runtime (`ElNil`, `ElString`, `ElWaitGroup`, `fs`/`os`/`time` helpers), embedded via `embed_str`
- `examples/*.elph` & `examples/ckw/` — runnable example programs and multi-threaded C keyword analyzer
- `tests/` — native Elephant integration suite (`runtime_test.elph`, `cli_test.elph`)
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
./elephant test tests --asan
./elephant test compiler/codegen_c --all --asan
./elephant check examples/adt_tree.elph
./elephant run examples/hello.elph
./elephant build compiler/main.elph -o ./elephant.new
```
