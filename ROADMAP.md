# Elephant (`.elph`) Roadmap

Planned improvements for language ergonomics, second-class borrow capabilities, runtime/stdlib, compiler performance, and tooling—all while keeping Elephant lifetime-free (`'a`), GC-free, and race-free.

## Next Up (ordered; one at a time)

1. [x] **Inferred capability constraints for generics** — closes the `check` passes / `run` fails gap (details in section 1).
2. [x] **String ordering and splitting** — `str.cmp`, `<`/`>` on strings, `str.split`, `str.lines`, `str.trim`; needed by the self-hosted lexer/parser.
3. [x] **Iterator-style combinators over closures** — `vec.each/map/filter/fold/any/all/find/find_index`, `str.each_split/each_line`, and `Option`/`Result` combinators; the main answer to "no references in structs" (details in section 1).
4. [x] **Pattern guide: keep references out of structs** — document owning structs, cursor structs, internal iteration, owned iterators, and `Handle`/`Arena` fields in SPEC (details in section 1).
5. [x] **`map.update` and string literal bindings as views** — removes double hashing and the `&text` papercut.
6. [x] **Better compiler diagnostics** — move/borrow note chains, fix suggestions, inferred types in "cannot infer" errors, multi-hop capability notes, and typo suggestions.
7. [x] **Escaping (owned) closures** — first-class `Fn(a) -> b` Move values owning heap environments (zero-alloc when capture-free), clonable unless capturing `Thread`/`Arena`.

Follow-ups from previous session (completed):
- [x] **String literals inside `{...}` interpolation** — `"{f("x")}"` and `"{f(\"x\")}"` both lex and parse cleanly (with nested interpolations supported).
- [x] **Reverse byte/substring search** — `str.rfind_byte` / `str.rfind_sub` (used in `examples/ckw/walker.elph` `is_c_file`).
- [x] **Zero-allocation `split` / `lines` iteration** — `str.each_split` and `str.each_line` pass zero-copy `StrView` parts to a closure.
- [x] **Discardable `Bool` calls as `case` arm / `if`-`else` branch bodies** — discardable `Bool` built-in results are coerced to `Nil` when paired with `Nil`/diverging arms/branches or inside `Nil`-expected blocks.
- [x] **`&` required for `String` bindings passed to `StrView` params** — immutable string literal bindings (`let a = "x"`) coerce directly to `StrView` without `&`, and `let v: StrView = "x"` is supported.
- [x] **Simplify `examples/calc.elph`** — replaced `mem.replace(mut lhs, Num(0))` in `parse_product` / `parse_sum` with move-then-reassign (`lhs = Bin(op, box.new(lhs), box.new(rhs))`).
- [x] **Borrow-checker diagnostics for loop moves** — "moved inside a loop but not reassigned" errors now include a second note naming the `if` / `else` / `case` path that skips reassignment.

## Self-Hosting Stages (`compiler/` in `.elph`)

Ordered milestones to build a 100% standalone self-hosted Elephant compiler in Odin-style `.elph` packages:

- [x] **Stage 0: Compile-time `embed_str` in the Rust compiler** — `embed_str("relative/path")` built-in resolving relative to the `.elph` source file, emitting static `unsigned char[]` C11 data (avoiding C11 string-literal limits), supporting `const` and `StrView` coercion, documented in `SPEC.md` with ASan tests.
- [x] **Stage 1: Front-end (`span`, `ast`, `lexer`, `parser`, `package`)** — tokenizer, AST, recursive-descent + Pratt parser, and Odin-style multi-file package loader; parses every file in `examples/` and `compiler/`.
- [x] **Stage 2: Type system & typechecker (`types`, `typecheck`)** — unification inference, generics + inferred capabilities, destructuring, labeled/default args, view coercions, exhaustiveness, const eval, and `embed_str`; matches Rust `check` on valid and negative test cases.
- [x] **Stage 3: Borrow checker & monomorphizer (`borrowcheck`, `mono`)** — ownership/move states, aliasing, frozen `case &x`, view provenance, loop definite-reassignment, drop flags/schedules, and reachable monomorphization.
- [x] **Stage 4: C11 codegen & CLI (`codegen_c`, `main`)** — embeds `runtime/elephant_rt.h` via `embed_str`, emits strict ISO C11, and wires `check`, `build`, `run`, `test`, `--checked`/`--release`, and `--asan`.
- [x] **Stage 5: 3-stage fixed-point bootstrap** — `stage0` (Rust) compiles `compiler/` → `stage1`, `stage1` compiles `compiler/` → `stage2`, `stage2` compiles `compiler/` → `stage3`; `stage2` and `stage3` produce byte-for-byte identical C and pass the full integration/ASan suite.

