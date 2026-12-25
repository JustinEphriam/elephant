# Elephant (`.elph`) Roadmap

Open work only; completed items are in [CHANGELOG.md](CHANGELOG.md).

**Goal:** What started as a personal exploration project now has a clear north star: be the **most efficient language per token unit** — measured as **performance per token unit** (maximum runtime and memory efficiency with compile-time safety, minimal boilerplate/syntax tokens, and no comments). Focus areas: ergonomics, second-class borrows, runtime/stdlib, compiler performance, and tooling — all lifetime-free (`'a`), GC-free, and race-free.

Items within each section are in priority order.

## 1. Self-Hosted Native Backend (Linux x86_64)

Target: Linux `x86_64` only, System V AMD64 ABI, Intel assembly syntax (`.intel_syntax noprefix`) during bootstrap. Keep `--backend=c` (`gcc -O2`) as `--release` and differential test oracle until native `--release` matches or beats it, then retire GCC.

- [x] **Milestone 0 — Layout Engine, Linkable Runtime & CLI Wiring** — add `--backend=c` / `--backend=native`, `--emit-ir`, and `--emit-asm` flags in `compiler/main.elph`; build `compiler/ir/layout.elph` (exact System V AMD64 `size`, `align`, field/variant offsets verified against `cc`); build a cached static runtime archive (`libelephant_rt.a`) from `runtime/elephant_rt.h` and the 8 `std/*_rt.h` shims with external linkage.
- [x] **Milestone 1 — Flat Basic-Block SSA IR & Vertical-Slice x86_64 Backend** — create `compiler/ir/` (block-parameter SSA + explicit `Alloca`/`Load`/`Store` stack slots, verifier, and `--emit-ir` printer) and `compiler/codegen_x64/` emitting Intel-syntax `.s` (assembled with `as`, linked with `ld`/`cc`) following System V AMD64 ABI (≤16-byte structs in regs, >16-byte owned structs/ADTs via hidden `sret`). Exit gate: `examples/hello.elph`, arithmetic/floats, `if`/`while`/`for`, structs/enums/`case`, recursion, `String`/`Vec`, and `std:io` match `--backend=c`.
- [x] **Milestone 2 — Full Language & Stdlib Parity** — lower `Map`, `Arena`, `Pool`/`Handle`, `Box`, `[T; N]`, structural `==`/`hash`/`clone`/`debug`, string interpolation, borrowed & owned closures (`Fn`), `spawn`/`Thread`/`Chan`/`Mutex`/`WaitGroup`/`thread.scope`, `defer`/drop flags/short-circuit drops, `embed_str` (`.rodata`), `test` runner, and C FFI (`extern fn`/`link`/`source`). Exit gate: 100% parity vs `--backend=c` across `tests/`, all 26 `std:*` packages, and all 12 `examples/`; flip dev/test default to `--backend=native` while keeping `--release` on `--backend=c`.
- [x] **Milestone 3 — Self-Hosted Native Bootstrap** — compile `compiler/main.elph` with `--backend=native` and verify fixed-point bootstrap (`stage1` native → `stage2` native produces byte-identical output).
- [x] **Milestone 4 — Direct ELF64 `.o`, SSA Optimizer & Register Allocator (Ditching GCC)** — direct x86_64 machine-code encoder + ELF64 `.o` writer (drop `as`, link with `ld`/`lld`); SSA optimization pipeline (`mem2reg`, SCCP, GVN/CSE, DCE, CFG cleanup, small-function inlining, BCE/overflow elision, LICM); linear-scan register allocator with live-range splitting, coalescing, and peephole pass; replace C runtime shims with direct Linux `x86_64` syscalls and direct `libc`/`libm`/`libpthread` linking; benchmark native `--release` vs `gcc -O2` and retire GCC.

## 2. Language Ergonomics

- [ ] **Local nested `fn` helpers / scoped `let`-bound closures** — allow local helper `fn` declarations (or non-escaping `let`-bound closures) inside function bodies without hoisting one-off helpers to top-level or forcing escaping `Fn(...)` move captures / `mut` calls.
- [ ] **User-defined interfaces** *(only if needed)* — static-dispatch `interface`/`impl` resolved at monomorphization; defer until inferred capabilities prove insufficient.

## 3. Runtime & Standard Library

