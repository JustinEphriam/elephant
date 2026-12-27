# Elephant (`.elph`) Roadmap

Open work only; completed items are in [CHANGELOG.md](CHANGELOG.md). Mental-model consolidation and fresh-eyes rough-edge fixes are tracked separately in [UNIFY.md](UNIFY.md).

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

- [ ] **In-place mutable `for` loops (`for x in mut xs` / `mut arr` / `mut pool`)** — disjoint `mut` element borrow matching `case mut` (including sibling-field borrows on `mut s.a`), eliminating indexed-loop ceremony and bounds checks.
- [ ] **Direct `Map` iteration (`for (k, v) in &m` / `mut m` / `m`)** — mirrors `for x in &pool` with `break`/`continue`/`return`/`?` support; `mut m` keeps `k` read-only (`&K`/`Copy`) and binds `v` as `mut V` so keys cannot corrupt hash buckets.
- [ ] **Scoped mutable local aliases (`let r = mut place`)** — mutable twin of `let v = &place` and `case mut`, freezing the root place for the enclosing block and forbidding temporaries, escaping, and overlapping `mut` aliases.
- [ ] **Lazy fallback operator (`??`)** — short-circuiting fallback for `Option` (and optionally `Result`, matching `?` and `result.unwrap_or`), avoiding eager evaluation/allocation on the happy path.
- [ ] **Uniform `&Vec(T)` / `&[T; N]` → `Slice(T)` & bidirectional `String`-literal coercion** — keep `&` explicit at every call site while eliminating `vec.as_slice(&...)` wrappers and `str.to_string("...")` in `Some("x")`, mixed `if`/`case` arms, and `vec.from(["a", owned])`.
- [ ] **`mem.take(mut x)` & `map.from([...])`** — `mem.take` for the 4 built-in emptyable types (`Option`, `Vec`, `String`, `Map`) replacing `mem.replace(mut x, ...)`, and `map.from([(k, v), ...])` mirroring `vec.from([...])`.
- [ ] **Indexed `for` loops (`for i, pat in &xs` / `mut xs` / `xs`)** — unparenthesized index + pattern form, preserving `(a, b)` unambiguously for tuple destructuring so `for i, (k, v) in &pairs` composes cleanly.
- [ ] **User-defined interfaces** *(only if needed)* — static-dispatch `interface`/`impl` resolved at monomorphization; defer until inferred capabilities prove insufficient.

## 3. Runtime & Standard Library

- [ ] **Async I/O `Poller`** (`epoll` / `io_uring`) — event loop paired with OS worker threads, no `async`/`await` coloring.

## 4. Tooling

- [ ] **LSP server (`elephant lsp`)** — diagnostics, go-to-definition, hover types (Neovim `vim.lsp`).

## 5. Performance & Codegen

- [ ] **Native backend codegen & runtime optimization (further gains beyond `gcc -O2` parity)** — after Wave 14 (see [CHANGELOG.md](CHANGELOG.md); `./elephant` `10,058,232` bytes, 9-workload `tools/benchlog` suite in [BENCHMARKS.md](BENCHMARKS.md)), `elephant-native` beats `gcc -O2` and Go on `matmul 512` (`20.0` vs `22.8` / `61.7 ms`, 4-wide AVX1), `nbody 5M` (`208.8` vs `231.0` / `232.0 ms`, `2.695B` instrs), and `sieve 20M` (`45.6` vs `51.5` / `53.8 ms`), and beats Go on `stencil 200k×500` (`48.0` vs `73.7 ms`), `mandelbrot_mt 4000` (`188.3` vs `190.5 ms`), and `float_math 2M/4M` (`99.1` vs `103.3 ms`). Remaining optional follow-ups: opt-in FMA / `float.fma`, `stencil` overlapping-load reuse + SIB folding across hoisted `a + 8`, `float_math` `math_loop` native-vs-C libm gap investigation, `mandelbrot_mt` increment-first loop inversion, and replacing `runtime/elephant_rt.h` C helpers (`Arena`/`Pool`/`Map`/string hashing) with pure Elephant / direct libc where worthwhile.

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