### Post-Bootstrap Ergonomics (after Stage 5)

- [x] **`Box(T)` auto-deref on field access (`b.field`)** — allow field reads and writes through `Box(T)` to auto-deref without helper wrappers.
- [x] **Scoped local `&` aliases (`let v = &vec[i]`, `let v = &m[&k]`)** — reuse existing view-freezing rules (`view_freeze_spans` + non-escaping block check) to allow short local `&` bindings without `'a` lifetimes, eliminating repeated indexing and most `map.get_clone` calls.
- [x] **Zero-copy map access combinators (`map.with` / `map.with_mut`)** — scoped closure helpers mirroring `mutex.with` for borrowing or mutating map entries in place without `Option(&T)`.
- [x] **In-place mutable pattern matching (`case mut x`)** — mirror `case &x` by freezing `mut x` for the arm and binding payload fields as disjoint `mut` borrows.

### Compiler Polish & Agent Ergonomics

- [ ] **Fix short-circuit `&&` / `||` move leak** — track conditional moves on the RHS of `&&` / `||` with drop flags (matching `if` / `else`) so short-circuiting never leaks or skips drops on non-`Copy` values.
- [ ] **Scientific float literals (`1e15`, `1.5e-3`)** — parse `[eE][+-]?[0-9]+` exponent suffixes in the lexer.
- [ ] **String literal patterns in `case` (`"foo" -> ...`, `"a" | "b" -> ...`)** — support matching `String` / `StrView` scrutinees against string literal patterns (requiring `_` for exhaustiveness).
- [ ] **Nested multi-variant exhaustiveness (`Variant(Some(v))` + `Variant(None)`)** — recognize exhaustive inner ADT/`Option` coverage without forcing a `Variant(_)` wildcard.
- [ ] **Allow moving scrutinee variable in wildcard `_ ->` arm** — in an owned `case x { Special(a) -> ..., _ -> x }`, permit moving/returning `x` in a wildcard arm that binds no fields instead of listing every remaining leaf variant.
- [ ] **Allow optional `&` on `==` / `!=` operands (`&a == b`)** — accept explicit `&` borrows on equality operands alongside auto-borrowing.
- [ ] **Fix `clone(&b)` on `Box(T)`** — skip `&Box(T)` → `&T` auto-deref when matching an unconstrained generic type parameter so `clone(&b)` clones `Box(T)` instead of `T` (while concrete `f(x: &T)` parameters still auto-deref).
- [ ] **Better parser error hints** — emit targeted recovery hints for common cross-language slips (`++` → `<>`, trailing `;`, unescaped `{`/`}` in string interpolation, `thread.scope(...)` parentheses).

### Performance & Codegen Optimization

- [ ] **Multi-workload benchmark & asm audit** — compare Elephant `--release` vs C (`gcc -O2`) and Go with `hyperfine` and `objdump` across tight integer/sorting/sieve loops, matrix multiply/dot product, `Map`/string processing, `Box` vs `Arena` vs `Pool` ADT/tree workloads, and float/math workloads to find codegen bottlenecks.
- [ ] **Emit C `restrict` on `mut` parameters** — leverage Elephant's single-writer borrow checker to annotate `mut` pointer parameters with `restrict`, enabling stronger load hoisting and auto-vectorization in GCC/Clang.
- [ ] **Cold/noreturn panic annotations** — mark `el_panic` with `__attribute__((cold, noreturn))` in `runtime/elephant_rt.h` so bounds/overflow panic stubs stay out of hot instruction cache lines.
- [ ] **Extended BCE & loop-induction overflow elimination** — extend `--release` range/bounds analysis to `while i < n`, stencil loops (`for i in 1..<(n - 1)` accessing `i - 1`/`i + 1`), nested/2D indexing, and loop-induction arithmetic (`i + 1`, `i - 1`).
- [ ] **Redundant temporary copy elimination & `float.*` math intrinsics** — audit emitted C temporaries (`T __t = val;`) that hinder SROA/register allocation, and add hardware-backed `<math.h>` intrinsics (`float.abs`, `floor`, `ceil`, `sin`, `cos`, `pow`, etc.) plus evaluate `-fno-math-errno`.