- [ ] **Async I/O `Poller`** (`epoll` / `io_uring`) — event loop paired with OS worker threads, no `async`/`await` coloring.

## 4. Tooling

- [ ] **`elephant fmt`** — canonical formatter for `.elph`.
- [ ] **LSP server (`elephant lsp`)** — diagnostics, go-to-definition, hover types (Neovim `vim.lsp`).
- [ ] **Separate per-package compilation** — incremental `.o` caching per package.

## 5. Performance & Codegen

- [ ] **Native backend codegen & runtime optimization (further gains beyond `gcc -O2` parity)** — after Wave 12 (`./elephant` **`9,824,224` bytes**, **`-76,992 B` / `-0.78%`** vs Wave 11, **`-855,520 B` / `-8.0%`** since Wave 9; short forward/backward `rel8` jump relaxation with `x64_mark_fn_align`, direct-to-`sret` call `rslot` forwarding, in-place `add` over `lea`, and `x64_alu_mr`/`x64_alu_rm_sib`/`x64_alu_mr_sib` `cmp` memory folding), native benchmarks reached: `binary_trees 16` **`561.5 ± 4.8 ms`** (`0.82x` elephant-C `688.3 ms`, `el_fn_check_tree` `59 B`, `27.6` vs `29.5 KB`), `sieve 20M` **`56.9 ± 1.8 ms`** (`0.84x` GCC `67.4 ms`, `13.3` vs `16.2 KB`), `nbody 5M` **`212.8 ± 2.0 ms`** (`0.93x` GCC `227.7 ms`, `14.5` vs `16.1 KB`), `mandelbrot_mt 4000` **`186.1 ± 2.0 ms`** (`1.07x` GCC `174.2 ms`, inner loop `66 B`, `15.5` vs `16.4 KB`), and `./elephant check compiler/main.elph` **`1.933 ± 0.048 s`**. Remaining work: wider SIMD (`f32x4` / AVX2+FMA), `mandelbrot_mt` increment-first loop inversion (to eliminate one branch/iter vs GCC `-O2`), and replacing `runtime/elephant_rt.h` C helpers with pure Elephant / direct libc where worthwhile.
- [ ] **Multi-workload benchmark & asm audit** *(do before the other perf items)* — Elephant `--release` vs C (`gcc -O2`) and Go with `hyperfine` + `objdump`: integer/sorting/sieve loops, matrix multiply, `Map`/string processing, `Box` vs `Arena` vs `Pool` trees, float/math.
- [ ] **Emit C `restrict` on `mut` parameters** — the single-writer borrow checker makes this sound; enables load hoisting and vectorization.
- [ ] **Extended BCE & loop-induction overflow elimination** — `while i < n`, stencils (`i - 1` / `i + 1`), nested/2D indexing.
- [ ] **Redundant temporary copy elimination & `-fno-math-errno`** — audit emitted `T __t = val;` temporaries; evaluate `-fno-math-errno` (`std:math` now wraps `<math.h>`).

## 6. Compiler Speed

- [ ] **Skip `*_test.elph` during non-test builds** — skip parsing and checking `*_test.elph` files (including `std/*/*_test.elph`) during `build`/`check`/`run`; speeds up normal builds and avoids stage-0 bootstrap coupling when stdlib tests adopt new syntax.
- [ ] **Tune `-O2` shard concurrency & load balancing** — cap heavy shards near physical core count; balance by code size, not name hash.
- [ ] **Whole-binary cache for unchanged `run` / `test`** — hash sources, flags, compiler version; skip frontend and link on a hit.
- [ ] **`TypeId` interning & parallel frontend** *(later, for 50k–100k+ LoC)*.

## Deferred

Async `Poller`, user-defined interfaces, `elephant fmt`, LSP (not scheduled until the language spec and core semantics are nailed down).

## Evidence-gated

**Second-class borrow-carrying structs** — a struct holding a `StrView` / `Slice` / `&` that can be passed down but never returned, stored, or put in a container (transitive, no lifetimes). Not scheduled. Revisit only if the self-hosted compiler or a comparable large program shows repeated friction:
- cloning an input only to satisfy ownership (e.g. `run(clone(src))` on large inputs),
- threading the same `&src` through more than three call levels,
- returning index pairs where a view would be natural.

If these are rare, the owning-struct, per-call-borrow, `Handle`/`Arena`, and combinator patterns (SPEC §10) stay the answer and the language is unchanged.
