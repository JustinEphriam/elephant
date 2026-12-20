# Elephant (`.elph`) Roadmap

Open work only; completed items are in [CHANGELOG.md](CHANGELOG.md). Goals: ergonomics, second-class borrows, runtime/stdlib, compiler performance, and tooling — all lifetime-free (`'a`), GC-free, and race-free.

Items within each section are in priority order.

## 1. Self-Hosted Native Backend (Linux x86_64)

Target: Linux `x86_64` only, System V AMD64 ABI, Intel assembly syntax (`.intel_syntax noprefix`) during bootstrap. Keep `--backend=c` (`gcc -O2`) as `--release` and differential test oracle until native `--release` matches or beats it, then retire GCC.

- [x] **Milestone 0 — Layout Engine, Linkable Runtime & CLI Wiring** — add `--backend=c` / `--backend=native`, `--emit-ir`, and `--emit-asm` flags in `compiler/main.elph`; build `compiler/ir/layout.elph` (exact System V AMD64 `size`, `align`, field/variant offsets verified against `cc`); build a cached static runtime archive (`libelephant_rt.a`) from `runtime/elephant_rt.h` and the 8 `std/*_rt.h` shims with external linkage.
- [x] **Milestone 1 — Flat Basic-Block SSA IR & Vertical-Slice x86_64 Backend** — create `compiler/ir/` (block-parameter SSA + explicit `Alloca`/`Load`/`Store` stack slots, verifier, and `--emit-ir` printer) and `compiler/codegen_x64/` emitting Intel-syntax `.s` (assembled with `as`, linked with `ld`/`cc`) following System V AMD64 ABI (≤16-byte structs in regs, >16-byte owned structs/ADTs via hidden `sret`). Exit gate: `examples/hello.elph`, arithmetic/floats, `if`/`while`/`for`, structs/enums/`case`, recursion, `String`/`Vec`, and `std:io` match `--backend=c`.
- [x] **Milestone 2 — Full Language & Stdlib Parity** — lower `Map`, `Arena`, `Pool`/`Handle`, `Box`, `[T; N]`, structural `==`/`hash`/`clone`/`debug`, string interpolation, borrowed & owned closures (`Fn`), `spawn`/`Thread`/`Chan`/`Mutex`/`WaitGroup`/`thread.scope`, `defer`/drop flags/short-circuit drops, `embed_str` (`.rodata`), `test` runner, and C FFI (`extern fn`/`link`/`source`). Exit gate: 100% parity vs `--backend=c` across `tests/`, all 26 `std:*` packages, and all 12 `examples/`; flip dev/test default to `--backend=native` while keeping `--release` on `--backend=c`.
- [x] **Milestone 3 — Self-Hosted Native Bootstrap** — compile `compiler/main.elph` with `--backend=native` and verify fixed-point bootstrap (`stage1` native → `stage2` native produces byte-identical output).
- [x] **Milestone 4 — Direct ELF64 `.o`, SSA Optimizer & Register Allocator (Ditching GCC)** — direct x86_64 machine-code encoder + ELF64 `.o` writer (drop `as`, link with `ld`/`lld`); SSA optimization pipeline (`mem2reg`, SCCP, GVN/CSE, DCE, CFG cleanup, small-function inlining, BCE/overflow elision, LICM); linear-scan register allocator with live-range splitting, coalescing, and peephole pass; replace C runtime shims with direct Linux `x86_64` syscalls and direct `libc`/`libm`/`libpthread` linking; benchmark native `--release` vs `gcc -O2` and retire GCC.

## 2. Language Ergonomics

- [ ] **Borrowed tuple scrutinees on arbitrary expressions** — extend `case (&a, &b)` beyond place/var elements to support arbitrary expressions and reduce avoidable `clone(...)` calls when destructuring borrowed variants.
- [ ] **Sweep remaining `compiler/` fill loops to `vec.repeat`** — replace remaining manual `vec.with_capacity` + push-loop boilerplate across the rest of `compiler/` with `vec.repeat`.
- [ ] **Doc comments & `elephant doc`** — `///` comments, with inferred generic capabilities and ownership modes in signatures.
- [ ] **User-defined interfaces** *(only if needed)* — static-dispatch `interface`/`impl` resolved at monomorphization; defer until inferred capabilities prove insufficient.

## 3. Runtime & Standard Library

- [ ] **Collection & iterator helpers** — add common helpers on `Vec`/`Map`/`Slice` (e.g., `fill`, `any`/`all`/`find`, mapping/filtering helpers) to cut boilerplate in compiler passes and user code.
- [ ] **Async I/O `Poller`** (`epoll` / `io_uring`) — event loop paired with OS worker threads, no `async`/`await` coloring.

## 4. Tooling

- [ ] **`elephant fmt`** — canonical formatter for `.elph`.
- [ ] **LSP server (`elephant lsp`)** — diagnostics, go-to-definition, hover types (Neovim `vim.lsp`).
- [ ] **Separate per-package compilation** — incremental `.o` caching per package.

## 5. Performance & Codegen

- [ ] **Native backend codegen & runtime optimization (further gains beyond `gcc -O2` parity)** — after Wave 4 (`./elephant` `9.35 MB`, self-compile `6.96s`; `ttt` `10.0 KB` vs GCC `16.8 KB`, `nbody` `14.7 KB` vs GCC `21.2 KB`), native `--release` hits **`0.987x` geometric mean vs GCC `-O2`** across all 8 workloads (`0.977x` on the 7 standalone binaries, down from `1.505x` pre-Wave-1): `sieve 2M` `6.02 vs 7.01 ms` (`0.858x`), `ttt` `10.99 vs 11.91 ms` (`0.923x`), `map 80k` `4.85 vs 5.14 ms` (`0.942x`), `tree d=16` `4.80 vs 5.05 ms` (`0.950x`), `sort 200k` `15.74 vs 15.75 ms` (`0.999x`), `matmul 256` `9.59 vs 9.18 ms` (`1.045x`), `check compiler/main.elph` `1.224 vs 1.158 s` (`1.057x`), and `nbody 200k` `12.34 vs 10.75 ms` (`1.148x`). Remaining work: live-range splitting, register-pressure/XMM move cleanup in `nbody`, loop-induction BCE & overflow elision, replacing `std/*_rt.h` shims with direct Linux syscalls/`libc`, and silencing the latent GCC `-Werror=stringop-overflow=` false positive in `const_eval.elph:456`.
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

**Second-class borrow-carrying structs** — a struct holding a `StrView` / `Slice` / `&` that can be passed down but never returned, stored, or put in a container (transitive, no lifetimes). Not scheduled. Revisit only if the self-hosted compiler or a comparable large program shows repeated friction:
- cloning an input only to satisfy ownership (e.g. `run(clone(src))` on large inputs),
- threading the same `&src` through more than three call levels,
- returning index pairs where a view would be natural.

If these are rare, the owning-struct, per-call-borrow, `Handle`/`Arena`, and combinator patterns (SPEC §10) stay the answer and the language is unchanged.
