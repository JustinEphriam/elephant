# Elephant (`.elph`) Language Specification — v0.1

Elephant is a statically typed, compiled systems/application language combining **Gleam-style syntax and algebraic data types** with **zero-GC single-owner memory safety and implicit RAII `drop`**—without Rust's lifetime annotations (`'a`).

Elephant compiles to standard C11 (and via the native SSA backend) into standalone binaries. Detailed examples, edge-case matrices, and provenance rules live in [SPEC_APPENDIX.md](SPEC_APPENDIX.md); built-ins and `std:*` APIs live in [STDLIB.md](STDLIB.md).

---

## Mental Model

Four rules explain the whole language. Every feature follows from them.

1. **One owner, automatic drop.** Every value has exactly one owner and is dropped when that owner leaves scope. `Copy` types (numbers, `Bool`, `Nil`, `Handle`, `Arena*` handles, and ADTs made only of `Copy` fields) duplicate instead of moving; everything else moves. There is no GC and no reference counting except in `Chan` and `WaitGroup`.
2. **Borrows are second-class.** `&x`, `mut x`, `StrView`, `Slice(a)`, and scoped `fn` closures pass down into calls and blocks, can never be stored in structs/containers/tuples/`Option`/`Result`/`const`, and `&x`/`mut x`/closures can never be returned. Named functions may return bare `StrView` or `Slice(a)` derived from static literals or `&`/`mut`/view parameters without `'a` lifetimes; callers freeze the union of borrowed/view arguments.
3. **Long-lived links are owned data or `Copy` handles.** Trees use `Box`; graphs and parent links use `Pool`/`Handle`; bulk-lifetime data uses `Arena`/`ArenaRef`. Handles are generation-checked so stale handles fail cleanly instead of dangling.
4. **Everything else is compile-time.** Generics are monomorphized; `==`, `Ord` (`<`, `vec.sort`), `Map` hashing, `debug`, and at-most-once closure usage are inferred structurally without annotations. Exhaustiveness, ownership, and constants are checked before any code is emitted.

Consequences to keep in mind:

- Explicit modes (`&`, `mut`) document intent at every call and definition; mechanical facts (`==`, `Ord`, hashing, `once` closures) are inferred automatically.
- **There is no unary `*` dereference operator.** `&T` auto-copies for `Copy` types and auto-derefs for `.field` and `case`.
- **Error propagation uses postfix `?`** on `Result(ok, err)` and `Option(a)` to return `Err(e)` / `None` after dropping active temps and live locals.
- **Trailing expressions in `Nil`-typed positions** (block tails, loop bodies, `Nil` `case` arms) must evaluate to `Nil` or diverge; write `let _ = expr` to discard a value.
- Reading a Move field by value is rejected (no partial moves): borrow it, clone it, or destructure the whole value.
- Containers offer `get` (for `Copy` elements) and `get_clone` (for any element), keeping heap allocations explicit.
- If a design needs a reference stored in a struct, use an index, `Handle`, or `Arena` handle—never lifetimes.

---

## 1. Lexical Structure

- **Files & comments**: `.elph` extension; `//` starts a line comment.
- **Strings & raw strings**: `"..."` supports escapes (`\n`, `\t`, `\r`, `\\`, `\"`, `\{`, `\}`), `{{`/`}}`, and non-moving `{expr}` interpolation (including nested strings/interpolations); `r"..."` and `r#"..."#` are verbatim multi-line `String` literals.
- **Identifiers & keywords**: lowercase (`[a-z_][a-zA-Z0-9_]*`) for variables, functions, fields, modules, and type params; uppercase (`[A-Z][a-zA-Z0-9_]*`) for types and constructors. Keywords: `pub`, `fn`, `type`, `const`, `import`, `extern`, `let`, `mut`, `case`, `if`, `else`, `while`, `for`, `in`, `defer`, `break`, `continue`, `return`, `spawn`, `True`, `False`, `Nil`.
- **Operators & literals**: `+`, `-`, `*`, `/`, `%`; `<>` concat; `..<`/`..=` ranges; `|>` pipe; `==`, `!=`, `<`, `<=`, `>`, `>=`; `&&`, `||`, `!`; `&`, `mut`, `|`, `=`, `+=`, `-=`, `*=`, `/=`, `%=`; `?` propagation; `??` fallback; bitwise ops via `bit.*`. Numeric literals support `_`, `0x`/`0b`/`0o`, scientific floats, and suffixes (`i8`..`u64`, `f32`, `f64`); ASCII char literals (`'a'`, `'\n'`, `'\xFF'`) are integers (default `Int`, or `U8` by context).
- **No semicolons**: `;` is allowed only inside `[T; N]` / `[val; N]`. On a new line, `(` does not continue a call, `-` starts unary negation, and `|>` continues a pipeline.

