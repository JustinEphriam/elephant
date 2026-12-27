# Elephant Unification & Polish Tracker

Separate from [ROADMAP.md](ROADMAP.md) (which tracks new features, backend milestones, and perf work). This file tracks **mental-model consolidation** and **rough-edge fixes** from fresh-eyes language reviews.

## Guiding Principles

1. **Absorb, don't patch.** Every new ergonomic rule or feature should remove or generalize an existing special case, never add one. If a language rule names a specific built-in function, it is a patch, not a principle.
2. **Track surprise, not feature count.** Periodically have a fresh agent or reader write realistic programs from [SPEC.md](SPEC.md) alone and log every unexpected error or friction point.
3. **Keep the core spec tiny.** Every rule in [SPEC.md](SPEC.md) should follow from the four-rule mental model in one sentence; API reference lives in [STDLIB.md](STDLIB.md).

---

## Pass 1 — Mental-Model Consolidation

- [x] **Generalized `once fn(...)` closure parameters** — replaced the hardcoded 18-builtin `is_once_closure_builtin` whitelist with a contextual `once fn(...) -> ...` second-class closure parameter type usable by user functions and built-ins alike, with affine borrowcheck tracking, reusable-to-once subtyping, identical 16-byte ABI, and an idempotent caller-side `__called` flag for zero-leak uncalled capture drops (including early `?` exits in subsequent arguments).
- [x] **Uniform strict `Nil` tail rule** — removed the built-in-only silent `Bool` tail discard (`is_discardable_bool_*`). Mid-block expression statements still discard any result uniformly; `Nil`-expected block tails and `if`/`case` branches must evaluate to `Nil` or diverge for both built-in and user functions (`let _ = ...` to discard explicitly).
- [x] **One-sentence `String` → `StrView` rule** — removed the `str_lit_vars` special case (`let s = "hi"` passing without `&`). The rule is now strictly: *any named owned `String` (local, parameter, field, element) requires `&`; literals, temporaries, and already-borrowed `&String`/`mut String`/`StrView` convert automatically.*
- [x] **Removed unused `Copy` field reads after move** — repo-wide scan across ~90k LoC found 0 non-test uses of `Node(scrut, scrut.span)`. Removed `same_expr_copy_readable` from borrowcheck (keeping two-phase borrows and C11 left-to-right `Copy`-place arg materialization intact so `f(b.span, consume(b))` stays sound under C11).
- [x] **Generalized `Map` lookup key views** — extended `Map` lookups (`has`, `get`, `get_clone`, `remove`, `with`, `with_mut`, `m[k]`) from `String`-only (`StrView`) to all view-backed key types (`&K`, `StrView` for `String`, and `Slice(T)` for `Vec(T)`) zero-allocation across both C and native IR backends.
- [x] **Split [SPEC.md](SPEC.md) + [STDLIB.md](STDLIB.md)** — moved §6 (built-ins, runtime behavior, and `std:*`) into [STDLIB.md](STDLIB.md) and tightened [SPEC.md](SPEC.md) around the four-rule mental model (including restating two-phase borrows as a single left-to-right reservation principle).

---

## Pass 2 — Rough-Edge Fixes (Opus Review)

- [x] **Dedicated diagnostic for returning/storing `&T` or `mut T`** — intercepted `&` and `mut` in return-type, field, and generic-arg positions in `compiler/parser/parser.elph` instead of `"expected type name, found &"`, suggesting `StrView`, `Slice(T)`, an index, or `Handle`.
- [x] **`vec.sort(mut xs)` with inferred structural ordering** — derived structural `Ord` (`TF_ORD` / `CapOrd`) matching `Eq`/`Hash`/`Debug` so numbers, `Bool`, `String`, `StrView`, `Vec`, `Slice`, arrays, `Box`, tuples, and ADTs of orderable fields sort in-place without writing a `vec.sort_by` comparator closure (with NaN-last total order for `Float`/`F32`).
- [x] **Run borrowcheck on type-clean functions when other functions fail typecheck** — added partial typecheck entry points (`FeCheckPartial`) in `compiler/typecheck/checker.elph` and merged sorted borrow diagnostics for type-clean items in `compiler/main.elph` without writing cache `ok` files on error.
- [x] **Format finite whole floats with `.0` in `debug`/`echo`** — updated `el_debug_append_float` / `el_debug_float` / `el_debug_f32` in `runtime/elephant_rt.h` (and IR `emit_debug_expr`) to append `.0` for finite whole floats across `debug`/`echo`/interpolation `"{x}"` while leaving `float.to_string` and `str.push_float` as `%g`.
- [x] **Fix `mem.swap(mut w, mut w)` help text** — stopped suggesting `clone(...)` on `UkMut`/`UkMut` conflicts in `compiler/borrowcheck/exprs.elph`; now suggests avoiding overlapping `mut` borrows of the same variable.

---

## Pass 3 — Rough-Edge Fixes

- [x] **A1. Remove `;` statement separators from `SPEC.md`** — rewrote `birthday`, `grow`, and `make_counter` examples without `;` statement separators; verified `SPEC.md`, `STDLIB.md`, and `editors/`.
- [x] **A2. Ordering operators (`<`, `<=`, `>`, `>=`) on generic type parameters & structural `Ord` types** — inferred `CapOrd` from `<`/`<=`/`>`/`>=` on type parameters (matching `==` → `CapEq`), enabled structural ordering on tuples/ADTs/`Vec`/`Box`/etc. matching `vec.sort` across both C11 and native IR backends (while keeping IEEE-754 float comparisons on `Float`/`F32`), and allowed optional `&` on operands.
- [x] **A3. Selective `thread.scope` freeze** — froze only outer variables actually captured by `CapRef` inside a `spawn` (plus transitive `view_sources`) rather than freezing every outer variable in scope.
- [x] **A4. `&String` → `StrView` (and `&Vec`/`&[T; N]` → `Slice`) in expected positions** — applied the standard view coercion in expected return, block-tail, and annotated `let` positions (while preserving §4.5 return-view provenance checks) and updated the stale `EkBorrow` error message to list calls, `let` aliases, `case`, `for`, and view coercions.
- [x] **A5. Recoverable missing-`&` diagnostic** — recorded missing-`&` errors as recoverable in `typecheck/calls.elph` and treated the argument as if `&` had been written so borrowcheck still runs on the same function and reports use-after-move in one compile.
- [x] **A6. Rename `wg` shadow in `examples/workers.elph`** — renamed local/param `wg` to `group`.
- [x] **A7. Clarify `map.update` signature and docs (owner decision a)** — kept behavior unchanged, renamed parameter `default` → `initial` in `STDLIB.md`, and documented that `initial` is inserted as-is when absent without calling `f`.