### Compiler Speed & Build Performance

- [x] **Parallel C sharding & content-hashed `.o` caching** — split `>= 16`-fn builds across CPU shards compiled in parallel via `thread.scope` + `spawn` with 128-bit content-hashed `.o` reuse (`ELEPHANT_CACHE_DIR`), dropping warm self-compile from ~60s to ~0.77s (`3ab53e9` also cut `check` from ~5.7s to ~1.15s).
- [x] **Slim `el_decls.h` for sharded C builds** — moved heavy monomorphized helpers (`drop`, `clone`, `eq`, `hash`, `debug`, `Box`, `Map`, `Pool`, `Chan`, `Mutex`, `Thread`, `ArenaRef`/`ArenaSlice`, and heavy `Vec`/`Slice` methods) out of `el_decls.h` into parallel `.c` helper shards while keeping hot accessors (`Vec_new/len/capacity/is_empty/ptr_*`, `Array_ptr_*`, `Slice_*`, `Pool_is_live/len/is_empty/ptr_*`) `static inline`: `el_decls.h` shrank from ~2.7 MB to 779 KB, `./elephant` shrank from 18 MB to 4.6 MB, `./elephant check` dropped from 1.15 s to 0.57 s (~2× faster), `--emit-c` dropped to 0.72 s, warm `--release` is 0.81 s, and cold dev (`-O0`) self-compile is 4.47 s (cold `--release` stayed ~15–19 s because external-linkage helper shards now compile uncalled helpers under `-O2` and 16 GCC processes contend on 8 physical cores).
- [x] **Prune uncalled monomorphized helpers (`compiler/codegen_c/needed.elph`)** — AST reachability + transitive closure omits uncalled `_debug*`, `_eq`, `_hash`, `_clone`, trivial `_drop`, and unused `Vec_*`/`Map_*` methods: helper shards shrank from 1.72 MB to 405 KB, `el_decls.h` shrank to 509 KB, `./elephant` shrank to 3.6 MB, cold `--release` dropped from 18.93 s (`3m33s` CPU) to **8.64 s** (`1m20s` CPU, 2.2× faster), cold dev (`-O0`) dropped from 4.47 s to **1.94 s** (2.3× faster), warm `--release` is **0.76 s**, `./elephant check` is **0.52 s**, and `--emit-c` is **0.69 s**.
- [ ] **Tune `-O2` shard concurrency & load balancing** — cap heavy `-O2` shard concurrency near physical core count and balance shards by code size rather than name hash to avoid SMT L3 thrashing and straggler shards.
- [ ] **Swap remaining hot `map.get_clone(&env.types, ...)` calls to `map.with`** — eliminate the remaining ~37.5k `TypeSig` clones/drops and libc `malloc`/`free` churn across `typecheck` and `mono` without a full `TypeId` rewrite (target: cut frontend from ~0.83 s toward ~0.4–0.5 s).
- [ ] **Cut parser `ExprKind` / `Token` clones** — avoid unnecessary `ExprKind_clone` (~174k) and `Token_clone` (~106k) in lookahead/Pratt parsing by borrowing.
- [ ] **Whole-binary cache for unchanged `run` / `test`** — hash loaded source units, flags, and compiler version so unchanged re-runs (e.g., `elephant test --filter ...`) skip frontend and linking completely.
- [ ] **Type interning (`TypeId`) & parallel frontend (later, for 50k–100k+ LoC)** — intern `Type` into integer `TypeId`s to remove ~2.2M `Type_clone`/`Type_drop` calls, and parallelize per-file lex/parse/check when single-threaded frontend time becomes noticeable.

### Next Session: Native Backend (Divorce `cc`/`gcc`)