---

## 2. Types

### 2.1 Primitives (`Copy`)
`Int`/`I64`, `I8`, `I16`, `I32`, `U8`/`Byte`, `U16`, `U32`, `U64`, `Float`/`F64`, `F32`, `Bool`, `Nil`, `Never` (bottom/diverging), `RawPtr` (`void*`), and `CStr` (`const char*`, string literals/constants coerce).

### 2.2 Built-in Owned Types (`Move`)
- `String`, `Vec(a)`, `Box(a)`, `Map(k, v)` (derived hashing/`==` over hashable keys), `Pool(a)` (yields `Copy` `Handle(a)`), `Arena` (yields `Copy` `ArenaRef`/`ArenaSlice`/`ArenaStr`/`ArenaMark`), `Mutex(a)`, `Thread(a)` (auto-joins on drop), `Chan(a)`, and `WaitGroup`.

### 2.3 Built-in & User ADTs
- Preloaded ADTs: `Option(a)` (`Some(a)` / `None`), `Result(ok, err)` (`Ok(ok)` / `Err(err)`), `DirEntry`, and `CmdOutput`.
- User ADTs (`pub type Name(a) { ... }`): direct unboxed recursive cycles are rejected; named fields enable `.field` access, labeled construction (`User(name: "Ada", age: 30)`, punned `User(name:, age:)`), and labeled/partial patterns (`User(name:, ..)`).

