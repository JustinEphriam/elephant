# Elephant (`.elph`) Roadmap

Open work only; completed items are in [CHANGELOG.md](CHANGELOG.md).

**Goal:** What started as a personal exploration project now has a clear north star: be the **most efficient language per token unit** — measured as **performance per token unit** (maximum runtime and memory efficiency with compile-time safety, minimal boilerplate/syntax tokens, and no comments). Focus areas: ergonomics, second-class borrows, runtime/stdlib, compiler performance, and tooling — all lifetime-free (`'a`), GC-free, and race-free.

Items within each section are in priority order.

## Top Priority

- [ ] **`elephant fmt` (`gofmt`-style canonical formatter)** — zero-config, opinionated, idempotent formatter for `.elph` following Go's formatting rules:
  - single canonical style with zero configuration flags/knobs;
  - tabs for indentation (also aligns with minimal BPE tokens per line; update `editors/nvim/ftplugin/elephant.lua` when landing) and spaces only where alignment applies;
  - K&R same-line opening braces (`{` on same line, `} else {`, `} else if ... {`);
  - canonical spacing around operators, keywords, colons, arrows (`->`), pipes (`|>`), and delimiters, with no trailing whitespace and a single trailing newline;
  - sorted and grouped `import` blocks (`std:*` first, then local/relative packages);
  - preserves author line breaks (no forced column-width rewrapping) and normalizes trailing commas on multiline parameter/argument/record/array lists;
  - supports in-place formatting (`-w`), stdout output, and CI verification (`--check`).

## 1. Self-Hosted Native Backend (Linux x86_64)

Target: Linux `x86_64` only, System V AMD64 ABI, Intel assembly syntax (`.intel_syntax noprefix`) during bootstrap. Keep `--backend=c` (`gcc -O2`) as `--release` and differential test oracle until native `--release` matches or beats it, then retire GCC.

- [x] **Milestone 0 — Layout Engine, Linkable Runtime & CLI Wiring** — add `--backend=c` / `--backend=native`, `--emit-ir`, and `--emit-asm` flags in `compiler/main.elph`; build `compiler/ir/layout.elph` (exact System V AMD64 `size`, `align`, field/variant offsets verified against `cc`); build a cached static runtime archive (`libelephant_rt.a`) from `runtime/elephant_rt.h` and the 8 `std/*_rt.h` shims with external linkage.
- [x] **Milestone 1 — Flat Basic-Block SSA IR & Vertical-Slice x86_64 Backend** — create `compiler/ir/` (block-parameter SSA + explicit `Alloca`/`Load`/`Store` stack slots, verifier, and `--emit-ir` printer) and `compiler/codegen_x64/` emitting Intel-syntax `.s` (assembled with `as`, linked with `ld`/`cc`) following System V AMD64 ABI (≤16-byte structs in regs, >16-byte owned structs/ADTs via hidden `sret`). Exit gate: `examples/hello.elph`, arithmetic/floats, `if`/`while`/`for`, structs/enums/`case`, recursion, `String`/`Vec`, and `std:io` match `--backend=c`.
- [x] **Milestone 2 — Full Language & Stdlib Parity** — lower `Map`, `Arena`, `Pool`/`Handle`, `Box`, `[T; N]`, structural `==`/`hash`/`clone`/`debug`, string interpolation, borrowed & owned closures (`Fn`), `spawn`/`Thread`/`Chan`/`Mutex`/`WaitGroup`/`thread.scope`, `defer`/drop flags/short-circuit drops, `embed_str` (`.rodata`), `test` runner, and C FFI (`extern fn`/`link`/`source`). Exit gate: 100% parity vs `--backend=c` across `tests/`, all 26 `std:*` packages, and all 12 `examples/`; flip dev/test default to `--backend=native` while keeping `--release` on `--backend=c`.
- [x] **Milestone 3 — Self-Hosted Native Bootstrap** — compile `compiler/main.elph` with `--backend=native` and verify fixed-point bootstrap (`stage1` native → `stage2` native produces byte-identical output).
- [x] **Milestone 4 — Direct ELF64 `.o`, SSA Optimizer & Register Allocator (Ditching GCC)** — direct x86_64 machine-code encoder + ELF64 `.o` writer (drop `as`, link with `ld`/`lld`); SSA optimization pipeline (`mem2reg`, SCCP, GVN/CSE, DCE, CFG cleanup, small-function inlining, BCE/overflow elision, LICM); linear-scan register allocator with live-range splitting, coalescing, and peephole pass; replace C runtime shims with direct Linux `x86_64` syscalls and direct `libc`/`libm`/`libpthread` linking; benchmark native `--release` vs `gcc -O2` and retire GCC.

## 2. Language Ergonomics