- [ ] **Plan native backend architecture (Next Session)** — design a self-hosted native backend in `.elph` to remove the external `gcc`/`cc` dependency (evaluate Flat Basic-Block SSA IR + x86_64 codegen + ELF/linker strategy, runtime ABI/syscalls/libc boundary, and staged bring-up milestones while keeping C11 as a reference/bootstrap oracle until parity).

Deferred: async `Poller`, user-defined interfaces, `elephant fmt`, LSP.

Evidence-gated: **second-class borrow-carrying structs** (a struct holding a `StrView`/`Slice`/`&` that can be passed down but never returned, stored, or put in a container; transitive, no lifetimes). Not scheduled. Revisit only after the self-hosted compiler (or a comparable large program) shows repeated friction from the existing patterns:
- cloning an input only to satisfy ownership (for example `run(clone(src))` on large inputs),
- threading the same `&src` through more than three call levels,
- returning index pairs where a view would be natural.
If these are rare, the owning-struct, per-call-borrow, `Handle`/`Arena`, and combinator patterns stay the answer and the language is unchanged.

## 1. Language Ergonomics & Second-Class Borrows (High Priority)

- [x] **`if` / `else` expressions**
  - Replace verbose `case cond { True -> ... False -> Nil }` boilerplate with `if cond { ... } else { ... }` (and `if cond { ... }` evaluating to `Nil` when `else` is omitted).
- [x] **`for` loops (borrowed, owned, and ranges)**
  - `for item in &vec` / `for entry in &entries`: zero-copy read-only iteration that freezes the container for the loop body (matching `case &x` rules).
  - `for item in vec`: consuming iteration moving elements out cleanly.
  - `for i in 0..<n` / `for i in 'a'..='z'`: Odin-style exclusive (`..<`) and inclusive (`..=`) indexed iteration (and range patterns in `case`) without manual `i = i + 1` hazards around `continue`.
- [x] **Diverging control flow as expressions (`break`, `continue`, `return`)**
  - Allow `None -> break`, `None -> continue`, and `Err(e) -> return Err(e)` directly as `case` arm bodies without wrapping in `{ ... }`.
  - Add a `!` / `Never` diverging type so diverging expressions unify with any branch type.
- [x] **Error propagation (`?` or `try`)**
  - Concise propagation for `Result(ok, err)` and `Option(a)` to avoid nested `case` pyramids.
- [x] **Direct indexing, container place borrows & fixed-size stack arrays**
  - Indexed reads/writes (`v[i]`, `s[i]`) and fixed-size arrays (`[T; N]`) to eliminate helper wrappers (`vec_get_int`, `byte_at_or`) in hot loops and compiler code.
  - Container place borrows (`&v[i]`, `mut v[i]`, `case &m[&k]`) checked under the same freezing and aliasing rules as record fields, eliminating most `vec.get_clone` / `map.get_clone` calls.
- [x] **Borrow-only second-class views (`StrView`, `Slice(a)`)**
  - Second-class contiguous views (`ptr + len`) usable strictly as function parameters (never stored in structs or returned), enabling zero-copy lexing/parsing down call chains with zero `'a` lifetimes.
- [x] **Ownership movement helpers (`mem.swap`, `mem.replace`)**
  - `mem.swap(mut a, mut b)` and `mem.replace(mut place, new_val) -> old_val` to swap/extract owned Move values out of `mut` bindings or struct fields without cloning.
- [x] **Second-class (non-escaping) closures**
  - Inline anonymous functions (`fn(a, b) { ... }`) permitted as function-call arguments only (e.g., `vec.sort_by(mut v, fn(a, b) { ... })`), able to borrow `&` / `mut` outer locals with zero heap allocation and zero lifetimes.
- [x] **Compiler-derived structural `==` / `!=` and `Map` hashing**
  - Automatic monomorphized structural equality (`==`, `!=`) and `Map` key hashing for user-defined structs, ADTs, and arrays (no Rust-style traits, `impl` blocks, or `#[derive]`; custom ordering continues to use second-class closures like `vec.sort_by`).
