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

- [ ] **Doc comments & `elephant doc`** — `///` comments, with inferred generic capabilities and ownership modes in signatures.
- [ ] **User-defined interfaces** *(only if needed)* — static-dispatch `interface`/`impl` resolved at monomorphization; defer until inferred capabilities prove insufficient.

## 3. Runtime & Standard Library

- [ ] **Async I/O `Poller`** (`epoll` / `io_uring`) — event loop paired with OS worker threads, no `async`/`await` coloring.

## 4. Tooling

- [ ] **`elephant fmt`** — canonical formatter for `.elph`.
- [ ] **LSP server (`elephant lsp`)** — diagnostics, go-to-definition, hover types (Neovim `vim.lsp`).
- [ ] **Separate per-package compilation** — incremental `.o` caching per package.

## 5. Performance & Codegen

- [ ] **Native backend codegen & runtime optimization (close remaining gap with `gcc -O2`)** — after Wave 2 (`./elephant` `9.20 MB`, self-compile `6.11s`; `--gc-sections` makes `ttt` `10.2 KB` vs GCC `16.8 KB` and `nbody` `14.5 KB` vs GCC `21.2 KB`), native `--release` beats or ties GCC `-O2` on `tree d=16` (`5.4` vs `6.0 ms`), `matmul 256` (`10.3` vs `10.4 ms`), and `sieve 2M` (`7.0` vs `7.0 ms`), and sits at `1.05x` on `check compiler/main.elph` (`1.214` vs `1.158 s`), `1.06x` on `map 80k` (`5.5` vs `5.2 ms`), `1.17x` on `nbody 200k` (`12.7` vs `10.9 ms`), `1.27x` on `ttt` (`15.5` vs `12.2 ms`), and `1.57x` on `sort 200k` (`sort.sort_ints`, `24.4` vs `15.5 ms`). Remaining work: live-range splitting, loop-induction BCE & overflow elision, replacing `std/*_rt.h` shims with direct Linux syscalls/`libc`, and devirtualizing/specializing `sort_ints` comparator calls.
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
