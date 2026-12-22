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

- [ ] **Bidirectional `StrView` coercion & irrefutable `for` patterns** *(immediate)* — propagate expected `StrView` types into `if`/`case` branch arms (so `let s: StrView = if cond { str.as_view(&a) } else { "fallback" }` works without extra annotations), and support irrefutable destructuring patterns in `for` loops (e.g. `for fs.DirEntry(name:, is_dir:) in entries`) matching `let` and function parameters.
- [ ] **Default-safe FFI gating (`--allow-ffi`)** *(immediate)* — reject `ffi.*` builtins and `extern` declarations (`extern fn`/`type`/`include`/`link`/`source`) in non-`std:*` user packages by default; require an explicit `--allow-ffi` CLI flag on `check`/`build`/`run`/`test` to opt in. Closes the raw-pointer safety bypass (`ffi.read`/`write`/`vec_mut_ptr`/`u64_to_ptr`) for user and LLM-authored code while keeping `std:*` trusted.
- [ ] **User-defined interfaces** *(only if needed)* — static-dispatch `interface`/`impl` resolved at monomorphization; defer until inferred capabilities prove insufficient.

## 3. Runtime & Standard Library

- [ ] **True zero-copy reusable-buffer file I/O (`std:fs` / `std:bytes`)** *(immediate)* — make `fs.read_file_into(p, mut buf)` read directly into `buf` without intermediate `Vec(U8)`/`String` copies (via `ffi.str_mut_ptr` + `ffi.str_set_len`), and/or add `fs.read_bytes_into(p, mut buf: Vec(U8))` paired with provenance-preserving `bytes.as_str_view` and `memchr`-backed `bytes.count_byte`/`find_byte`/`find_sub`.
- [ ] **Async I/O `Poller`** (`epoll` / `io_uring`) — event loop paired with OS worker threads, no `async`/`await` coloring.

## 4. Tooling

- [ ] **`elephant fmt`** — canonical formatter for `.elph`.
- [ ] **LSP server (`elephant lsp`)** — diagnostics, go-to-definition, hover types (Neovim `vim.lsp`).
- [ ] **Separate per-package compilation** — incremental `.o` caching per package.

## 5. Performance & Codegen

- [ ] **Native backend codegen & runtime optimization (further gains beyond `gcc -O2` parity)** — after Wave 6 (`./elephant` `9,901,152` bytes; `elph-rt-archive-v5` with **1 TU** `elephant_rt.c` after retiring all 5 remaining `std/*_rt.h` shims), `hyperfine` vs GCC `-O2` shows: `nbody 200k` `10.7 ± 0.7 vs 11.1 ± 0.8 ms` (**`+4.4%` native faster**, flipped from `-10.9%` / `13.8 ms` in Wave 5; zero `imul` in both `bb4` and `bb8`, fused `cmp`/`jl`, zero spills, SSE2 `f64x2` vectorization), `ttt` `10.7 ± 0.9 vs 12.1 ± 0.9 ms` (**`+13.0%` native faster**), `sieve` `2.6 ± 0.5 vs 2.2 ± 0.5 ms` (`-16.8%`, improved from `-23.5%`), `tree` `754.6 ± 128.0 vs 738.2 ± 138.8 µs` (`-2.2%`), and `check compiler/main.elph` `1.295 ± 0.009 s` (down **`-28.4%`** from `1.808 s`). Remaining work: wider SIMD (`f32x4` / AVX2), `sieve` inner-loop tightening, and replacing `runtime/elephant_rt.h` C helpers with pure Elephant / direct libc where worthwhile.
- [ ] **Multi-workload benchmark & asm audit** *(do before the other perf items)* — Elephant `--release` vs C (`gcc -O2`) and Go with `hyperfine` + `objdump`: integer/sorting/sieve loops, matrix multiply, `Map`/string processing, `Box` vs `Arena` vs `Pool` trees, float/math.
- [ ] **Emit C `restrict` on `mut` parameters** — the single-writer borrow checker makes this sound; enables load hoisting and vectorization.
- [ ] **Mark `el_panic` `__attribute__((cold, noreturn))`** in `runtime/elephant_rt.h`.
- [ ] **Extended BCE & loop-induction overflow elimination** — `while i < n`, stencils (`i - 1` / `i + 1`), nested/2D indexing.
- [ ] **Redundant temporary copy elimination & `-fno-math-errno`** — audit emitted `T __t = val;` temporaries; evaluate `-fno-math-errno` (`std:math` now wraps `<math.h>`).

## 6. Compiler Speed

- [ ] **Tune `-O2` shard concurrency & load balancing** — cap heavy shards near physical core count; balance by code size, not name hash.
- [ ] **Whole-binary cache for unchanged `run` / `test`** — hash sources, flags, compiler version; skip frontend and link on a hit.
- [ ] **`TypeId` interning & parallel frontend** *(later, for 50k–100k+ LoC)*.

## Deferred

Async `Poller`, user-defined interfaces, `elephant fmt`, LSP (not scheduled until the language spec and core semantics are nailed down).

## Evidence-gated

**Lifetime-free `StrView` / `Slice(a)` function returns** *(needs research)* — evaluate allowing user functions to return bare second-class `StrView` / `Slice(a)` (still banned in structs, tuples, `Option`/`Result`, containers, `Fn`, `spawn`, and `const`) with zero `'a` annotations by verifying locally that returned views derive only from `&`/view parameters (or static literals) and conservatively attaching the union of all borrowed/view call-site arguments' provenances. Weigh first-shot LLM ergonomics against the slippery slope toward views inside ADTs (`Option(StrView)` / `Result(StrView, E)`).

**Second-class borrow-carrying structs** — a struct holding a `StrView` / `Slice` / `&` that can be passed down but never returned, stored, or put in a container (transitive, no lifetimes). Not scheduled. Revisit only if the self-hosted compiler or a comparable large program shows repeated friction:
- cloning an input only to satisfy ownership (e.g. `run(clone(src))` on large inputs),
- threading the same `&src` through more than three call levels,
- returning index pairs where a view would be natural.

If these are rare, the owning-struct, per-call-borrow, `Handle`/`Arena`, and combinator patterns (SPEC §10) stay the answer and the language is unchanged.