- [x] **Nested irrefutable single-variant patterns in exhaustiveness checks**
  - Treat `Some(DirEntry(name, is_dir))` as covering `Some(_)` when the inner constructor has a single variant, eliminating two-level `case` unwrapping.
- [x] **Sized numeric types & bitwise operations**
  - Keep `Int` (`int64_t`) and `Float` (`double`) as everyday defaults, and add `I8`, `I16`, `I32`, `I64`, `U8` (`Byte`), `U16`, `U32`, `U64`, `F32`, and `F64` (plus explicit numeric conversions and pipe-friendly `bit.*` operations).
- [x] **Revisit bitwise syntax with `bit.*` (`bit.and`, `bit.or`, `bit.xor`, `bit.not`, `bit.shl`, `bit.shr`)**
  - Replaced symbolic bitwise operators (`&`, `|`, `^`, `~`, `<<`, `>>`, and compound assignments) with pipe-friendly `bit.*` built-ins (`x |> bit.and(0xFF) |> bit.shl(8)`) to eliminate overloading with `&` borrows and `|` or-patterns/pipes (`|>`).
- [x] **Top-level compile-time `const` declarations**
  - `pub const KEYWORD_COUNT = 51` so named constants work without zero-arg wrapper functions or mutable globals.
- [x] **Named record construction & partial field patterns**
  - Support labeled construction (`User(name: "Ada", age: 30)`) and partial matching (`User(name:, ..)`) to prevent field-order bugs when multiple fields share a type.
- [x] **`defer` statements**
  - Scope-exit protocol cleanup (`defer wg.done(&w)`, `defer chan.close(&jobs)`) executing in reverse order before early returns, complementing RAII memory drops.
- [x] **Compiler-derived `debug(&x)` / `echo` & string interpolation**
  - Monomorphized structural pretty-printing (`debug(&x) -> String`) for any type, plus concise string interpolation (`"files={n}"`).
- [x] **Byte/character literals & `const`/or-patterns in `case`**
  - ASCII byte/char literals (`'a'`, `'/'`, `'\n'`, `'\\'`, `'\xFF'`) plus matching `const` names (`TOK_IDENT ->`) and `|` or-patterns (`'c' | 'h' ->`, `Ok(x) | Err(x) ->`) in `case` arms.
- [x] **`while let` and `let ... else` pattern bindings**
  - Concise loop/early-exit unwrapping for `Option`/`Result` (`while let Some(x) = chan.recv(ch) { ... }`, `let Some(p) = vec.pop(mut v) else { break }`).
- [x] **Record construction field punning**
  - Allow `Tables(token_kind:, ident_cont:, ...)` shorthand to mirror partial field patterns.
- [x] **Escaping (owned) closures**
  - Move-type `Fn(a) -> b` owning a heap-allocated environment, dropped via RAII. Captures are by move (`Copy` values copied); capturing `&`/`mut` params, `StrView`, `Slice`, or other second-class values is a compile error. Calling takes `mut` access (optional consume-on-call `FnOnce`). Clonable only if all captures are clonable. Reuse `spawn` capture logic. Inline non-escaping closures stay unchanged and zero-alloc. Enables callbacks, stored comparators, and dictionary-passing without lifetimes.
- [x] **Inferred capability constraints for generics (no `where` clauses)**
  - Generic bodies record the capabilities they need on type params (`Eq`, `Hash`, `Clone`, `Debug`) from `==`, `Map` keys, `clone`, etc., propagate them through generic calls (fixpoint for recursion), and check them at each call site in `record_call_checks`. Fixes `check` passing while `run` fails post-monomorphization (e.g. `Map` key `Float` inside a generic fn), and errors name the call site and reason (`Float is not hashable; required by keys, Map key at line 5`). Zero runtime cost; shown by hover/doc. Optional annotation only if a public API needs pinning.
- [x] **Keep references out of structs; ergonomic alternatives**
  - Deliberately no lifetimes. Documented in SPEC Section 10: owning structs + per-call borrows, cursor/handle structs (`lexer.next(&src, mut cur)`), internal iteration (`vec.each`), owned consuming iterators, and `Arena*`/`Handle` fields.