### 2.4 `Copy`, `Move`, & Inferred Capabilities
- `Copy` covers primitives, `Handle`/`Arena*` handles, `[T; N]` of `Copy`, and ADTs of all `Copy` fields; everything else (including unconstrained type parameters) is `Move`.
- Generic functions carry no `where` clauses: the compiler infers `Eq` (`==`), `Ord` (`<`/`<=`/`>`/`>=`, `vec.sort`), `Hash` (`Map` key), and `Clone` capabilities from function bodies and checks them at instantiations. (Exclusion matrices in [SPEC_APPENDIX.md](SPEC_APPENDIX.md#structural-traits-matrix).)

### 2.5 Records, Arrays, Tuples & Container Indexing
- `.field` reads copy `Copy` fields, reject by-value reads of Move fields, auto-deref through `Box(T)`, and allow assignment/mutation on `let mut` / `mut` places (dropping overwritten Move fields).
- Disjoint field borrows (`f(mut p.left, mut p.right)`) are allowed; overlapping borrows (`f(mut p.left, &p.left)`, `f(mut p, &p.left)`) are rejected.
- Fixed-size stack arrays `[e1, e2, ...]` / `[val; N]` hold inline elements (`Copy` when `T` is `Copy`).
- Anonymous tuples `(A, B)` (2–16 elements, no `()` or 1-tuples) support `.0`/`.1` access, disjoint borrows, `Box` auto-deref, structural traits, and destructuring in `let`/`case`/`for` (no views inside tuples).
- Direct indexing `v[i]`, `arr[i]`, `s[i]` (byte `Int`), `m[&k]`, `p[h]`, and `a[r]` is bounds/key/generation-checked and supports place mutation and borrowing on mutable containers.

---

## 3. Bindings, Ownership & Drop

- **`let`, `let mut`, `const`**: `const` evaluates at compile time (including `embed_str("path")` and `Copy` arrays); `let` binds immutably, `let mut` mutably; shadowing with `let` is allowed.
- **Module shadowing rejected**: a local variable or parameter may not shadow a built-in or imported module at a `mod.fn(...)` call site (rename the local).
- **Destructuring**: irrefutable patterns destructure directly in `let` and `for` (refutable patterns require `let ... else` or `case`).
- **Move & RAII drop**: assigning or passing a Move value moves ownership; live Move values drop automatically in reverse declaration order on scope exit, reassignment, `return`, `?`, `break`, or `continue` (with drop flags for conditional moves).
- **Explicit clone**: `clone(&x)` creates an independent owner (unless `x` contains `Thread` or `Arena`).

---

## 4. Second-Class Borrows (Zero `'a` Lifetimes)

- **Parameter modes**: `x: T` moves (or copies if `Copy`), `x: &T` borrows shared (pass `&x`), and `x: mut T` borrows exclusively (pass `mut x`).
- **Scoped aliases & auto-materialization**: `let v = &place` creates a read-only local alias and `let r = mut place` creates an exclusive mutable local alias, each freezing only `place`'s field path for the enclosing block; rvalues passed to `&T` materialize temporarily and drop after the call; `&Box(T)`/`mut Box(T)` auto-derefs.
- **Aliasing & two-phase borrows**: multiple `&x` borrows coexist, while `mut x` is exclusive. Arguments evaluate left to right and a `mut` borrow activates when the call/operation begins, allowing non-conflicting read-only `&`/`Copy` sub-expressions in the same argument list.
- **Scoped closures (`fn`)**: inline `fn(...) { ... }` and immutable `let f = fn(...) { ... }` capture outer locals by borrow on the stack with zero heap allocation and cannot escape, be bound `let mut`, or be captured by `spawn`.
- **Inferred at-most-once closures**: the compiler automatically infers when a callee's `fn(...)` parameter is called or forwarded at most once along every path (never in a loop or captured by a reusable `fn`), allowing callers to pass inline closures that move owned outer Move variables directly (no `once fn` keyword).
- **Escaping owned closures (`Fn`)**: `Fn(A) -> R` values (written `Fn(x: Int) -> Int { x + n }`) move/copy captures onto the heap (zero-alloc if capture-free), cannot capture borrows/views/`Thread`, are callable via `mut` (`let mut f = ...`), and support RAII drop and `clone(&f)`.
- **Lifetime-free view returns (`StrView`, `Slice(a)`)**: named functions may return bare `StrView` or `Slice(a)` derived from static literals, views, or `&`/`mut` parameters; callers reject temporary arguments and freeze the union of borrowed/view arguments. (Full provenance list in [SPEC_APPENDIX.md](SPEC_APPENDIX.md#view-return-provenance).)
- **One-sentence `String` → `StrView` rule**: any named owned `String` (local, parameter, field, or element) requires explicit `&` where a `StrView` is expected (calls, returns, block tails, annotated `let`); literals, `r"..."`, `embed_str`, `const` strings, temporaries, `StrView`, `&String`, and `mut String` (including through `Box`) convert automatically. The same coercion applies uniformly to `&Vec(T)`/`&[T; N]` → `Slice(T)` (including already-borrowed `&`/`mut` and `Box` auto-deref), and `if`/`case` propagate view types across branches/arms.
- **Operators & `Map` view keys**: `<>`, `==`/`!=`, `<`/`<=`/`>`/`>=`, and `"{expr}"` accept any mix of `String`/`&String`/`StrView`; `Map` lookups/removes accept `&K`, `StrView` for `String`, and `Slice(a)` for `Vec(a)` zero-allocation (`map.set`/`map.update` take owned keys).

---

## 5. Control Flow & Pattern Matching

- **`if` / `else`**: branches unify to a common type; `if` without `else` requires `Nil` (or `Never`). Mid-block statements discard results uniformly; trailing expressions in `Nil`-expected positions must be `Nil` or diverge (use `let _ = expr`).
- **`case`**: enforces exhaustiveness and rejects unreachable arms across nested ADTs, records (with field labels/`..`), strings, constants, ranges (`..<`/`..=`), and `|` or-patterns; bare assignments are valid `Nil` arms.
- **`case` modes & field-granular freezing**: `case x` consumes `x` (bare `_ ->` may move/reassign `x`); `case &x` binds `Copy` fields by value and Move fields as `&T`; `case mut x` binds payload variables as `mut` borrows. `case &place` and `case mut place` freeze only `place`'s field path (allowing disjoint sibling-field reads/mutations), and both `case &` and `case mut` arms that bind no variables release the freeze so they may mutate or reassign `place` directly.
- **Tuple scrutinee `case`**: a tuple in `case`/`let`/`while let` scrutinee position keeps each element's own `&`/`mut`/owned mode using call-argument aliasing rules without creating a tuple of references.
- **`let ... else` & `while let`**: `let pat = expr else { diverge }` binds irrefutably for the rest of the block; `while let pat = expr { ... }` loops while matching (dropping unmatched Move values).
- **`expr is pat`**: contextual infix `Bool` test that borrows `expr` without binding variables.
- **`while` & `for`**: `for i in start..<end` / `start..=end` iterate integers; `for pat in &xs` (shared), `for pat in mut xs` (exclusive in-place over `Vec`/`[T; N]`/`Pool`/`Map`, freezing only the iterated field path), and `for pat in xs` (consuming) accept irrefutable patterns and optional contextual `rev`. Any `for` loop may bind an immutable `Int` index with `for i, pat in ...` (e.g. `for i, (k, v) in &pairs`, `for _, x in &xs`): for `Vec`/`Slice`/`[T; N]`, `i` is the element index (`len - 1` down to `0` under `rev`); for `Pool`, `Map`, and ranges, `i` counts yielded live elements/iterations (`0, 1, 2, ...`). For `Map`, `for (k, v) in &m` / `mut m` / `m` yield `(k, v)` pairs (`k` stays read-only under `mut m` so keys cannot corrupt hash buckets; consuming `m` also accepts `for pair in m`). Outer Move variables moved in a loop must be definitely reassigned on every path before loop end/`continue`.
- **`return`, `?`, `??`, `defer`, `|>`**: `return` and postfix `?` are diverging (`Never`) expressions that drop active temps and live locals; `a ?? b` is a right-associative short-circuiting fallback for `Option` and `Result` (evaluating `b` only on `None`/`Err`, accepting diverging `b`, and binding tighter than `==`/`<`/`&&`/`||` but looser than `|>`/`<>`/`+`/`*`); `defer` runs in reverse declaration order (pinning referenced locals against moves and banning `return`/`?`); `a |> f(b)` desugars to `f(a, b)` and `a |> f` to `f(a)` (`|>` binds tighter than `??` and looser than `<>`/`+`/`*`, so `x |> f |> g ?? 0` and `x |> f == 5` work without parentheses; write `(opt ?? 0) |> f` to pipe a coalesced value).

---

## 6. Standard Built-ins & Standard Library

Built-ins (`clone`, `mem`, `vec`, `slice`, `arr`, `map`, `pool`, `arena`, `box`, `str`, `bit`, `int`, `u64`, `float`, `bool`, `option`, `result`, `spawn`/`thread`/`chan`/`mutex`/`wg`, `ffi`) and all `std:*` packages are documented in [STDLIB.md](STDLIB.md).

---

## 7. Compilation Model

Generics monomorphize; `Owned T` passes by value, `&T` as `const T*`, `mut T` as `T*`, `Box(T)` as `T*`, and multi-variant ADTs as tagged unions. Builds emit strict C11 (`--backend=c`) or native SSA (`x86_64`) in `--checked` (default: runtime overflow/div-zero/bounds checks), `--asan` (AddressSanitizer), or `--release` (statically proven check elision) modes.

---

## 8. Packages, Imports & C FFI

Every directory is a package sharing one namespace (`pub` exports across packages; imports are acyclic). Forms: `import "dir"`, `import alias "dir"`, `import "std:<pkg>"`. CLI commands: `check`, `build`, `run`, `test`, `fmt` (see [STDLIB.md](STDLIB.md) and [SPEC_APPENDIX.md](SPEC_APPENDIX.md#cli--ffi-details) for flags, cache env vars, and `extern` FFI syntax). Non-`std:*` `extern` declarations and `ffi.*` calls require `--allow-ffi`.

---

## 9. Built-in `test` Blocks

Top-level `test "name" { ... }` blocks (non-`pub`, body type `Nil`) share package-private visibility, run isolated via `fork()` under `elephant test`, and are skipped during `check`/`build`/`run`.

---

## 10. Keeping References Out of Structs

Use five idiomatic patterns instead of lifetimes: (1) owning struct + per-call `mut`/`&` borrow, (2) `Copy` cursor/index struct + borrowed input view, (3) internal iteration with scoped closures, (4) `Pool`/`Handle` or `Arena`/`ArenaRef`, and (5) consuming `for`/combinator pipelines. Examples in [SPEC_APPENDIX.md](SPEC_APPENDIX.md#worked-examples).