- [ ] **Owned record-update syntax (`Type(..rec, field: val)`)** — consuming update for single-variant named records that moves untouched fields out of owned `rec` and drops overridden Move fields with zero runtime overhead (no auto-cloning `..&rec` form, preserving explicit `clone(&...)`).
- [ ] **User-defined interfaces** *(only if needed)* — static-dispatch `interface`/`impl` resolved at monomorphization; defer until inferred capabilities prove insufficient.

## 3. Runtime & Standard Library

- [ ] **Async I/O `Poller`** (`epoll` / `io_uring`) — event loop paired with OS worker threads, no `async`/`await` coloring.

## 4. Tooling

- [ ] **LSP server (`elephant lsp`)** — diagnostics, go-to-definition, hover types (Neovim `vim.lsp`).

## 5. Performance & Codegen

- [ ] **Native backend codegen & runtime optimization (further gains beyond `gcc -O2` parity)** — after Wave 13 (`./elephant` **`9,233,008` bytes**, **`-823,672 B` / `-8.2%`** vs pre-Wave-13 `10,056,680 B`; `tail_rec_elim_fn` with unchecked associative additive accumulator TRE + merge-return-stub support, mutual-recursion inliner guard + post-inline `eligible[fi]` refresh, non-aliasing `elim_dead_memzero_fn` + intra-block `elim_dead_stores_fn`, disjoint monotone-IV `promote_loop_mem_fn`, and 15-register XMM allocation when `!has_vec_pack` and spill-free), native benchmarks reached: `nbody 5M` **`206.9 ± 1.5 ms`** (`-3.7%` vs W12 `214.8 ± 2.2 ms`, min `204.5 ms`, vs `nbody_rs` `179.8 ± 3.1 ms`, `14,480 B`), `binary_trees 16` **`545.4 ± 9.9 ms`** (min **`529.6 ms`** vs W12 `536.5 ms`, vs `bt_c` `404.5 ± 7.3 ms`; `el_ir_drop__Tree` `2,240 → 42 B`, binary `27,736 → 14,936 B` / **`-46.1%`**, `27%` smaller than `bt_c` `20,448 B`), `mandelbrot_mt 4000` **`188.5 ± 2.2 ms`** (vs W12 `187.1 ± 3.0 ms`, GCC `176.2 ± 1.5 ms`, inner loop `66 → 63 B`, `15,456` vs `16,400 B`), `sieve 20M` **`44.8 ± 1.8 ms`** (vs W12 `44.0 ± 2.5 ms`, `13,392 B`), and `./elephant check compiler/main.elph` **`1.314 ± 0.009 s`** (`-0.7%` vs W12 `1.324 ± 0.011 s`, `570.8 MiB`). Remaining work: wider SIMD (`f32x4` / AVX2+FMA), `mandelbrot_mt` increment-first loop inversion (to eliminate one branch/iter vs GCC `-O2`), and replacing `runtime/elephant_rt.h` C helpers with pure Elephant / direct libc where worthwhile.
- [ ] **Multi-workload benchmark & asm audit** *(do before the other perf items)* — Elephant `--release` vs C (`gcc -O2`) and Go with `hyperfine` + `objdump`: integer/sorting/sieve loops, matrix multiply, `Map`/string processing, `Box` vs `Arena` vs `Pool` trees, float/math.
- [ ] **Emit C `restrict` on `mut` parameters** — the single-writer borrow checker makes this sound; enables load hoisting and vectorization.
- [ ] **Extended BCE & loop-induction overflow elimination** — `while i < n`, stencils (`i - 1` / `i + 1`), nested/2D indexing.
- [ ] **Redundant temporary copy elimination & `-fno-math-errno`** — audit emitted `T __t = val;` temporaries; evaluate `-fno-math-errno` (`std:math` now wraps `<math.h>`).

## 6. Compiler Speed

- [ ] **Store `TypeId` directly on IR/AST nodes** *(optional follow-up; `TypeInterner`, precomputed ADT property bitmasks, flat-`Vec` `Unifier`, and `TypeId`-indexed `mono`/`codegen_c` tables are complete — see [CHANGELOG.md](CHANGELOG.md)).*

## Deferred

Async `Poller`, user-defined interfaces, LSP (not scheduled until the language spec and core semantics are nailed down).

## Evidence-gated

**Second-class borrow-carrying structs** — a struct holding a `StrView` / `Slice` / `&` that can be passed down but never returned, stored, or put in a container (transitive, no lifetimes). Not scheduled. Revisit only if the self-hosted compiler or a comparable large program shows repeated friction:
- cloning an input only to satisfy ownership (e.g. `run(clone(src))` on large inputs),
- threading the same `&src` through more than three call levels,
- returning index pairs where a view would be natural.

If these are rare, the owning-struct, per-call-borrow, `Handle`/`Arena`, and combinator patterns (SPEC §10) stay the answer and the language is unchanged.