- [x] **Iterator-style combinators over closures**
  - `vec.each/map/filter/fold/any/all/find/find_index`, `str.each_split`, and `str.each_line` on `&Vec`/`Slice`/`StrView` using non-escaping closures; monomorphized and inlined as plain C loops (no allocation, no dynamic dispatch).
- [x] **`Option`/`Result` combinators**
  - `option.map/and_then/or_else/unwrap_or_else/ok_or/ok_or_else` and `result.map/map_err/and_then/unwrap_or_else`, monomorphized with one-shot move captures, complementing `?`.
- [ ] **User-defined interfaces (only if needed)**
  - Static-dispatch `interface`/`impl` resolved at monomorphization; dynamic dispatch via records of escaping closures. Defer until inferred capabilities prove insufficient.
- [x] **Better compiler diagnostics**
  - Track why a move/borrow/capability conflict arose (note chains like "moved here"), suggest fixes (`use clone(&x)`, `add mut`), and print inferred types for "cannot infer" errors.
- [x] **Shadowing-friendly rebinding & `let` destructuring**
  - `let Point(x:, y:) = p` and tuple/record destructuring in `let` and params, plus explicit shadowing rules, to cut field-access boilerplate (compiles to plain field reads).
- [x] **Labeled/default arguments**
  - `f(x, scale: 2)` with call-site labels and compile-time-filled defaults, resolved statically (no runtime cost).
- [x] **Compile-time overflow/bounds mode switch**
  - `--checked` (default for dev) vs `--release` that elides `v[i]` bounds and arithmetic overflow checks only where the compiler can prove safety; keeps safe-by-default with fast release builds.
- [ ] **Doc comments & `elephant doc`**
  - `///` comments emitted as docs, including inferred generic capabilities and ownership modes in signatures.
- [x] **Move-then-reassign in loops (definite-reassignment analysis)**
  - Allow `lhs = Bin(op, box.new(lhs), box.new(rhs))` inside `while`/`for` when the moved variable is definitely reassigned on every path before the end of the loop body (and before any `continue`/`break` that re-enters or observes it), instead of forcing `mem.replace` with a dummy value. Top priority: every left-associative parser loop hits this. Pure borrow-checker change with zero runtime cost.
- [x] **Assignment as a bare `case` arm**
  - Accept `Some(c) -> counts[&word] = c + 1` without wrapping in `{ ... }` (assignment arms evaluate to `Nil`).
- [x] **Discardable results for `Bool`-returning calls**
  - Allow an unused trailing `Bool` result (`chan.send`, `map.has`-style status returns) without `let _ =`, while keeping `Result`/`Option` must-use. Consider a per-builtin must-use marker.
- [x] **String ordering and splitting**
  - `str.cmp(a, b) -> Int`, `<`/`>` on `String`/`StrView` (lexicographic bytes) usable in `vec.sort_by`, plus `str.split`, `str.lines`, `str.trim` over `StrView` (second-class iteration without allocation where possible).
- [x] **`map.update` / entry-style API**
  - Single-lookup read-modify-write (`map.update(mut m, key, default, fn(v) { v + 1 })`) to replace the `map.get` then `map.set` double hash.
- [x] **String literal bindings usable as views**
  - Immutable `let text = "literal"` bindings coerce to `StrView` at call sites without `&text`, and `let v: StrView = "literal"` is supported directly.
- [x] **Ergonomic `spawn` captures**
  - Shorten the `clone` boilerplate for `Chan`/`WaitGroup` captured by `spawn { ... }` (e.g. `spawn clone(ch, wg) { ... }` or implicit shared-handle cloning), and allow `spawn f(args)` as sugar for `spawn { f(args) }`.

## 2. Runtime & Standard Library

- [x] **`str.*` / `view.*` API alignment & collection helpers**
  - Unified all read-only string operations under `str.*` on `StrView` with automatic `&String`/literal coercion, `Option(Int)` returns for `str.find_byte` / `str.find_sub`, `str.starts_with` / `str.ends_with`, `str.push` accepting `StrView`, `StrView`-aware `io.*` / `int.parse` / `float.parse`, `&Vec(a)`/`&[T; N]` coercion to `Slice(a)`, and `vec.with_capacity(n)`.
