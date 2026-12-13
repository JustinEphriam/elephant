# Elephant (`.elph`) Roadmap

Open work only; completed items are in [CHANGELOG.md](CHANGELOG.md). Goals: ergonomics, second-class borrows, runtime/stdlib, compiler performance, and tooling — all lifetime-free (`'a`), GC-free, and race-free.

Items within each section are in priority order.

## 1. Correctness & Soundness (do first)

- [ ] **Fix short-circuit `&&` / `||` move leak** — track conditional moves on the RHS with drop flags (matching `if` / `else`) so short-circuiting never leaks or skips drops on non-`Copy` values.
- [ ] **Fix `clone(&b)` on `Box(T)`** — skip `&Box(T)` → `&T` auto-deref when matching an unconstrained generic type parameter so `clone(&b)` clones the `Box(T)` (concrete `f(x: &T)` parameters still auto-deref).
- [ ] **Decide whether panics should run `defer`/drops** — SPEC §6.1 now documents the current behaviour (no unwinding; `defer` and drops are skipped on panic, exit status `1`).
- [ ] **Fix misleading diagnostic** — `if` without `else` producing a non-`Nil` value suggests "end the expression with `;`", but `;` is a syntax error in `.elph`.
- [ ] **Allow `Never` in type annotations** (e.g. `fn fail() -> Never`) — currently rejected as an unknown type.

## 2. Language Ergonomics

- [ ] **Scientific float literals** (`1e15`, `1.5e-3`) — lexer support for `[eE][+-]?[0-9]+`.
- [ ] **String literal patterns in `case`** (`"foo" ->`, `"a" | "b" ->`) — match `String` / `StrView` scrutinees (requires `_` for exhaustiveness).
- [ ] **Nested multi-variant exhaustiveness** — recognize `Variant(Some(v))` + `Variant(None)` as exhaustive without a `Variant(_)` wildcard.
- [ ] **Move scrutinee in a wildcard arm** — in an owned `case x { Special(a) -> ..., _ -> x }`, allow moving/returning `x` in a `_` arm that binds no fields.
- [ ] **Optional `&` on `==` / `!=` operands** (`&a == b`).
- [ ] **Better parser error hints** — targeted recovery for `++` → `<>`, trailing `;`, unescaped `{`/`}` in interpolation, `thread.scope(...)` parentheses.
- [ ] **Doc comments & `elephant doc`** — `///` comments, with inferred generic capabilities and ownership modes in signatures.
- [ ] **User-defined interfaces** *(only if needed)* — static-dispatch `interface`/`impl` resolved at monomorphization; defer until inferred capabilities prove insufficient.

## 3. Runtime & Standard Library

- [ ] **First-class C FFI (`extern fn`)** — bindings with C header includes and linker flags (`-lsqlite3`, `-lz`, ...).
- [ ] **Odin-style `std:*` packages** — `import "std:<pkg>"` (and optional `vendor:*`) resolved from `std/` next to the `elephant` binary or `$ELEPHANT_ROOT`; core types stay built-in. *(SPEC §8 still says `core:` — align to `std:`.)*
- [ ] **Async I/O `Poller`** (`epoll` / `io_uring`) — event loop paired with OS worker threads, no `async`/`await` coloring.

## 4. Tooling

- [ ] **`elephant fmt`** — canonical formatter for `.elph`.
- [ ] **LSP server (`elephant lsp`)** — diagnostics, go-to-definition, hover types (Neovim `vim.lsp`).
- [ ] **Separate per-package compilation** — incremental `.o` caching per package.

## 5. Performance & Codegen

- [ ] **Multi-workload benchmark & asm audit** *(do before the other perf items)* — Elephant `--release` vs C (`gcc -O2`) and Go with `hyperfine` + `objdump`: integer/sorting/sieve loops, matrix multiply, `Map`/string processing, `Box` vs `Arena` vs `Pool` trees, float/math.
- [ ] **Emit C `restrict` on `mut` parameters** — the single-writer borrow checker makes this sound; enables load hoisting and vectorization.
- [ ] **Mark `el_panic` `__attribute__((cold, noreturn))`** in `runtime/elephant_rt.h`.
- [ ] **Extended BCE & loop-induction overflow elimination** — `while i < n`, stencils (`i - 1` / `i + 1`), nested/2D indexing.
- [ ] **Redundant temporary copy elimination & `float.*` intrinsics** — audit emitted `T __t = val;` temporaries; add `<math.h>` intrinsics (`floor`, `ceil`, `sin`, `cos`, `pow`, ...); evaluate `-fno-math-errno`.

## 6. Compiler Speed

- [ ] **Tune `-O2` shard concurrency & load balancing** — cap heavy shards near physical core count; balance by code size, not name hash.
- [ ] **Swap hot `map.get_clone(&env.types, ...)` for `map.with`** — removes ~37.5k `TypeSig` clones in `typecheck`/`mono` (target frontend ~0.83 s → ~0.4–0.5 s).
- [ ] **Cut parser `ExprKind` / `Token` clones** — ~174k / ~106k clones in lookahead/Pratt parsing; borrow instead.
- [ ] **Whole-binary cache for unchanged `run` / `test`** — hash sources, flags, compiler version; skip frontend and link on a hit.
- [ ] **`TypeId` interning & parallel frontend** *(later, for 50k–100k+ LoC)*.

## 7. Native Backend (Next Session: plan only)

- [ ] **Plan a self-hosted native backend in `.elph`** to remove the `gcc`/`cc` dependency.
  - First decide the goal: build speed, zero external dependencies, or runtime speed — a backend matching `gcc -O2` is a very large effort.
  - Evaluate: flat basic-block SSA with block parameters (recommended; QBE / Cranelift style) vs. Sea of Nodes (alternative); x86_64 codegen; ELF/linker strategy; runtime ABI, syscalls and libc boundary; staged bring-up.
  - Keep C11 as the reference/bootstrap oracle until parity.

## Deferred

Async `Poller`, user-defined interfaces, `elephant fmt`, LSP (listed above; not scheduled).

## Evidence-gated

**Second-class borrow-carrying structs** — a struct holding a `StrView` / `Slice` / `&` that can be passed down but never returned, stored, or put in a container (transitive, no lifetimes). Not scheduled. Revisit only if the self-hosted compiler or a comparable large program shows repeated friction:
- cloning an input only to satisfy ownership (e.g. `run(clone(src))` on large inputs),
- threading the same `&src` through more than three call levels,
- returning index pairs where a view would be natural.

If these are rare, the owning-struct, per-call-borrow, `Handle`/`Arena`, and combinator patterns (SPEC §10) stay the answer and the language is unchanged.