- [ ] **First-class C FFI (`extern fn`)**
  - `extern fn` bindings with C header includes and linker flags (`-lsqlite3`, `-lraylib`, `-lz`, etc.) to tap the C library ecosystem directly.
- [ ] **Odin-style `std:*` standard library packages**
  - Support `import "std:<pkg>"` collection imports (`std:io`, `std:json`, `std:net`, etc., plus optional `vendor:*`/custom collection roots) resolved from `std/` relative to the `elephant` binary or `$ELEPHANT_ROOT` so any project works from `PATH`. Keep core types/primitives built-in while compiling only the imported `std:*` `.elph` packages.

- [x] **Explicit `Arena` / bump allocator**
  - Unified bump, stack (`arena.mark` / `arena.rewind` / `arena.scope`), and fixed-budget (`arena.fixed` + `try_alloc*`) `Arena` allocator with `Copy` generation-checked `ArenaRef(a)`, `ArenaSlice(a)`, `ArenaStr`, and `ArenaMark` handles, `a[r]` place indexing, zero-copy `arena.str`/`arena.slice` views, automatic `Move` drops, and reusable container buffers (`vec.clear`/`reserve`/`capacity`, `str.clear`/`reserve`/`capacity`, `map.with_capacity`/`clear`).
- [x] **Generational `Pool(a)` / `SlotMap(a)`**
  - Typed `Copy` generational `Handle(a)` values backed by contiguous `Pool(a)` storage for graphs, parent-linked trees, caches, and entity systems without `Rc`/`Arc` or cycles.
- [x] **Owned `Mutex(a)`**
  - Single-owner-guarded `Mutex(a)` where locking is scoped and data cannot be accessed without holding the lock, complementing `Chan(a)` if shared mutable state is needed.
- [ ] **Explicit async I/O `Poller` (`epoll` / `io_uring`)**
  - Stdlib event-loop poller paired with OS worker threads for high-concurrency network servers without imposing an M:N goroutine runtime or `async`/`await` function coloring on every binary.

## 3. Compiler, Self-Hosting & Tooling

- [x] **Source-level debugging (`#line` directives)**
  - Emit C `#line <line> "<file>"` directives in generated C11 so `gdb`/`lldb` breakpoints, backtraces, and ASan diagnostics map straight back to `.elph` files and lines.
- [ ] **Separate per-package compilation (`.o` caching)**
  - Compile Odin-style packages incrementally to `.o` object files to keep large-codebase build times fast.
- [x] **Self-hosted Elephant compiler in `.elph`**
  - Rewrite lexer, parser, AST, typechecker, borrowchecker, monomorphizer, and C11 backend in `.elph` using Odin-style packages (tracked stage-by-stage under *Self-Hosting Stages* above).
- [ ] **Native backend (Promoted to Next Session — Flat Basic-Block SSA vs. Sea of Nodes)**
  - Replace reliance on an external C compiler (`cc`/`gcc`) with a direct native backend (instruction selection + register allocation for fast builds); tracked under *Next Session: Native Backend (Divorce `cc`/`gcc`)* above.
  - **Recommended: Flat Basic-Block SSA with block parameters** (QBE / Cranelift / V8 Turboshaft style) stored in flat `Vec` arrays—fast compilation, simple memory semantics, easy to inspect/debug, avoids complex global code motion scheduling, and fits single-owner self-hosting in `.elph` naturally.
  - **Alternative exploration: Sea of Nodes IR** (unified control/data dependency graph for peepholes and GVN)—worth exploring if deliberately building a Cliff Click / *Simple*-style graph compiler, trading away IR simplicity and adding scheduling/memory-edge complexity.
- [ ] **`elephant fmt` formatter**
  - Canonical formatting for `.elph` files (pairs naturally with zero-comment AGENTS rules and Neovim save hooks).
- [x] **Built-in `test` blocks (`elephant test [--asan]`)**
  - First-class `test "name" { ... }` blocks with `assert`/`assert_eq`/`assert_ne` runnable directly across packages (`--all`, `--filter`, and `--asan` leak/race verification).
- [ ] **LSP server (`elephant lsp`)**
  - Diagnostics, go-to-definition, and hover types wired directly into Neovim's `vim.lsp` config.
