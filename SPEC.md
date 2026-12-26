# Elephant (`.elph`) Language Specification — v0.1

Elephant is a statically typed, compiled systems/application language combining **Gleam-style syntax and algebraic data types** with **zero-GC single-owner memory safety and implicit RAII `drop`**—without Rust's lifetime annotations (`'a`).

Elephant compiles to standard C11 and links into standalone native binaries using `cc`/`clang`/`gcc`.

---

## Mental Model

Four rules explain the whole language. Every feature should follow from them.

1. **One owner, automatic drop.** Every value has exactly one owner. When the owner goes out of scope, the value is dropped. `Copy` types (numbers, `Bool`, `Handle`, `Arena*` handles, and ADTs made only of `Copy` fields) are duplicated instead of moved. Everything else moves. There is no GC and no reference counting except in the explicitly shared `Chan` and `WaitGroup`.
2. **Borrows are second-class.** `&x`, `mut x`, `StrView`, `Slice(a)` and inline/scoped `let`-bound closures may be passed down into calls. They can never be stored in a struct, container, tuple, `Option`/`Result`, or `const`, and `&x`/`mut x`/closures can never be returned. Named user functions may return bare `StrView` or `Slice(a)` derived from static literals or `&`/`mut`/view parameters without lifetime annotations; the call site freezes the union of borrowed/view arguments. This keeps the language lifetime-free.
3. **Long-lived links are owned data or `Copy` handles.** Anything that must outlive a call or form a graph uses `Box` (tree edges), `Pool`/`Handle` (graphs, parent links, entity systems), or `Arena`/`ArenaRef` (bulk-lifetime data). Handles are generation-checked, so a stale handle is detected rather than dangling.
4. **Everything else is compile-time.** Generics are monomorphized. `==`, `Map` hashing and `debug` are derived structurally. Constants, `case` exhaustiveness and ownership are all checked before any C is emitted. Nothing in the language needs a runtime type system, so generated C stays plain and fast.

Consequences to keep in mind:

- Explicit modes (`&`, `mut`) document intent at every call and definition. Mechanical facts, such as which types support `==` or hashing, are derived and not annotated.
- Reading a Move field by value is rejected because there are no partial moves. Borrow it, clone it, or destructure the whole value.
- Every container offers a pair of accessors: one for `Copy` elements (`get`) and one for any element (`get_clone`).
- If a design needs a reference stored inside a struct, use an index, a `Handle`, or an `Arena` handle instead. Do not add lifetimes.

## 1. Lexical Structure

- **File extension**: `.elph`
- **Comments**: Line comments begin with `//` and extend to the end of the line.
- **Raw string literals**: `r"..."` and `r#"..."#` (any number of `#`) take their contents verbatim: no escapes and no `{...}` interpolation, and they may span multiple lines. The literal ends at the first `"` followed by the same number of `#` as the opening delimiter (`r#"say "hi" \d+"#`). They are plain `String` literals (also usable inside `{...}` interpolations) and coerce to `StrView` like any other literal.
- **Strings & Interpolation**: String literals support escapes `\n`, `\t`, `\r`, `\\`, `\"`, `\{`, `\}` as well as `{{`/`}}` for literal braces. Unescaped `{expr}` interpolates values without moving variables (`"files={n}"` prints `String` directly and formats other types structurally). Interpolation expressions `{...}` may contain nested string literals (`"{f("x")}"` or `"{f(\"x\")}"`) and nested interpolations.
- **Identifiers**:
  - Lowercase identifiers (`[a-z_][a-zA-Z0-9_]*`): variables, function names, field labels, module prefixes, and generic type parameters.
  - Uppercase identifiers (`[A-Z][a-zA-Z0-9_]*`): concrete type names and data constructors.
- **Keywords**:
  `pub`, `fn`, `type`, `const`, `import`, `extern`, `let`, `mut`, `case`, `if`, `else`, `while`, `for`, `in`, `defer`, `break`, `continue`, `return`, `spawn`, `True`, `False`, `Nil`
- **Operators & Delimiters**:
  - Arithmetic: `+`, `-`, `*`, `/`, `%`
  - Bitwise (`bit` module): `bit.and(a, b)`, `bit.or(a, b)`, `bit.xor(a, b)`, `bit.not(a)`, `bit.shl(a, n)`, `bit.shr(a, n)`, `bit.wrapping_add(a, b)`, `bit.wrapping_sub(a, b)`, `bit.wrapping_mul(a, b)` (pipe-friendly with `|>`; `bit.shl` and `bit.shr` panic on negative or out-of-range shift counts; the `wrapping_*` forms never panic and wrap modulo the width of the integer type)
  - String concatenation: `<>`
  - Range: `..<` (exclusive), `..=` (inclusive)
  - Pipe: `|>`
  - Comparison: `==`, `!=`, `<`, `<=`, `>`, `>=`
    (`<`, `<=`, `>`, `>=` also order `String` and `StrView` operands, in any mix, lexicographically by bytes)
  - Logical: `&&`, `||`, `!`
  - Borrows / Assignment / Or-pattern: `&`, `mut`, `|`, `=`, `+=`, `-=`, `*=`, `/=`, `%=`
  - Numeric & byte literals: decimal (`123`, `1_000`), hex (`0xFF`), binary (`0b1010`), octal (`0o755`), scientific floats (`1e15`, `1.5e-3`, `1e-9f32`, `1_000e+2`), with optional suffixes (`i8`, `i16`, `i32`, `i64`, `u8`, `u16`, `u32`, `u64`, `f32`, `f64`), plus ASCII byte/character literals (`'a'`, `'\n'`, `'\t'`, `'\r'`, `'\0'`, `'\\'`, `'\''`, `'\"'`, `'\xFF'`). Unsuffixed literals infer from context and default to `Int` / `Float`. Byte/character literals are integers (default `Int`, or `U8` by context), not a separate character type: `"{'a'}"` prints `97`.
  - Error propagation: `?`
  - Punctuation: `(`, `)`, `{`, `}`, `[`, `]`, `,`, `:`, `;`, `.`, `->` (`;` appears only inside `[T; N]` and `[val; N]`; a statement-terminating `;` is a syntax error)
- **Newline Rules (No Semicolons)**:
  Statements do not require semicolons. To avoid ambiguity across lines:
  - A `(` on a new line does **not** continue the previous expression as a function call.
  - A `-` on a new line starts a unary negation rather than binary subtraction.
  - A `|>` on a new line **does** continue the previous expression as a multi-line pipeline.

---

## 2. Types

### 2.1 Primitive Types
| Type | C11 Representation | Semantics |
|---|---|---|
| `Int` / `I64` | `int64_t` | `Copy` |
| `I8`, `I16`, `I32` | `int8_t`, `int16_t`, `int32_t` | `Copy` |
| `U8` / `Byte`, `U16`, `U32`, `U64` | `uint8_t`, `uint16_t`, `uint32_t`, `uint64_t` | `Copy` |
| `Float` / `F64` | `double` | `Copy` |
| `F32` | `float` | `Copy` |
| `Bool` | `bool` (`True` / `False`) | `Copy` |
| `Nil` | `ElNil` (`Nil`) | `Copy` |
| `Never` | `ElNil` | `Copy` (bottom / diverging type) |
| `RawPtr` | `ElRawPtr` (`void*`) | `Copy` (nullable C pointer; `==`, `!=`, `Map` hash, `debug`) |
| `CStr` | `ElCStr` (`const char*`) | `Copy` (NUL-terminated C string pointer; string literals/constants coerce to `CStr`) |

### 2.2 Built-in Owned Types (Move)
- `String`: heap-allocated UTF-8/byte buffer with length & capacity. See §4.6 for `String` vs `StrView` coercion and borrowing rules.
- `Vec(a)`: growable owned dynamic array of `a`.
- `Box(a)`: single-owner heap allocation holding `a` (used to break recursive ADT cycles).
- `Map(k, v)`: owned open-addressed hash map with compiler-derived hashing and equality for any hashable key type (`Int`/`I64`, `I8`–`I32`, `U8`/`Byte`–`U64`, `Bool`, `Nil`, `String`, `Handle(a)`, and structs, ADTs, `[T; N]`, `Vec`, `Box`, `Pool`, or `Map` composed of hashable types; excludes `Float`, `F32`, `StrView`, `Slice`, `Mutex`, `Thread`, `Chan`, `WaitGroup`, and `fn`).
- `Pool(a)`: owned generational slot-map container providing stable `Copy` `Handle(a)` references to contiguous storage (breaking cycles in graphs and parent-linked trees with O(1) lookup, reuse, and stale-handle detection).
- `Arena`: owned bump / stack / fixed-budget region allocator providing `Copy` `ArenaRef(a)`, `ArenaSlice(a)`, `ArenaStr`, and `ArenaMark` handles with O(1) bulk `reset`/`clear`/`rewind`, scoped `arena.scope`, automatic `Move` element drops, and generation-checked stale-handle detection (cannot be cloned or compared with `==`).
- `Mutex(a)`: owned mutex-guarded synchronization container providing scoped exclusive lock access via `mutex.with` / `mutex.try_with` (`clone(&m)` shares the underlying mutex-guarded value safely across threads via reference counting). Cannot hold `Thread` values or second-class views.
- `Thread(a)`: single-owner OS thread handle yielding an owned `a` upon join (cannot be cloned; unjoined handles automatically `pthread_join` and drop their result on scope exit).
- `Chan(a)`: bounded or unbounded multi-producer multi-consumer typed channel (`clone(&ch)` shares the underlying queue safely via mutex-guarded reference counting). Cannot hold `Thread` values.
- `WaitGroup`: mutex-guarded reference-counted atomic task counter (`clone(&wg)` shares the counter across threads; `wg.add`, `wg.done`, `wg.wait`).

### 2.3 Built-in Algebraic Data Types
Preloaded in every module:
```gleam
pub type Option(a) {
  Some(a)
  None
}

pub type Result(ok, err) {
  Ok(ok)
  Err(err)
}

pub type DirEntry {
  DirEntry(name: String, is_dir: Bool)
}

pub type CmdOutput {
  CmdOutput(status: Int, stdout: String, stderr: String)
}
```

### 2.4 User-Defined Algebraic Data Types (ADTs)
```gleam
pub type User {
  User(name: String, age: Int)
}

pub type Tree(a) {
  Leaf
  Node(value: a, left: Box(Tree(a)), right: Box(Tree(a)))
}
```
- Field labels (`name:`, `age:`) enable `.field` access on single-variant records, plus labeled construction (`User(name: "Ada", age: 30)`, shorthand `User(name:, age:)`) and labeled/partial pattern matching (`User(name:, ..)`). Both positional and labeled forms work on any ADT constructor with named fields.
- Direct recursive cycles without `Box(...)` (e.g., `type Bad { Bad(Bad) }`) are rejected at compile time.

### 2.5 `Copy` vs `Move`
- **Copy types**: `Int`, `Float`, `Bool`, `Nil`, `Handle(a)`, `ArenaRef(a)`, `ArenaSlice(a)`, `ArenaStr`, `ArenaMark`, `[T; N]` (when `T` is `Copy`), and any ADT whose fields (after substituting generic type arguments) are all `Copy`. Assignment or passing by value duplicates the bits cheaply. `Handle(a)`, `ArenaRef(a)`, `ArenaSlice(a)`, `ArenaStr`, and `ArenaMark` are always `Copy`, hashable, and `==`/`!=` comparable regardless of `a`, and do not trigger recursive ADT size cycle errors (`Option(Handle(Node))` and `ArenaRef(Expr)` are valid inside recursive types).
- **Move (Owned) types**: `String`, `Vec(a)`, `Box(a)`, `Map(k, v)`, `Pool(a)`, `Arena`, `Mutex(a)`, `[T; N]` (when `T` is Move), any ADT containing at least one Move field, and unconstrained generic type parameters `a` (conservatively treated as Move inside generic functions).

- **Inferred capabilities for generics**: generic functions carry no `where` clauses. The compiler records which capabilities each type parameter needs (`==` comparable, `Map`-key hashable, `clone`-able) from the body (`==`, `Map` keys, `clone`), propagates them through calls to other generic functions (including recursion), and checks them at every call site that instantiates the parameter with a concrete type. A violation is reported at the call (`` `Float` is not hashable; required by `count_keys` for type parameter `a` because of `Map` key ``) with a note pointing at the requirement.

- **Structural Equality (`==` / `!=`)**: Compiler-derived across primitives (`Int`, `Float`, `Bool`, `Nil`, `String`, `StrView`), `Handle(T)`, `ArenaRef(T)`, `ArenaSlice(T)`, `ArenaStr`, `ArenaMark`, `[T; N]`, `Vec(T)`, `Slice(T)`, `Box(T)`, `Map(K, V)` (order-independent), `Pool(T)`, and user-defined structs/ADTs (including recursive `Box`/`Handle`/`ArenaRef`-indirected ADTs) whose fields all support equality, borrowing Move operands without moving them (optional `&` is also allowed on either operand, e.g. `&a == b` or `a != &b`). `Arena`, concurrency handles (`Mutex`, `Thread`, `Chan`, `WaitGroup`), and closures (`fn`) do not support `==`/`!=`.

### 2.6 Record Field Access, Fixed-Size Arrays & Container Indexing
Single-variant ADTs with named fields support direct `.field` access (including nested chains such as `rect.origin.x` and automatic dereferencing through `Box(T)` such as `boxed.field` or `boxed.field = val`):
- **Reading `Copy` fields**: Accessing a `Copy` field (`u.age`, `r.origin.x`) copies the field value without moving the parent struct.
- **Move fields (no partial moves)**: Reading a Move field by value (`let s = u.name`) is rejected to keep struct ownership whole. Instead, borrow the field (`&u.name`, `mut u.scores`), clone it (`clone(&u.name)`), inspect it (`case &u.note`), destructure the whole owned record with `let User(name:, age:, ..) = u` or `case u` (adding `mut` on owned pattern bindings such as `let User(mut age:, ..) = u` or `let (k, mut v) = pair` to mutate them in place), or—when modifying an owned record inside a function without cloning—accept a mutable owned parameter (`fn birthday(mut u: User) -> User { u.age += 1; u }`) and mutate fields in place.
- **Field mutation**: On `let mut` bindings and `mut` function parameters, fields may be reassigned (`u.age = 31`, `u.name = "Bob"`). When overwriting a Move field, the previous field value is implicitly dropped before storing the new value.
- **Owned record-update syntax (`Type(..rec, field: val)`)**: Single-variant records with named fields support consuming updates (e.g. `Account(..acc, balance: acc.balance + 10)`, field punning `Account(..acc, balance:)`, chained updates, and type-changing generic updates like `Pair(..p, first: True)`). Override expressions are evaluated left-to-right before `rec` is consumed, untouched fields are moved out with zero cloning, and overridden Move fields are dropped automatically. Explicit borrows (`..&rec`, `..mut rec`) and borrowed Move records are rejected (use `..clone(rec)` explicitly); `Copy` borrowed records are copied without moving the source. Multi-variant enums, tuples, positional-only structs, duplicate fields, and empty `Type(..rec)` updates are rejected.
- **Disjoint field borrows**: Multiple non-overlapping fields of the same struct can be mutably borrowed in the same call (`f(mut p.left, mut p.right)`). Overlapping borrows (`f(mut p.left, &p.left)` or `f(mut p, &p.left)`) are rejected at compile time.
- **Fixed-size stack arrays (`[T; N]`)**: `[e1, e2, ...]` and `[val; N]` (for `Copy` `val`, with positive `Int` literal or top-level `const` length `N`) allocate fixed-size inline arrays (`for x in &arr` iterates by reference/copy; `Copy` elements, including unsuffixed numeric literals as in `for x in &[1, 2, 3]`, bind `x` by value, so `map.set(mut t, x, 1)` works without a clone).
- **Anonymous tuples (`(A, B)`)**: Lightweight product types with 2–16 elements (desugared to built-in generic single-variant ADTs `__Tuple2`..`__Tuple16`).
  - Types & literals: `(Int, String)`, `(1, "hi", True)` (trailing comma allowed; empty `()` and 1-tuples `(T)` / `(x,)` are rejected — use `Nil` or `T` directly).
  - Element access & mutation: `.0`, `.1`, and chained `.0.1` follow the same rules as record fields (reading `Copy` elements copies, no partial moves of Move elements, mutation `t.0 += 1` / `t.1.0 = 99` on `let mut` / `mut` tuples, disjoint borrows `f(mut t.0, mut t.1)` and `for x in &t.0 { vec.push(mut t.1, x) }`, and `Box((A, B))` auto-deref `b.0`).
  - Destructuring: supported in `let`, `case`, `case mut`, `while let`, `let ... else`, function parameters (`fn swap((a, b): (a, b)) -> (b, a)`), and closure parameters (`fn((a, b)) { a + b }`). Tuple patterns must list all elements (use `_` for ignored elements, which drops Move values automatically).
  - Ownership & derived traits: `Copy` if all elements are `Copy`, Move otherwise; supports structural `==`/`!=`, `Map` hashing, `clone`, and `debug` (formatted as `(a, b)`). Second-class views (`StrView`, `Slice(a)`) cannot be stored inside tuples.
- **Direct container indexing**: `v[i]`, `arr[i]`, `s[i]` (byte `Int`), `m[&k]`, `p[h]` (generational `Handle(a)`), and `a[r]` (generation-checked `ArenaRef(a)`) perform bounds/key/generation-checked lookups. On `let mut` / `mut` containers, `v[i] = x`, `v[i] += 1`, `m[&k] = x`, `m[&k].field = y`, `p[h] = x`, `a[r] = x`, container place borrows (`&v[i]`, `mut v[i]`, `&p[h]`, `mut p[h]`, `&a[r]`, `mut a[r]`), and `case &m[&k]` / `case &p[h]` / `case &a[r]` follow the same freezing, aliasing, and no-partial-move rules as record fields (with disjoint field containers such as `mut p.left[0]` and `mut p.right[0]` permitted).

---

## 3. Bindings, Ownership & Implicit Drop

### 3.1 `let`, `let mut`, and Top-Level `const`
- `pub const NAME = expr` / `const NAME: Type = expr`: compile-time constant declarations supporting `Int`, `Float`, `Bool`, `Nil`, and `String` literals and constant expressions (including references to other constants, `embed_str("relative/path")`, and `pub const` across packages). Fixed-size arrays of `Copy` elements are constants too, including nested arrays and repeats (`const LINES = [[0, 1, 2], [3, 4, 5]]`, `const ZEROS = [0; 8]`, `const BYTES: [U8; 3] = [1, 2, 255]`); each use materializes a fresh `[T; N]` value, so index it directly (`LINES[1][2]`) or iterate with `for x in &LINES`.
- `let x = expr` creates an immutable binding.
- `let mut x = expr` creates a mutable binding that can be reassigned (`x = new_expr`, or compound updates `+=`, `-=`, `*=`, `/=`, `%=` on mutable bindings/fields) or borrowed exclusively (`mut x`).
- Shadowing with `let` is allowed (and creates a distinct variable binding):
  ```gleam
  let v = vec.new()
  let v = vec.with(v, 10)
  ```
- **Destructuring in `let` and parameters**: Irrefutable ADT/record patterns can destructure directly in `let` bindings (`let Point(x:, y:) = p`, `let User(name:, ..) = u`, `let User(name:, ..) = &u`) and non-`mut` function/closure parameters (`fn norm(Point(x:, y:): &Point) -> Int`). Refutable multi-variant patterns in `let` are rejected at compile time (use `let <pat> = <expr> else { ... }` or `case`).
- **Labeled & default arguments**: Functions and function signatures support default values after non-default `Owned`/`&` parameters (`fn connect(host: StrView, port: Int = 8080, tls: Bool = True)`). Callers can pass positional arguments, labeled arguments (`connect("api", tls: False)`), or label-punned arguments (`connect("svc", port:)`); all labels and defaults are resolved statically at compile time with pipe (`|>`) support.

### 3.2 Move Semantics
- Assigning a Move value (`let b = a`) or passing it by value to a function (`consume(a)`) **moves** ownership out of `a`.
- Reading `a` after it has been moved is a compile-time error.
- Only one owner exists for any non-`Copy` value at any time.

### 3.3 Implicit Drop (RAII)
- When an owned Move variable leaves scope—at block end, arm end, loop iteration end, reassignment, or before an early `return`—the compiler automatically calls the type's destructor (`drop`) in reverse declaration order.
- Dropping a container (`Vec(a)`, `Box(a)`, or an ADT) recursively drops all owned elements and fields.
- Conditional moves (e.g., moving a variable in only one arm of a `case`) are tracked with compiler-generated drop flags so the value is dropped if and only if it was not moved.
- Unused temporary Move values (such as ignored return values or rvalues passed to `&T` parameters) are dropped immediately after the statement/call completes.

### 3.4 Explicit Clone
To create an independent second owner of any value, call `clone(&x)`:
```gleam
let a = vec.new() |> vec.with(1)
let b = clone(&a) // `a` and `b` are independent owners
```

---

## 4. Second-Class Borrows (Zero `'a` Lifetimes)

Elephant has **second-class borrows**: bare `&T`/`mut T` references can appear as function parameters, as scoped local read-only `&` aliases (`let v = &place`), or as the scrutinee of `case &x` / `case mut x`. They cannot be stored inside ADTs/structs, placed in `Vec`/`Box`, bound as `mut` in `let`, or returned from functions. For returning bare `StrView` and `Slice(a)` views from named user functions without `'a` lifetimes, see §4.5.

Because a borrow can never outlive the function call, local block, or `case` expression that created it, **no lifetime annotations exist**.

### 4.1 Parameter Modes & Scoped Local `&` Aliases
```gleam
fn read_len(v: &Vec(Int)) -> Int { vec.len(v) }       // Shared read borrow
fn append_one(v: mut Vec(Int)) -> Nil { vec.push(mut v, 1) } // Exclusive mutable borrow
fn take_all(v: Vec(Int)) -> Int { vec.len(&v) }       // Owned (moves v into function)
fn grow(mut v: Vec(Int)) -> Vec(Int) { vec.push(mut v, 1); v } // Mutable owned (body-local)
```
At call sites:
- Pass `&x` (or reborrow a `&T`/`mut T` parameter) for `&T`.
- Pass `mut x` (or reborrow a `mut T` parameter) for `mut T`.
- **Mutable owned parameters (`mut x: T`)**: Putting `mut` before the parameter name makes an owned parameter mutable inside the function or closure body (including `fn(mut acc, x)` and `Fn(mut x: T) -> R`), removing `let mut tmp = x` ceremony. Mutability is body-local (zero ABI or runtime change), supports default values (`mut x: Int = 5`), and is disallowed on `&`/`mut` parameters, second-class view/closure parameters (`StrView`, `Slice`, `fn(...)`), destructured parameters, and `extern fn`.
- Temporary rvalues (e.g., `io.println("hi")` or `io.println(int.to_string(42))`) are automatically materialized, borrowed as `&T`, and dropped right after the call.
- `&Box(T)` / `mut Box(T)` automatically dereferences when passed where `&T` / `mut T` is expected, and field accesses/assignments (`b.field`, `b.field = val`, `&b.field`, `mut b.field`) automatically dereference through `Box(T)` (including nested `Box(Box(T))`).
- **Scoped local `&` aliases (`let v = &place`)**: Read-only local aliases (`let v = &vec[i]`, `let v = &m[&k]`, `let r = &rec.field`) freeze the underlying source binding(s) against mutation or moves for the enclosing block, cannot alias a temporary value or declare `let mut`, and propagate provenance if converted into `StrView`/`Slice`.

### 4.2 Single-Writer Aliasing Rules
Within a single call expression:
- A variable may be borrowed as `&x` multiple times simultaneously (`eq(&s, &s)` is valid).
- A variable borrowed as `mut x` **cannot** appear anywhere else in the same call—neither as another `mut x`, nor as `&x`, nor moved by value.
- **Two-phase borrows**: When a `mut` borrow is reserved in a call, `case` tuple scrutinee, or `mut v[idx]` place index, non-conflicting read-only `&` sub-expressions and `Copy` reads evaluated before the call activates are allowed (e.g. `vec.push(mut v, vec.len(&v))`, `vec.push(mut v, v[0])`, `map.set(mut m, k, map.len(&m))`, `str.push(mut s, int.to_string(str.len(&s)))`, and `bump(mut v[vec.len(&v) - 1])`). Conflicting `mut` or move sub-expressions (`vec.push(mut v, vec.pop(mut v))`, `f(mut v, consume(v))`), returned views aliasing `mut` (`str.push(mut s, str.slice(&s, 0, 2))`), and bare `&x` arguments alongside `mut x` (`f(mut s, &s)`) remain rejected.
- **Pure `Copy` field reads with moves**: Within the same call, constructor, tuple, or array argument list, reading a pure `Copy` field chain (`x.span`, `x.a.b`) after a direct value-forwarding move of `x` (via `x`, `box.new(x)`, nested constructors, or arrays) is allowed (e.g. `Node(scrut, scrut.span)`, `(scrut, scrut.span)`, `Node(box.new(scrut), scrut.span)`), while reading fields after arbitrary consuming calls (`f(consume(x), x.span)`), reading Move fields, borrowing `&x.span`, capturing in closures, or reading `x.span` in a later statement remain rejected.
- An immutable `let` binding or a `&T` parameter cannot be borrowed as `mut`.
- A Move value cannot be moved out of a `&T` or `mut T` borrow.

### 4.3 Second-Class Closures
Inline anonymous functions (`fn(a, b) { ... }` or with explicit annotations `fn(a: &Int) -> Int { ... }`) are permitted strictly as function-call arguments where a `fn(...) -> ...` parameter type is expected:
- Reusable closures (e.g., `vec.sort_by` or user-defined higher-order functions) capture outer locals by borrow (`&` when read-only, `mut` when mutated or re-borrowed as `mut`) into a stack-allocated environment frame with zero heap allocation and no `'a` lifetimes.
- At-most-once scoped closures (`mutex.with`, `mutex.try_with`, `arena.scope`, `option.map`, `option.and_then`, `option.or_else`, `option.unwrap_or_else`, `option.ok_or_else`, `result.map`, `result.map_err`, `result.and_then`, `result.unwrap_or_else`, `vec.get_with`, `vec.get_with_mut`, `slice.get_with`, `map.update`, `map.with`, `map.with_mut`) additionally permit moving owned outer Move variables directly into the closure body (with automatic `drop_uncalled` cleanup when a closure is not invoked, e.g., contended `mutex.try_with`, `option.map` on `None`, out-of-bounds `vec.get_with` / `vec.get_with_mut` / `slice.get_with`, or `map.update` / `map.with` / `map.with_mut` on a missing key).
- **Scoped local closures (`let f = fn(...) { ... }`)**: Non-escaping closures may be bound directly in an immutable `let` (`let f = fn(x: Int) -> Int { x + k }` or `let f: fn(Int) -> Int = fn(x) { x + k }`), called directly as `f(...)` without `mut`, and passed to higher-order `fn(...)` parameters. Stack-allocated captures are checked transitively for aliasing, liveness, freeze conflicts, and `defer` pinning on every call, pass, or nested capture.
- Closures cannot be bound with `let mut`, aliased via `let g = f`, returned from functions, blocks, `if`, `case`, or closures, stored in types or containers, captured in `spawn`, or alias a `mut`-borrowed or moved outer variable with another argument in the same call.
- **Local nested `fn` helpers**: Named `fn helper(...) -> ... { ... }` declarations are allowed inside function, `test`, and nested blocks. They are lexically scoped, hoisted within their enclosing block for forward calls and mutual recursion, non-capturing (outer locals must be passed as parameters or captured via a scoped closure), cannot be `pub`, and support generics, default arguments, labeled calls, destructuring parameters, `mut x: T` owned parameters, and lifetime-free `StrView`/`Slice` returns.

### 4.4 Escaping Owned Closures (`Fn`)
First-class escaping closures have Move type `Fn(A, B) -> R` and expression syntax `Fn(x: Int) -> Int { k + x }`:
- **Owned captures**: Captures `Copy` outer variables by copy and Move outer variables by move into a heap-allocated environment (zero heap allocation when capture-free). Capturing `&T`/`mut T` parameters, `StrView`, `Slice(a)`, `ArenaRef`/`ArenaSlice`/`ArenaStr`, `Thread`, or second-class `fn(...)` values is rejected at compile time.
- **Calling (`mut`)**: Invoking a variable, field, or container element of type `Fn(...)` mutably borrows the closure place (`let mut f = make_counter(0); f()`), allowing stateful mutation of captured `let mut` bindings; temporary `Fn` rvalues can also be called directly (`make_adder(5)(10)`) and dropped afterward.
- **Ownership & cloning**: `Fn` values can be bound in `let`, stored in structs/`Vec`/`Map`, returned from functions, captured by `spawn`, and automatically dropped via RAII. Calling `clone(&f)` deep-clones the captured environment unless the closure captures a non-clonable `Arena`.

### 4.5 Lifetime-Free View Returns (`StrView` & `Slice(a)`)
Named user functions may return bare `StrView` or `Slice(a)` (including generic functions like `fn head(xs: Slice(a), n: Int) -> Slice(a)`) with zero `'a` lifetime annotations:
```gleam
fn first_word(s: StrView) -> StrView { ... }
fn find_match(items: &Vec(String), prefix: StrView) -> StrView { ... }
fn slice_head(xs: Slice(a), n: Int) -> Slice(a) { if n <= 0 { &[] } else { slice.sub(xs, 0, n) } }
```
- **Callee rules**: Returned views (implicit block tail or explicit `return expr`) may only derive from static literals, `StrView`/`Slice` parameters, or `&`/`mut` parameters. Read-only borrow provenance propagates through `let` aliases, `case &x` / `case opt`, `if let`, `let ... else`, and `for x in &xs` / `for x in xs`. Returning a view that borrows a local variable, an owned non-view parameter (including `Copy` `[T; N]` parameters), a temporary value, or a mutable variable pinned by a pending `defer` is rejected at compile time.
- **Caller rules**: Calling a view-returning user function rejects temporary arguments (rvalue borrows or coerced temporaries such as `id_view(&str.to_string("hi"))` or `id_slice(&[1, 2])`). The returned view conservatively freezes the **union** of all borrowed and view arguments' provenances at the call site until the view is no longer live.
- **Boundaries**: Compound types containing views (`Option(StrView)`, `Result(StrView, E)`, `(StrView, Int)`, structs, ADTs, containers, fixed-size arrays), `fn(...)`/`Fn(...)` closures, `spawn`, `extern fn`, `const`, and instantiating generic type parameters with views remain banned.

### 4.6 `String` vs `StrView`
- **Two types**:
  - `String` is an owned, heap-allocated Move buffer (`len + cap`) that can be stored in structs, ADTs, containers, tuples, `Option`/`Result`, and returned freely.
  - `StrView` is a second-class read-only fat-pointer view (`data + len`, zero allocation) that can be passed to calls, bound with immutable `let`, and returned bare from named user functions (§4.5). It cannot be stored in structs/ADTs/containers/tuples/`Option`/`Result`/`const`, bound with `let mut`, passed by `&`/`mut`, or used as a generic type argument.
- **Coerces directly to a `StrView` parameter without `&`**:
  1. String literals (`"hi"`, `r"..."`, `embed_str(...)`, `const` string literals) and pure string-literal `if`/`case`/block expressions (zero allocation).
  2. Immutable `let` bindings initialized directly from a plain string literal (`let s = "hi"; io.println(s)`).
  3. Existing `StrView` values and parameters.
  4. Already-borrowed `&String` or `mut String` parameters and `case &x` / `let r = &x` bindings.
  5. Temporary `String` rvalues (`io.println("a" <> b)`, `io.println(int.to_string(n))`, `io.println("x={n}")`), which are materialized, borrowed for the call, and dropped immediately afterward.
- **Intentionally requires explicit `&` for a `StrView` parameter** *(so call-site borrows and potential aliasing with `mut` remain visually explicit)*:
  1. Computed owned `String` locals (`let s = a <> b; io.println(&s)`).
  2. Owned `String` function parameters (`fn log(s: String) -> Nil { io.println(&s) }`) and owned pattern bindings (`Err(e) -> io.println(&e)`).
  3. Mutable `let mut` `String` bindings (`let mut s = "hi"; io.println(&s)`).
  4. Owned `String` record fields and container elements (`io.println(&u.name)`, `io.println(&v[0])`).
- **Conversions, operators & `Map(String, V)`**:
  - `String` → `StrView`: `&s` at `StrView` call sites, or `str.as_view(&s)` / `str.view(&s, start, end)` / `str.slice(&s, start, end)`.
  - `StrView` → `String`: `str.to_string(v)` (allocates an owned copy).
  - `<>`, `==`/`!=`, `<`/`<=`/`>`/`>=`, and `"{expr}"` string interpolation accept any mix of `String`, `&String`, and `StrView` without moving variables or requiring `&`.
  - `Map(String, V)` read/lookup/remove operations (`map.has`, `map.get`, `map.get_clone`, `map.remove`, `map.with`, `map.with_mut`, `m[k]`) accept `StrView` and string literals zero-allocation (as well as `&String`), while `map.set` requires an owned `String` key.

---

## 5. Control Flow & Pattern Matching

### 5.1 `if` / `else` Expressions
- `if cond { ... } else { ... }` and `else if` chains evaluate to the common type of their branches.
- `if cond { ... }` without `else` requires the body to have type `Nil` (or `Never`) and evaluates to `Nil`.
- Where a block must have type `Nil` (function bodies returning `Nil`, loop bodies, `if` without `else`, closures expecting `Nil`), a trailing call to a `Bool`-returning built-in (`chan.send`, `pool.set`, `arena.set`, `map.has`, ...) is evaluated and its result discarded without `let _ =`. Likewise, in `if`/`else` and `case` expressions where at least one branch/arm evaluates to `Nil` and the other branches/arms evaluate to `Nil`, diverge, or end in a discardable `Bool` built-in call, those `Bool` built-in results are discarded to `Nil`. User-defined `Bool` functions are not discarded this way.

### 5.2 `case` Expressions
- Exhaustive pattern matching is enforced across nested constructor patterns for `Bool`, `Int` / `String` / `StrView` (require wildcard/var), and all ADTs (e.g. matching `Variant(Some(v))`, `Variant(None)`, and remaining variants without needing `Variant(_)`).
- Unreachable or shadowed `case` arms and redundant `|` pattern alternatives are rejected at compile time (including arms after wildcards, duplicate variants/literals, ranges covered by earlier arms/ranges, and `_` after exhaustive coverage).
- Single-variant record constructors are treated as irrefutable inside nested patterns (so `Some(DirEntry(name, is_dir))` and `Some(DirEntry(name:, ..))` cover `Some(_)` without a two-level `case`).
- Labeled constructor patterns may match fields in any order, use `field:` variable shorthand, and end with `..` to ignore remaining fields (`User(age: 30, ..)`).
- Assignment statements (`x = e`, `v[i] = e`, `x += e`) may be used directly as an arm body (`Some(c) -> counts[&w] = c + 1`); the arm evaluates to `Nil`.
- String literal patterns (`"foo" ->`, `"a" | "b" ->`, `CONST_STR ->`) match `String`, `StrView`, and nested string fields (e.g. `Some("ok") ->`), requiring a `_` or variable catch-all for exhaustiveness.
- Constant patterns (`TOK_IDENT ->`, `pkg.CODE ->`, `'a' ->`, `-1 ->`), range patterns (`'a'..='z' ->`, `0..<10 ->`), and `|` or-patterns (`'c' | 'h' ->`, `Some(1 | 2) ->`, `Ok(x) | Err(x) ->`) are supported natively; all alternatives of a `|` pattern must bind the same variable names with compatible types.
- **Owned `case expr`**: consumes an owned scrutinee. Pattern variables bind owned values (moved fields) and are dropped at the end of the arm unless moved. Ignored Move fields (`_`) are dropped upon entering the arm; a bare wildcard arm `_ ->` may move/return or reassign the scrutinee variable directly (`case x { Special(a) -> ..., _ -> x }`), or drop it if unmoved.
- **Borrowed `case &expr`** (or `case p` where `p` is `&T`/`mut T`): inspects without consuming.
  - `Copy` fields bind as owned copies.
  - Move fields bind as shared borrows (`&FieldType`).
  - While inside the arms of `case &x`, `x` is **frozen** (cannot be moved, mutated, or borrowed as `mut`).
- **Borrowed tuple scrutinees `case (&a, &b)`** (and `mut` / mixed / arbitrary-expression forms such as `case (mut a, &b)`, `case (&f(), &make_pair().left)`, `case (p.left, p.right)` on an already-borrowed `p`, or `case (str.as_view(&s), &opt)`): destructures multiple places, rvalue projections, views, or owned values in a single `case`, `let`, `let ... else`, or `while let` without constructing a tuple of references or views (second-class borrows and views remain banned from tuple values). Each element keeps its own borrow/move mode, pairwise aliasing/exclusivity is enforced across all elements (same rules as function call arguments), temporaries live across the arms and are dropped once on exit or early return, and borrowed/view tuple scrutinees must be matched with a tuple pattern (or `_`). All-`Copy` tuples without `&` remain ordinary owned tuples and may be bound to a single variable.
- **In-place mutable `case mut expr`**: matches a `let mut` / `mut` place without moving or cloning.
  - All bound payload variables (`Copy` and `Move`) bind as disjoint `mut` borrows pointing directly into `expr`'s payload (allowing in-place mutation such as `n += 1`, `str.push(mut s, "!")`, or `mem.swap(mut a, mut b)`).
  - While inside the arms of `case mut x`, `x` is **frozen** against direct moves, reassignment, or re-borrowing. Also supported in `let ... else` and `while let` (`let Some(v) = mut opt else { ... }`).

- **`let ... else` pattern bindings**: `let pat = expr else { diverge }` binds `pat`'s variables in the remainder of the enclosing block or executes the diverging `else` block (`return`, `break`, `continue`, or diverging expression). Supports both owned and `&`-borrowed scrutinees (`let Some(s) = &opt else { return }` freezes `opt` for the rest of the scope).
- **Pattern guards (`pat if guard -> body`)**: `case` arms may attach a boolean `if` guard evaluated after matching `pat`. Guard bindings are read-only borrows (`Copy` values bind by copy, Move values bind as `&T`, and the body still receives the arm's real `Owned`/`&`/`mut` mode), so a failing guard falls through cleanly to later arms without consuming or double-dropping the scrutinee. Guarded arms are not counted toward exhaustiveness, and diverging guards (`return`/`?`/`break`/`continue`) drop active temporaries without leaking. Outer Move variables moved inside a guard are tracked with drop flags across subsequent arms.
- **`if let` and `while let` chains (`&&`)**: `if` and `while` conditions support chaining `let pat = expr` clauses and boolean expressions with `&&` (e.g., `if flag && let Some(x) = &a && x > 0 && let Ok(y) = parse(x) { ... } else { ... }`). Bindings from earlier clauses are visible in subsequent clauses and the body, never in `else` (and borrow freezes end before `else`). Unmatched owned values and earlier owned bindings are dropped on short-circuit failure paths (with drop flags if moved by a later clause). Combining `let` clauses directly with `||` is rejected — parenthesize boolean `||` expressions or use `&&`.
- **Pattern test expressions (`expr is pat`)**: evaluates to `Bool` by borrowing `expr` (never moving owned values) and testing it against any pattern (`ADTs`, tuples, ranges, strings, or-patterns, wildcards). Pattern variable bindings are rejected inside `is` (use `_` to ignore or `if let` to bind). `is` is a contextual infix operator (valid identifiers named `is` continue to work).
- **While-let loops (`while let pat = expr { ... }`)**: repeatedly evaluates `expr` (owned or `&`-borrowed) and runs the loop body while it matches `pat`, dropping any unmatched Move value before breaking.

### 5.3 `while` and `for` Loops
```gleam
let mut i = 0
while i < 5 {
  vec.push(mut nums, i)
  i += 1
}

for j in 0..<5 {
  vec.push(mut nums, j)
}

for c in 'a'..='c' {
  io.println("{c}")
}
```
(prints `97`, `98`, `99`: character literals are integers)
```gleam

for item in &items {
  io.println(item)
}

for owned in items {
  consume(owned)
}
```
- `for i in start..<end`: half-open integer range (`start <= i < end`). `for i in start..=end`: inclusive integer range (`start <= i <= end`). `continue` advances to the next integer safely (including up to `Int::MAX`).
- Append the contextual modifier `rev` immediately before `{` to iterate in reverse (`for i in 0..<n rev { ... }`, `for i in 0..=n rev { ... }`, `for x in &xs rev { ... }`, `for x in xs rev { ... }`). Ranges are overflow/underflow-safe across `INT64_MIN`/`INT64_MAX`, borrowed collections (`Vec`, `Slice`, `[T; N]`, `Pool`) iterate from the last index down to `0`, and owned `Vec` iteration pops from the back while dropping all remaining unvisited elements on `break`/`return`/`?`. `rev` remains a valid identifier everywhere else (including `for x in rev { ... }`).
- `for pat in &vec` / `for pat in &pool` / `for pat in vec` / `for pat in xs` / `for pat in &arr`: supports any irrefutable destructuring pattern (e.g. `for (k, v) in &pairs`, `for fs.DirEntry(name:, is_dir:) in &entries`, `for (_, mut s) in pairs`, `for mut i in 0..<3`, rest patterns `..`) matching `let` and function parameters; refutable patterns are rejected at compile time.
- `for item in &vec` / `for item in &pool`: zero-copy borrowed iteration (`Copy` elements bind by copy; Move elements bind as `&T`) while freezing the iterated place against mutation, moves, or `mut` borrows for the loop body (`for item in &pool` visits all currently occupied slots). When the iterated place is a record field (`for x in &s.a` or `for x in vec.as_slice(&s.a)`), only that field is frozen: sibling fields can be mutated or passed as `mut` inside the loop (`vec.push(mut s.b, x)`, `s.n += x`), while `s.a`, its sub-places, and the whole of `s` stay frozen.
- `for item in vec`: consuming iteration moving elements out one by one; any unvisited elements are automatically dropped on `break` or early `return`.
- Outer Move variables may be borrowed (`&x` or `mut x`) inside `while` and `for` loops. They may also be moved inside the loop body if they are definitely reassigned on every path before the end of the body and before every `continue` (`lhs = Bin(op, box.new(lhs), box.new(rhs))`); otherwise the move is rejected. A `break` taken while the variable is moved leaves it partially moved after the loop (dropped via drop flag, unusable until reassigned). Outer variables cannot be moved in a `while` condition.
- Loop-local Move variables are dropped at the end of every iteration.
- `break` and `continue` are diverging expressions (`Never`) that exit or advance the innermost loop, automatically dropping all live loop-local Move variables before jumping. They can appear directly as `case` arm bodies (`None -> break`, `None -> continue`).

### 5.4 `return` and Error Propagation (`?`)
`return expr` (or `return` for `Nil`) is a diverging expression (`Never`) that exits the current function after evaluating `expr` and dropping all still-live local Move variables across all enclosing scopes. It can be used directly in `case` arm bodies (`Err(e) -> return Err(e)`).

Postfix `expr?` propagates errors for `Result(ok, err)` and `Option(a)`:
- On `Ok(v)` / `Some(v)`, evaluates to `v`.
- On `Err(e)` / `None`, drops any active expression temporaries and all still-live local Move variables, then returns `Err(e)` / `None` from the enclosing function (or `spawn` block).

### 5.5 `defer` Statements
`defer expr` (or `defer { ... }`) schedules `expr` to execute when its enclosing block exits—on normal completion, `return`, `?`, `break`, or `continue`.
- Deferred actions and RAII variable drops are interleaved in strict reverse declaration (LIFO) order, guaranteeing variables borrowed by `defer` remain live until after the `defer` runs.
- Outer Move variables referenced by a pending `defer` are pinned against moving while the `defer` is pending, and `defer` cannot move outer variables or use `return`/`?`.

### 5.6 Pipe Operator (`|>`)
`a |> f(b)` desugars to `f(a, b)` and `a |> f` desugars to `f(a)`. Works seamlessly with owned move pipelines (`vec.new() |> vec.with(1) |> vec.with(2)`).

---

## 6. Standard Built-ins (v0.1)

- `clone(x: &a) -> a`
- `embed_str(path: "relative/path") -> String` *(compile-time UTF-8 file embedding resolved relative to the calling `.elph` file; usable in `const` and expressions, coerces directly to `StrView` without `&`, and emits deduplicated `static const unsigned char[]` byte tables in C11)*
- `debug(x: &a) -> String` *(compiler-derived structural formatting for any type)*
- `echo(x: &a) -> Nil` *(formats with `debug(&x)` and prints with a newline)*
- `assert(cond: Bool)` / `assert(cond: Bool, msg: StrView) -> Nil` *(exits with status `1` and source location if `cond` is `False`)*
- `assert_eq(left, right) -> Nil` / `assert_ne(left, right) -> Nil` *(structural comparison without moving variables; prints `debug` representations on failure and exits with status `1`)*
- **Memory movement (`mem`)**:
  - `mem.swap(a: mut a, b: mut a) -> Nil` *(swaps two non-overlapping `mut` places without cloning)*
  - `mem.replace(place: mut a, val: a) -> a` *(replaces `place` with `val` and returns the previous value)*
- **Vectors (`vec`)**:
  - `vec.new() -> Vec(a)`
  - `vec.with_capacity(cap: Int) -> Vec(a)`
  - `vec.repeat(val: a, count: Int) -> Vec(a)` *(requires `a` to be `Clone`; panics if `count < 0`, drops `val` if `count == 0`, clones `val` for indices `0..count-2` and moves `val` into the last slot)*
  - `vec.repeat_with(count: Int, f: fn() -> a) -> Vec(a)` *(no `Clone` bound; panics if `count < 0`, invokes `f` `count` times in order to construct each element — useful for `Vec(Option(NonClone))`)*
  - `vec.fill(v: mut Vec(a), val: a) -> Nil` *(requires `a` to be `Clone`; drops `val` if empty, otherwise drops existing elements, clones `val` into `0..len-2`, and moves `val` into the last slot while keeping length and capacity)*
  - `vec.retain(v: mut Vec(a), pred: fn(&a) -> Bool) -> Nil` *(in-place O(N) filter dropping non-matching elements with zero cloning)*
  - `vec.push(v: mut Vec(a), item: a) -> Nil`
  - `vec.with(v: Vec(a), item: a) -> Vec(a)`
  - `vec.from([e1, e2, ...]) -> Vec(a)` / `vec.from([val; N]) -> Vec(a)` *(builds a `Vec` from a non-empty array literal or `Copy` repeat literal, pre-sized to its length; other expressions are rejected)*
  - `vec.pop(v: mut Vec(a)) -> Option(a)`
  - `vec.len(v: &Vec(a)) -> Int`
  - `vec.get(v: &Vec(a), idx: Int) -> Option(a)` *(requires `a` to be `Copy`)*
  - `vec.get_clone(v: &Vec(a), idx: Int) -> Option(a)` *(works for any `a`)*
  - `vec.get_with(v: &Vec(a), idx: Int, f: fn(&a) -> b) -> Option(b)` *(zero-copy safe borrow of present element as `&a`)*
  - `vec.get_with_mut(v: mut Vec(a), idx: Int, f: fn(mut a) -> b) -> Option(b)` *(zero-copy in-place mutation of present element via `mut a`)*
  - `vec.set(v: mut Vec(a), idx: Int, item: a) -> Nil`
  - `vec.clear(v: mut Vec(a)) -> Nil` *(drops elements while retaining allocated buffer capacity)*
  - `vec.reserve(v: mut Vec(a), additional: Int) -> Nil`
  - `vec.capacity(v: &Vec(a)) -> Int`
  - `vec.is_empty(v: &Vec(a)) -> Bool`
  - `vec.extend_slice(v: mut Vec(a), xs: Slice(a)) -> Nil` *(requires `a` to be `Clone`; accepts `&Vec`/`&[T; N]` coercions)*
  - `vec.append(v: mut Vec(a), other: Vec(a)) -> Nil` *(moves elements from `other` into `v` in O(N) without cloning)*
  - `vec.reverse(v: mut Vec(a)) -> Nil`
  - `vec.truncate(v: mut Vec(a), new_len: Int) -> Nil` *(drops elements past `new_len`; panics if `new_len < 0`)*
  - `vec.remove(v: mut Vec(a), idx: Int) -> a` *(ordered remove; panics if out of bounds)*
  - `vec.swap_remove(v: mut Vec(a), idx: Int) -> a` *(O(1) swap-last remove; panics if out of bounds)*
  - `vec.insert(v: mut Vec(a), idx: Int, item: a) -> Nil` *(inserts at `idx`; panics if `idx < 0 || idx > len`)*
  - `vec.contains(xs: Slice(a), item: &a) -> Bool` *(requires `a` to be `Eq`; accepts `&Vec`/`&[T; N]` coercions)*
  - `vec.as_slice(v: &Vec(a)) -> Slice(a)`
  - `vec.slice(v: &Vec(a), start: Int, end: Int) -> Slice(a)`
  - `vec.sort_by(v: mut Vec(a), cmp: fn(&a, &a) -> Int) -> Nil` *(in-place sort; negative `< 0` orders first)*
  - `vec.each(xs: Slice(a), f: fn(&a) -> Nil) -> Nil` *(accepts `&Vec(a)` / `&[T; N]` coercions)*
  - `vec.map(xs: Slice(a), f: fn(&a) -> b) -> Vec(b)`
  - `vec.filter(xs: Slice(a), pred: fn(&a) -> Bool) -> Vec(a)` *(requires `a` to be `Clone`)*
  - `vec.filter_map(xs: Slice(a), f: fn(&a) -> Option(b)) -> Vec(b)` *(single-pass map and filter; no `Clone` required)*
  - `vec.fold(xs: Slice(a), init: b, f: fn(b, &a) -> b) -> b`
  - `vec.any(xs: Slice(a), pred: fn(&a) -> Bool) -> Bool` *(short-circuits)*
  - `vec.all(xs: Slice(a), pred: fn(&a) -> Bool) -> Bool` *(short-circuits)*
  - `vec.find(xs: Slice(a), pred: fn(&a) -> Bool) -> Option(a)` *(requires `a` to be `Clone`; short-circuits)*
  - `vec.find_index(xs: Slice(a), pred: fn(&a) -> Bool) -> Option(Int)` *(short-circuits)*
  - `vec.count(xs: Slice(a), pred: fn(&a) -> Bool) -> Int`
- **Arrays (`arr`)**:
  - `arr.as_slice(a: &[T; N]) -> Slice(T)`
  - `arr.slice(a: &[T; N], start: Int, end: Int) -> Slice(T)`
- **Second-class Views (`StrView`, `Slice(a)`)**:
  - Contiguous read-only fat-pointer views (`data + len`). Bare `StrView` and `Slice(a)` may be returned from named user functions without `'a` lifetimes (see §4.5); they remain banned inside structs/enums/tuples/`Option`/`Result`/containers/`const`, closures, `spawn`, `extern fn`, `let mut`, `&`/`mut` parameters, generic type arguments, temporaries, or escaping a local source variable.
  - Indexing (`v[i] -> Int` byte, `xs[i] -> T`, `&xs[i]`, `case &xs[i]`), `for x in xs`, `==`/`!=` on `StrView` (including mixed `StrView` / `String` comparisons), and `"{v}"` string interpolation are supported natively; `Slice(a)` elements are strictly immutable.
  - Call-site `&String` / string literal coercion to `StrView` *(see §4.6 for the full `String` vs `StrView` rules)*: passing `"lit"`, `&s`, an immutable string-literal binding (`let s = "lit"`), a `&String` / `mut String` parameter, or a temporary `String` to any parameter expecting `StrView` coerces automatically with zero heap allocation and full borrow/aliasing enforcement. `let v: StrView = "lit"`, expected `StrView` propagation into `if`/`case`/block branch arms (including `const` string literals), and unannotated `if`/`case` expressions mixing `StrView` arms with string-literal arms are also supported directly (and `if`/`case` expressions of pure string literals passed to `StrView` parameters coerce zero-alloc). Computed `String` bindings (`let s = a <> b`), `let mut` bindings, owned `String` function parameters, owned pattern bindings, and struct fields/container elements intentionally still require `&` so call-site borrows and potential aliasing with `mut` remain visually explicit.
  - `slice.as_str_view(s: Slice(U8)) -> StrView`: zero-copy, provenance-preserving byte-slice-to-`StrView` cast (freezes the backing buffer while the view is live and cannot escape its owner).
  - Call-site `&Vec(a)` / `&[T; N]` coercion to `Slice(a)`: passing `&v`, `&arr`, `&Vec`/`&[T; N]` parameters, or temporary `[...]` arrays to any parameter expecting `Slice(a)` coerces automatically under the same borrow/aliasing rules without needing `vec.as_slice` / `arr.as_slice`. Passing `&[]` or `[]` directly to a `Slice(a)` parameter—or in expected `Slice(a)` return and branch positions (`if`, `if let`, `case`, `return`)—produces an empty zero-allocation slice (`slice.empty()`), and `vec.from([])` produces an empty `Vec(a)` (empty fixed-size arrays like `let a = []` remain rejected).
  - `slice.len(s: Slice(a)) -> Int`
  - `slice.empty() -> Slice(a)`
  - `slice.is_empty(s: Slice(a)) -> Bool`
  - `slice.sub(s: Slice(a), start: Int, end: Int) -> Slice(a)`
  - `slice.get(s: Slice(a), idx: Int) -> Option(a)` *(requires `a` to be `Copy`)*
  - `slice.get_clone(s: Slice(a), idx: Int) -> Option(a)` *(works for any `a`)*
  - `slice.get_with(s: Slice(a), idx: Int, f: fn(&a) -> b) -> Option(b)` *(zero-copy safe borrow of present element as `&a`)*
  - `slice.to_vec(s: Slice(a)) -> Vec(a)` *(clones elements into a new owned `Vec(a)`)*
  - `slice.contains(xs: Slice(a), item: &a) -> Bool` *(requires `a` to be `Eq`)*
  - `slice.each(xs: Slice(a), f: fn(&a) -> Nil) -> Nil`
  - `slice.map(xs: Slice(a), f: fn(&a) -> b) -> Vec(b)`
  - `slice.filter(xs: Slice(a), pred: fn(&a) -> Bool) -> Vec(a)` *(requires `a` to be `Clone`)*
  - `slice.filter_map(xs: Slice(a), f: fn(&a) -> Option(b)) -> Vec(b)`
  - `slice.fold(xs: Slice(a), init: b, f: fn(b, &a) -> b) -> b`
  - `slice.any(xs: Slice(a), pred: fn(&a) -> Bool) -> Bool` *(short-circuits)*
  - `slice.all(xs: Slice(a), pred: fn(&a) -> Bool) -> Bool` *(short-circuits)*
  - `slice.find(xs: Slice(a), pred: fn(&a) -> Bool) -> Option(a)` *(requires `a` to be `Clone`; short-circuits)*
  - `slice.find_index(xs: Slice(a), pred: fn(&a) -> Bool) -> Option(Int)` *(short-circuits)*
  - `slice.count(xs: Slice(a), pred: fn(&a) -> Bool) -> Int`
- **Maps (`map`)**: *(key type `k` must be hashable — primitives other than `Float`/`StrView`, plus structs/ADTs/arrays/`Vec`/`Box`/`Map` built from hashable types. On `Map(String, v)`, read/lookup operations `map.has`, `map.get`, `map.get_clone`, `map.remove`, `map.with`, `map.with_mut`, and `m[k]` also accept `StrView` and string literals zero-allocation, while `map.set` still requires owned `String`.)*
  - `map.new() -> Map(k, v)`
  - `map.with_capacity(cap: Int) -> Map(k, v)`
  - `map.set(m: mut Map(k, v), key: k, val: v) -> Nil`
  - `map.has(m: &Map(k, v), key: &k) -> Bool`
  - `map.get(m: &Map(k, v), key: &k) -> Option(v)` *(requires `v` to be `Copy`)*
  - `map.get_clone(m: &Map(k, v), key: &k) -> Option(v)` *(works for any `v`)*
  - `map.remove(m: mut Map(k, v), key: &k) -> Option(v)`
  - `map.clear(m: mut Map(k, v)) -> Nil` *(drops entries while retaining table capacity)*
  - `map.len(m: &Map(k, v)) -> Int`
  - `map.is_empty(m: &Map(k, v)) -> Bool`
  - `map.keys(m: &Map(k, v)) -> Vec(k)`
  - `map.values(m: &Map(k, v)) -> Vec(v)` *(requires `v` to be `Clone`)*
  - `map.each(m: &Map(k, v), f: fn(&k, &v) -> Nil) -> Nil`
  - `map.any(m: &Map(k, v), pred: fn(&k, &v) -> Bool) -> Bool` *(short-circuits)*
  - `map.all(m: &Map(k, v), pred: fn(&k, &v) -> Bool) -> Bool` *(short-circuits; returns `True` on an empty map)*
  - `map.find(m: &Map(k, v), pred: fn(&k, &v) -> Bool) -> Option((k, v))` *(requires `k` and `v` to be `Clone`; short-circuits)*
  - `map.filter(m: &Map(k, v), pred: fn(&k, &v) -> Bool) -> Map(k, v)` *(requires `k` and `v` to be `Clone`)*
  - `map.map_values(m: &Map(k, v), f: fn(&k, &v) -> b) -> Map(k, b)` *(requires `k` to be `Clone`; pre-sized to `m`'s length)*
  - `map.retain(m: mut Map(k, v), pred: fn(&k, &v) -> Bool) -> Nil` *(in-place tombstone removal dropping non-matching keys and values)*
  - `map.fold(m: &Map(k, v), init: b, f: fn(b, &k, &v) -> b) -> b`
  - `map.count(m: &Map(k, v), pred: fn(&k, &v) -> Bool) -> Int`
  - `map.update(m: mut Map(k, v), key: k, default: v, f: fn(v) -> v) -> Nil` *(single-lookup read-modify-write: inserts `default` if absent, otherwise updates existing value via `f` without double hashing)*
  - `map.with(m: &Map(k, v), key: &k, f: fn(&v) -> b) -> Option(b)` *(borrows present entry zero-copy as `&v`)*
  - `map.with_mut(m: mut Map(k, v), key: &k, f: fn(mut v) -> b) -> Option(b)` *(mutates present entry in place via `mut v`)*
- **Generational Pools (`pool`)**:
  - `pool.new() -> Pool(a)`
  - `pool.with_capacity(cap: Int) -> Pool(a)`
  - `pool.insert(p: mut Pool(a), item: a) -> Handle(a)`
  - `pool.remove(p: mut Pool(a), h: Handle(a)) -> Option(a)`
  - `pool.contains(p: &Pool(a), h: Handle(a)) -> Bool`
  - `pool.get(p: &Pool(a), h: Handle(a)) -> Option(a)` *(requires `a` to be `Copy`)*
  - `pool.get_clone(p: &Pool(a), h: Handle(a)) -> Option(a)` *(works for any `a`)*
  - `pool.set(p: mut Pool(a), h: Handle(a), item: a) -> Bool` *(returns `False` and drops `item` if `h` is stale)*
  - `pool.len(p: &Pool(a)) -> Int`
  - `pool.is_empty(p: &Pool(a)) -> Bool`
  - `pool.handles(p: &Pool(a)) -> Vec(Handle(a))`
  - `pool.clear(p: mut Pool(a)) -> Nil`
- **Arenas (`arena`)**:
  - `arena.new() -> Arena` *(growable bump arena with 64 KiB default slab size)*
  - `arena.with_capacity(bytes: Int) -> Arena` *(growable arena pre-sized to `bytes`)*
  - `arena.fixed(bytes: Int) -> Arena` *(fixed-budget zero-growth arena of `bytes`)*
  - `arena.alloc(a: mut Arena, val: a) -> ArenaRef(a)`
  - `arena.try_alloc(a: mut Arena, val: a) -> Option(ArenaRef(a))` *(returns `None` and drops `val` if fixed capacity is exceeded)*
  - `arena.get(a: &Arena, r: ArenaRef(a)) -> Option(a)` *(requires `a` to be `Copy`)*
  - `arena.get_clone(a: &Arena, r: ArenaRef(a)) -> Option(a)` *(works for any `a`)*
  - `arena.set(a: mut Arena, r: ArenaRef(a), val: a) -> Bool` *(returns `False` and drops `val` if `r` is stale)*
  - `arena.contains(a: &Arena, r: ArenaRef(a)) -> Bool`
  - `arena.alloc_slice(a: mut Arena, xs: Slice(a)) -> ArenaSlice(a)` *(accepts `&Vec`/`&[T; N]` coercions)*
  - `arena.try_alloc_slice(a: mut Arena, xs: Slice(a)) -> Option(ArenaSlice(a))`
  - `arena.alloc_repeat(a: mut Arena, val: a, len: Int) -> ArenaSlice(a)` *(requires `a` to be `Copy`)*
  - `arena.try_alloc_repeat(a: mut Arena, val: a, len: Int) -> Option(ArenaSlice(a))` *(requires `a` to be `Copy`)*
  - `arena.slice(a: &Arena, s: ArenaSlice(a)) -> Slice(a)` *(zero-copy view; freezes `a` while live)*
  - `arena.slice_len(a: &Arena, s: ArenaSlice(a)) -> Int`
  - `arena.slice_get(a: &Arena, s: ArenaSlice(a), idx: Int) -> Option(a)` *(requires `a` to be `Copy`)*
  - `arena.slice_get_clone(a: &Arena, s: ArenaSlice(a), idx: Int) -> Option(a)`
  - `arena.slice_set(a: mut Arena, s: ArenaSlice(a), idx: Int, val: a) -> Bool` *(returns `False` and drops `val` if `s` is stale or `idx` is out of bounds)*
  - `arena.alloc_str(a: mut Arena, s: StrView) -> ArenaStr` *(accepts `"lit"` / `&String` coercions)*
  - `arena.try_alloc_str(a: mut Arena, s: StrView) -> Option(ArenaStr)`
  - `arena.concat_str(a: mut Arena, left: StrView, right: StrView) -> ArenaStr`
  - `arena.str(a: &Arena, s: ArenaStr) -> StrView` *(zero-copy view; freezes `a` while live)*
  - `arena.mark(a: mut Arena) -> ArenaMark`
  - `arena.rewind(a: mut Arena, mark: ArenaMark) -> Nil` *(runs Move drops back to `mark`, reclaims bump offset, and invalidates inner scope handles)*
  - `arena.scope(a: mut Arena, f: fn(mut Arena) -> b) -> b` *(marks `a`, runs `f`, rewinds `a`, and returns `b`)*
  - `arena.reset(a: mut Arena) -> Nil` *(runs Move drops and resets offsets while keeping allocated slabs warm)*
  - `arena.clear(a: mut Arena) -> Nil` *(runs Move drops, resets offsets, and releases overflow slabs beyond the first chunk)*
  - `arena.bytes_used(a: &Arena) -> Int`
  - `arena.bytes_allocated(a: &Arena) -> Int`
  - `arena.chunk_count(a: &Arena) -> Int`
- **Boxes (`box`)**:
  - `box.new(val: a) -> Box(a)`
  - `box.unbox(b: Box(a)) -> a`
- **Strings (`str`) & `<>`**:
  - `a <> b -> String` (accepts `String`, `&String`, or `StrView` without moving variables)
  - `str.len(s: StrView) -> Int`
  - `str.is_empty(s: StrView) -> Bool`
  - `str.concat(a: StrView, b: StrView) -> String`
  - `str.eq(a: StrView, b: StrView) -> Bool`
  - `str.starts_with(s: StrView, prefix: StrView) -> Bool`
  - `str.ends_with(s: StrView, suffix: StrView) -> Bool`
  - `str.push(s: mut String, suffix: StrView) -> Nil`
  - `str.byte_at(s: StrView, idx: Int) -> Option(Int)`
  - `str.push_byte(s: mut String, b: Int) -> Nil`
  - `str.count_byte(s: StrView, b: Int) -> Int`
  - `str.count(s: StrView, needle: StrView) -> Int` *(counts non-overlapping occurrences; empty `needle` returns `0`)*
  - `str.find_byte(s: StrView, b: Int, from: Int = 0) -> Option(Int)`
  - `str.find_sub(s: StrView, needle: StrView, from: Int) -> Option(Int)`
  - `str.find(s: StrView, needle: StrView, from: Int = 0) -> Option(Int)`
  - `str.rfind_byte(s: StrView, b: Int) -> Option(Int)`
  - `str.rfind_sub(s: StrView, needle: StrView) -> Option(Int)`
  - `str.rfind(s: StrView, needle: StrView) -> Option(Int)`
  - `str.to_lower(s: StrView) -> String`
  - `str.to_upper(s: StrView) -> String`
  - `str.contains(s: StrView, needle: StrView) -> Bool`
  - `str.replace(s: StrView, from: StrView, to: StrView) -> String`
  - `str.cmp(a: StrView, b: StrView) -> Int` *(lexicographic byte order: `-1`, `0` or `1`; usable in `vec.sort_by`)*
  - `str.trim(s: StrView) -> StrView` *(zero-copy view without leading and trailing ASCII whitespace)*
  - `str.trim_start(s: StrView) -> StrView`
  - `str.trim_end(s: StrView) -> StrView`
  - `str.strip_prefix(s: StrView, prefix: StrView) -> StrView`
  - `str.strip_suffix(s: StrView, suffix: StrView) -> StrView`
  - `str.repeat(s: StrView, count: Int) -> String`
  - `str.join(parts: Slice(String), sep: StrView) -> String` *(accepts `&Vec(String)` / `&[String; N]` coercions)*
  - `str.split(s: StrView, sep: StrView) -> Vec(String)` *(keeps empty parts; an empty `sep` returns the whole string as one part)*
  - `str.lines(s: StrView) -> Vec(String)` *(splits on `\n`, strips a trailing `\r`, no final empty line; `""` yields no lines)*
  - `str.each_split(s: StrView, sep: StrView, f: fn(StrView) -> Nil) -> Nil` *(zero-allocation iteration over split parts as `StrView`)*
  - `str.each_line(s: StrView, f: fn(StrView) -> Nil) -> Nil` *(zero-allocation iteration over lines as `StrView`)*
  - `str.with_capacity(cap: Int) -> String`
  - `str.push_int(s: mut String, n: Int) -> Nil`
  - `str.push_u64(s: mut String, n: U64) -> Nil`
  - `str.push_float(s: mut String, f: Float) -> Nil`
  - `str.push_repeat(s: mut String, b: Int, count: Int) -> Nil`
  - `str.as_view(s: &String) -> StrView`
  - `str.view(s: StrView, start: Int, end: Int) -> StrView`
  - `str.slice(s: StrView, start: Int, end: Int) -> StrView` *(alias for `str.view`)*
  - `str.to_string(s: StrView) -> String`
  - `str.clear(s: mut String) -> Nil` *(clears length to `0` while keeping allocated capacity)*
  - `str.reserve(s: mut String, additional: Int) -> Nil`
  - `str.capacity(s: &String) -> Int`
- **Bitwise operations (`bit`)**:
  - `bit.and(a: T, b: T) -> T` *(for any integer type `T`)*
  - `bit.or(a: T, b: T) -> T` *(for any integer type `T`)*
  - `bit.xor(a: T, b: T) -> T` *(for any integer type `T`)*
  - `bit.not(a: T) -> T` *(for any integer type `T`)*
  - `bit.shl(a: T, shift: S) -> T` *(integer shift left; panics on negative or out-of-range `shift`)*
  - `bit.shr(a: T, shift: S) -> T` *(integer shift right; panics on negative or out-of-range `shift`)*
  - `bit.wrapping_add(a: T, b: T) -> T`, `bit.wrapping_sub(a: T, b: T) -> T`, `bit.wrapping_mul(a: T, b: T) -> T` *(for any integer type `T`; two's-complement wraparound with no overflow panic, in checked, `--release`, and `const` contexts; useful for hashes, encoders, and PRNGs)*
- **Conversions & Numeric Parsers (`int`, `u64`, `float`, `bool`)**:
  - Explicit numeric conversions: `i8(x)`, `i16(x)`, `i32(x)`, `i64(x)`, `int(x)`, `u8(x)`, `byte(x)`, `u16(x)`, `u32(x)`, `u64(x)`, `f32(x)`, `f64(x)`, `float(x)` (accept any numeric type, including via `|>`)
  - `int.to_string(n: Int) -> String`
  - `int.to_float(n: Int) -> Float`
  - `int.min(a: Int, b: Int) -> Int`, `int.max(a: Int, b: Int) -> Int`, `int.abs(n: Int) -> Int`, `int.clamp(x: Int, lo: Int, hi: Int) -> Int`
  - `float.to_string(f: Float) -> String`
  - `float.format(f: Float, decimals: Int) -> String`
  - `float.min(a: Float, b: Float) -> Float`, `float.max(a: Float, b: Float) -> Float`, `float.abs(x: Float) -> Float`, `float.clamp(x: Float, lo: Float, hi: Float) -> Float`, `float.sqrt(x: Float) -> Float`
  - `bool.to_string(b: Bool) -> String`
  - `int.parse(s: StrView) -> Result(Int, String)`
  - `int.parse_hex(s: StrView) -> Result(Int, String)`
  - `int.parse_radix(s: StrView, radix: Int) -> Result(Int, String)`
  - `u64.to_string(n: U64) -> String`
  - `u64.parse(s: StrView) -> Result(U64, String)`
  - `u64.parse_hex(s: StrView) -> Result(U64, String)`
  - `u64.parse_radix(s: StrView, radix: Int) -> Result(U64, String)`
  - `float.parse(s: StrView) -> Result(Float, String)`
- **Option & Result (`option`, `result`)**:
  - `option.is_some(opt: &Option(a)) -> Bool`
  - `option.is_none(opt: &Option(a)) -> Bool`
  - `option.take(opt: mut Option(a)) -> Option(a)` *(replaces `*opt` with `None` and returns the previous value)*
  - `option.unwrap_or(opt: Option(a), default: a) -> a` *(drops `default` if `opt` is `Some`)*
  - `option.map(opt: Option(a), f: fn(a) -> b) -> Option(b)`
  - `option.and_then(opt: Option(a), f: fn(a) -> Option(b)) -> Option(b)`
  - `option.or_else(opt: Option(a), f: fn() -> Option(a)) -> Option(a)`
  - `option.unwrap_or_else(opt: Option(a), f: fn() -> a) -> a`
  - `option.ok_or(opt: Option(a), err: e) -> Result(a, e)` *(drops unused `err` if `opt` is `Some`)*
  - `option.ok_or_else(opt: Option(a), f: fn() -> e) -> Result(a, e)`
  - `result.is_ok(res: &Result(ok, err)) -> Bool`
  - `result.is_err(res: &Result(ok, err)) -> Bool`
  - `result.unwrap_or(res: Result(ok, err), default: ok) -> ok` *(drops unused `default` or `Err` payload)*
  - `result.ok(res: Result(ok, err)) -> Option(ok)` *(drops `Err` payload if `Err`)*
  - `result.err(res: Result(ok, err)) -> Option(err)` *(drops `Ok` payload if `Ok`)*
  - `result.map(res: Result(ok, err), f: fn(ok) -> b) -> Result(b, err)`
  - `result.map_err(res: Result(ok, err), f: fn(err) -> e2) -> Result(ok, e2)`
  - `result.and_then(res: Result(ok, err), f: fn(ok) -> Result(b, err)) -> Result(b, err)`
  - `result.unwrap_or_else(res: Result(ok, err), f: fn(err) -> ok) -> ok`
- **Concurrency (`spawn`, `thread`, `chan`, `mutex`, `wg`)**:
  - `spawn { ... } -> Thread(a)`: launches a native POSIX OS thread (`pthread`), capturing `Copy` values by copy, outer `&` borrows by reference inside `thread.scope`, and other owned Move values by move.
  - `spawn clone(a, b) { ... }` / `spawn f(args)` / `spawn clone(a, b) f(args)`: ergonomic sugar that clones listed handles (`a`, `b`, ...) into local bindings before moving them into the thread and/or spawns a single function call (`spawn clone(&x)` disambiguates cleanly as a call expression).
  - `thread.scope { ... }`: structured concurrency block freezing outer variables against mutation/moves while allowing `spawn` inside it to borrow outer variables by shared `&T` reference without cloning; `Thread` handles cannot escape a `thread.scope`.
  - `thread.join(t: Thread(a)) -> a`
  - `thread.cpu_count() -> Int`
  - `chan.new(capacity: Int) -> Chan(a)`
  - `chan.unbounded() -> Chan(a)`
  - `chan.send(c: &Chan(a), val: a) -> Bool` *(moves `val`; returns `False` if closed)*
  - `chan.recv(c: &Chan(a)) -> Option(a)` *(returns `None` when closed and empty)*
  - `chan.close(c: &Chan(a)) -> Nil`
  - `mutex.new(val: a) -> Mutex(a)`
  - `mutex.with(m: &Mutex(a), f: fn(mut a) -> b) -> b` *(acquires the mutex lock for the duration of `f` and returns `f`'s result; `a` and `b` cannot be second-class views or closures)*
  - `mutex.try_with(m: &Mutex(a), f: fn(mut a) -> b) -> Option(b)` *(attempts non-blocking trylock, running `f` and returning `Some(res)` if uncontended or `None` if already locked)*
  - `mutex.get(m: &Mutex(a)) -> a` *(requires `a` to be `Copy`)*
  - `mutex.get_clone(m: &Mutex(a)) -> a` *(clones under the lock for any `a`)*
  - `mutex.set(m: &Mutex(a), val: a) -> Nil` *(replaces the guarded value and drops the old value outside the lock)*
  - `mutex.replace(m: &Mutex(a), val: a) -> a` *(swaps `val` in under the lock and returns the previous value without cloning)*
  - `wg.new() -> WaitGroup`
  - `wg.add(w: &WaitGroup, delta: Int) -> Nil`
  - `wg.done(w: &WaitGroup) -> Nil`
  - `wg.wait(w: &WaitGroup) -> Nil`
- **C FFI Helpers (`ffi`)**:
  - `ffi.null() -> a` *(returns `NULL` for `RawPtr`, `CStr`, or an `extern type`)*
  - `ffi.is_null(p: a) -> Bool` *(checks `p == NULL` for `RawPtr`, `CStr`, or an `extern type`)*
  - `ffi.to_raw(p: a) -> RawPtr` *(casts `RawPtr`, `CStr`, or an `extern type` to `RawPtr`)*
  - `ffi.from_raw(p: RawPtr) -> a` *(casts `RawPtr` to `RawPtr`, `CStr`, or an `extern type`)*
  - `ffi.ptr_add(p: RawPtr, offset: Int) -> RawPtr` *(byte-offset pointer arithmetic; panics on non-zero offset from `NULL`)*
  - `ffi.ptr_to_u64(p: RawPtr) -> U64` / `ffi.u64_to_ptr(addr: U64) -> RawPtr`
  - `ffi.as_cstr(s: &String) -> CStr` *(borrows a `String`'s NUL-terminated buffer as `CStr`)*
  - `ffi.cstr_len(s: CStr) -> Int` / `ffi.cstr_to_string(s: CStr) -> String` *(panics on `NULL`)*
  - `ffi.bytes_to_string(p: RawPtr, len: Int) -> String` *(copies `len` bytes into an owned `String`; panics on negative length or `NULL` with `len > 0`)*
  - `ffi.vec_ptr(v: &Vec(a)) -> RawPtr` / `ffi.vec_mut_ptr(v: mut Vec(a)) -> RawPtr`
  - `ffi.slice_ptr(s: Slice(a)) -> RawPtr` / `ffi.str_ptr(s: StrView) -> RawPtr` / `ffi.str_mut_ptr(s: mut String) -> RawPtr`
  - `ffi.vec_set_len(v: mut Vec(a), new_len: Int) -> Nil` *(requires `a: Copy`; panics if `new_len < 0` or `new_len > vec.capacity(&v)`)*
  - `ffi.str_set_len(s: mut String, new_len: Int) -> Nil` *(panics if `new_len < 0` or `new_len > 0 && new_len >= cap`; writes trailing NUL byte when `data != NULL`)*
  - `ffi.read(p: RawPtr) -> a` / `ffi.write(p: RawPtr, val: a) -> Nil` *(unaligned-safe `memcpy` load/store for FFI value types; panics on `NULL`)*

---

## 6.1 Runtime Behavior (Verified)

- **Panics**: bounds violations, integer overflow, division/modulo by zero, `bit.shl`/`bit.shr` range errors, and failed `assert`/`assert_eq`/`assert_ne` print a message to stderr (`elephant panic: <reason>` or `assertion failed at <file>:<line>: <msg>`) and exit with status `1`. There is no unwinding: pending `defer` actions and RAII drops do **not** run on a panic.
- **Integer overflow** panics for every integer type in both `--checked` and `--release`; `--release` only removes checks the compiler proves unnecessary, so it never wraps silently.
- **Floats** follow IEEE-754: `NaN == NaN` is `False`. `Float` and `F32` are not `Map` keys. String interpolation and `float.to_string` use `%g` formatting (6 significant digits, `1.0` prints `1`, `1.0 / 3.0` prints `0.333333`); use `float.format(f, decimals)` for fixed precision.
- **Strings are byte buffers.** `str.len` counts bytes (`str.len("é")` is `2`), `s[i]` yields the byte, and `std:char` helpers are ASCII-only. There is no character or grapheme type.
- **`Never`** is the bottom type of diverging expressions (`break`, `continue`, `return`, break-free `while True` loops, calls to `-> Never` functions such as `os.exit` from `std:os`). It can be written in type annotations (e.g., `fn fail() -> Never`, `Result(Int, Never)`), coerces to any expected expression type, and requires a `-> Never` function body to diverge on all paths.

---

## 6.2 Standard Library (`std:*`)

OS, runtime utility, math, collection, encoding, and networking modules live in flat packages under `std/<pkg>/`, written in Elephant (with C FFI header shims where OS/libc access is needed) and imported via `import "std:<pkg>"`:

- **`std:char`** — ASCII byte predicates (`is_alpha`, `is_digit`, `is_alnum`, `is_hex_digit`, `is_whitespace`, `is_upper`, `is_lower`, `is_ascii`, `is_printable`, `is_control`), case conversions (`to_lower`, `to_upper`), `hex_value(b: Int) -> Option(Int)`.
- **`std:path`** — pure-Elephant path manipulation (`is_abs`, `join`, `dirname`, `basename`, `stem`, `ext`, `normalize`, `has_ext`, `with_ext`, `components`); all string-returning helpers return owned `String`.
- **`std:time`** — wall-clock and monotonic clocks (`now_secs`, `now_ms`, `now_ns`, `monotonic_ns`, `monotonic_secs`, `sleep_ms`, `sleep_secs`), `Instant` stopwatch (`instant_now`, `elapsed_ns`, `elapsed_ms`, `elapsed_secs`), and UTC `DateTime` calendar formatting/parsing (`from_unix_secs`, `from_unix_ns`, `to_unix_secs`, `utc_now`, `format_rfc3339`, `parse_rfc3339`).
- **`std:io`** — stdio helpers (`println`, `print`, `eprint`, `eprintln`, `flush`, `eflush`, `read_line`, `read_all_stdin`, `println_int`).
- **`std:fs`** — filesystem operations (`DirEntry(name, is_dir)`, `FileMeta(dev, ino, size, mtime_sec, mtime_nsec)`, `read_file`, `read_file_into` (direct zero-copy read into reusable `String`), `read_bytes`, `read_bytes_into` (direct zero-copy read into reusable `Vec(U8)`), `write_file`, `write_bytes`, `append_file`, `exists`, `is_dir`, `is_file`, `is_real_dir`, `file_size`, `file_meta`, `list_dir`, `read_dir`, `mkdir`, `mkdir_all`, `remove`, `remove_all`, `rename`, `copy`, `canonicalize`), symlinks (`symlink`, `read_link`, `is_symlink`), and streaming `File` handles (`SEEK_SET`/`CUR`/`END`, `open_read`, `open_write`, `open_append`, `file_read`, `file_write`, `file_write_all`, `file_seek`, `file_sync`, `file_close`).
- **`std:os`** — process and environment utilities (`CmdOutput(status, stdout, stderr)`, `EnvVar(name, value)`, `Command(program, args)`, `cmd`, `arg`, `args_from`, `run`, `output`, `args`, `exec`, `exec_capture`, `env_get`, `env_set`, `env_remove`, `env_all`, `home_dir`, `cwd`, `set_cwd`, `temp_dir`, `pid`, `exit(code: Int) -> Never`).
- **`std:math`** — `<math.h>` wrappers, IEEE-754 bitcasts (`f64_to_bits`, `f64_from_bits`, `f32_to_bits`, `f32_from_bits`), and constants (`PI`, `TAU`, `E`, `SQRT_2`, `LN_2`, `LN_10`, `FRAC_PI_2`, `FRAC_PI_4`, `inf`, `neg_inf`, `nan`, `sin`/`cos`/`tan`/`asin`/`acos`/`atan`/`atan2`/`sinh`/`cosh`/`tanh`, `exp`/`exp2`/`ln`/`log2`/`log10`/`pow`/`sqrt`/`cbrt`/`hypot`, `floor`/`ceil`/`round`/`trunc`/`fract`/`fmod`, `is_nan`/`is_inf`/`is_finite`, `copysign`, `sign`, `lerp`, `approx_eq`, `deg_to_rad`, `rad_to_deg`, `gcd`, `lcm`).
- **`std:rand`** — deterministic `Copy` `Rng` (xoshiro256** seeded via SplitMix64 or OS `/dev/urandom`): `from_seed`, `from_os`, `next_u64`, `next_int`, `int_range`, `float_01`, `float_range`, `bool`, `chance`, `shuffle`, `choose`, `choose_clone`.
- **`std:sort`** — sorting and search algorithms (`sort_ints`, `sort_floats`, `sort_strings`, `is_sorted_by`, `is_sorted_ints`, `lower_bound_by`, `upper_bound_by`, `binary_search_by`, `binary_search_int`, `dedup_sorted`).
- **`std:set`** — generic hash set `Set(a)` backed by `Map(a, Nil)` (`new`, `with_capacity`, `insert`, `remove`, `contains`, `len`, `is_empty`, `clear`, `to_vec`, `from_slice`, `each`, `union`, `intersection`, `difference`, `is_subset`).
- **`std:deque`** — double-ended ring buffer `Deque(a)` (`new`, `with_capacity`, `len`, `is_empty`, `push_front`, `push_back`, `pop_front`, `pop_back`, `get`, `front`, `back`, `clear`, `to_vec`).
- **`std:heap`** — binary heap / priority queue `Heap(a)` (`new`, `with_capacity`, `len`, `is_empty`, `clear`, `peek`, `push_by`, `pop_by`, `from_vec_by`, `push_min`/`pop_min`, `push_max`/`pop_max`).
- **`std:bytes`** — byte-slice helpers (`from_str`, `to_string`, `eq` (`memcmp`), `starts_with`, `ends_with`, `count_byte` (`memchr`), `find_byte` (`memchr`), `find_sub` (`memchr`/`memcmp`), `index_of`), endianness readers/writers (`read_u16/u32/u64_{le,be}`, `push_u16/u32/u64_{le,be}`), `hex_encode`/`hex_decode`, `base64_encode`/`base64_decode`.
- **`std:utf8`** — strict RFC 3629 UTF-8 codec (`DecodedChar(codepoint, width)`, `decode_at`, `is_valid`, `is_valid_bytes`, `char_count`, `push_char`, `encode_char`, `codepoints`, `from_codepoints`, `is_char_boundary`, `truncate_chars`).
- **`std:fmt`** — formatting utilities (`pad_left`, `pad_right`, `center`, `int_radix`/`int_radix_upper`/`int_hex`/`int_hex_upper`/`int_bin`/`int_oct`, `u64_hex`, `int_commas`, `human_bytes`, `indent`, `dedent`, `wrap`).
- **`std:log`** — structured leveled logger (`Level`: `Debug`/`Info`/`Warn`/`Error`; `Logger`; `level_rank`, `level_name`, `new`, `with_prefix`, `enabled`, `format_entry`, `log`, `dbg`, `info`, `warn`, `error`).
- **`std:hash`** — checksums, digests, and MACs (`fnv1a_64`, `fnv1a_64_str`, `crc32`, `crc32_str`, `sha256`, `sha256_str`, `sha256_hex`, `sha256_str_hex`, `hmac_sha256`, `hmac_sha256_str`, `hmac_sha256_hex`, `hmac_sha256_str_hex`).
- **`std:uuid`** — RFC 4122 / 9562 UUIDs (`Uuid`, `nil_uuid`, `v4`, `v4_os`, `v7`, `v7_os`, `version`, `to_string`, `parse`).
- **`std:json`** — strict RFC 8259 JSON parser and serializer (`Json` ADT with `JsonField`, `parse` with `\uXXXX`/surrogate-pair decoding and 256-depth limit, `stringify`, `stringify_pretty`, `is_null`/`as_bool`/`as_num`/`as_int`/`as_str`/`get_field`/`get_index`).
- **`std:csv`** — RFC 4180 CSV parser and serializer (`parse`, `parse_with_delim`, `stringify_row`, `stringify_row_with_delim`, `stringify`, `stringify_with_delim`).
- **`std:toml`** — TOML parser (`TomlField`, `TomlValue`, `parse` supporting tables, dotted keys, basic/literal strings, underscores/hex/oct/bin ints, floats, arrays, inline tables, `#` comments, `get`, `get_path`, `as_str`/`as_int`/`as_float`/`as_bool`/`as_arr`/`as_table`).
- **`std:args`** — CLI flag parser (`FlagSpec`, `ParsedArgs`, `flag_bool`, `flag_str`, `parse`, `get_bool`, `get_str`, `get_int`, `format_usage`).
- **`std:url`** — RFC 3986 URL parser, encoder, and query-string helpers (`Url`, `QueryParam`, `percent_encode`, `percent_decode`, `parse_query`, `encode_query`, `query_get`, `parse`, `to_string`).
- **`std:regex`** — Thompson NFA regular expressions (`Match`, `Regex`, `compile`, `is_match`, `find`, `find_all`, `replace`, `replace_all`, `split` with linear-time worst-case execution).
- **`std:net`** — POSIX TCP and UDP sockets (`TcpListener`, `TcpStream`, `UdpSocket`, `UdpPacket`; `tcp_listen`, `tcp_local_port`, `tcp_accept`, `tcp_connect`, `tcp_read`, `tcp_read_exact`, `tcp_write`, `tcp_write_all`, `tcp_set_timeout_ms`, `tcp_close`, `tcp_listener_close`, `udp_bind`, `udp_local_port`, `udp_send_to`, `udp_recv_from`, `udp_set_timeout_ms`, `udp_close`).
- **`std:http`** — HTTP/1.1 client & server primitives (`Header`, `Request`, `Response`, `status_reason`, `header_get`, `format_request`, `format_response`, `read_request`, `read_response`, `response_text`, `response_json`, `send_response`, `request`, `get`, with `Content-Length` and chunked transfer encoding).

---

## 7. Compilation Model (C11)

1. **Monomorphization**: Generic functions and ADTs (`Vec(Int)`, `Tree(Int)`, etc.) are specialized for every concrete type instantiation reachable from `main`.
2. **Value Layout**:
   - `Owned T` passes by value (`T`); callee takes ownership and drops it.
   - `&T` compiles to `const T*`.
   - `mut T` compiles to `T*`.
   - `Box(T)` compiles to `T*` (heap-allocated).
   - Multi-variant ADTs compile to tagged structs (`struct { int tag; union { ... } data; }`).
3. **Standalone Binary & Build Modes**: Generated C11 + inline runtime (`elephant_rt.h`) is compiled with `cc -std=c11 -pthread` (`-O0` for default `--checked` dev/test builds, `-O1` for `--asan`, and `-O2` for `--release`).
   - `--checked` *(default)*: checks signed/unsigned integer overflow (for every sized integer type, including `U8` and `I32`), division/modulo by zero, and all array/Vec/Slice/String/StrView bounds at runtime.
   - `--release`: elides runtime bounds checks (`for i in 0..<vec.len(&v)`, provably in-bounds array indices) and integer arithmetic overflow checks wherever value ranges/bounds can be statically proven safe (e.g. non-mutated `Vec` loops and bounded constants), while keeping safety checks where static proof does not hold.

---

## 8. Packages & Imports (Odin-Style)

Elephant uses Odin's directory-as-package model:
- **Directory = Package**: Every `.elph` file inside the same directory belongs to the same package, shares a single namespace, and can reference package-private `fn` and `type` declarations across files without imports.
- **Visibility**:
  - `pub fn` and `pub type` are exported to external importers.
  - `fn` and `type` (without `pub`) are package-private.
- **Import syntax**:
  ```gleam
  import "lexer"                  // resolves ./lexer/ with default alias `lexer`
  import p "compiler/parser"      // custom alias `p`
  import "std:fs"                 // standard library package (default alias `fs`), searched in $ELEPHANT_ROOT/std/<pkg>, <exe_dir>/std/<pkg>, and ./std/<pkg>; rejects empty, absolute, or `..` subpaths
  ```
- **Qualified access**: Imported functions, types, and constructors are referenced via their package alias (`lexer.tokenize(&src)`, `p.Node(v, l, r)`).
- **Acyclic imports**: Cyclic package imports are rejected at compile time.
- **CLI modes**:
  - `elephant check <file.elph | dir> [--allow-ffi]` typechecks and borrowchecks only.
  - `elephant build <file.elph | dir> [-o <out>] [--emit-c] [--checked | --release] [--asan] [--allow-ffi] [-I <dir>] [-L <dir>] [-l <lib>]` produces a native binary (or the generated C with `--emit-c`).
  - `elephant run <file.elph | dir> [--checked | --release] [--asan] [--allow-ffi] [-I <dir>] [-L <dir>] [-l <lib>] [-- <args>...]` builds and runs, forwarding arguments after `--`.
  - Build cache & concurrency: `ELEPHANT_CACHE_DIR` sets the cache directory used for content-hashed C `.o` shards, runtime archives, and whole-binary `run`/`test` caching (`bin_cache/`); `ELEPHANT_NO_CACHE` disables caching; `ELEPHANT_JOBS` overrides the C shard compiler worker count (defaulting to physical cores for `--release` `-O2` builds and logical cores up to 16 for `-O0`/`-O1`).
  - `elephant run file.elph` compiles a single standalone file.
  - `elephant run ./dir` compiles all `.elph` files in `./dir/` as the root package and resolves imported package directories.
  - `elephant test [file.elph | dir] [--asan] [--all] [--checked | --release] [--allow-ffi] [--no-capture] [--filter <pattern>] [-I <dir>] [-L <dir>] [-l <lib>]` compiles and executes `test "name" { ... }` blocks in isolated child processes (`fork()`) without requiring a `main` function (`--all` also runs tests in imported packages; `--asan` enables AddressSanitizer leak/race verification).

### 8.1 C FFI (`extern`)

Elephant interfaces directly with C11 libraries without `unsafe` blocks (`extern` declarations mark the FFI boundary, typically wrapped in safe `.elph` packages). Non-`std:*` user packages are **default-safe**: `extern` declarations (`extern include`, `extern link`, `extern source`, `extern type`, `extern fn`) and all `ffi.*` built-ins are rejected unless `--allow-ffi` is passed on `check`/`build`/`run`/`test`. Standard library packages (`std:*`) remain trusted.

- **Headers, Libraries, and C Shims** *(package-private; `pub` rejected)*:
  - `extern include "<header.h>"` emits `#include <header.h>`; `extern include "./local.h"` resolves relative to the declaring `.elph` file (and participates in sharded `.o` cache hashing); bare `"foo.h"` checks relative to the file first and otherwise emits `#include "foo.h"` for `-I` search paths.
  - `extern link "sqlite3"` passes `-lsqlite3`; `extern link "./libfoo.a"` (paths starting with `./`, `../`, `/` or ending in `.a`/`.so`/`.o`) passes the resolved archive/object path to the linker.
  - `extern source "./shim.c"` resolves relative to the declaring `.elph` file, compiles it with `-std=c11` (without `-Werror`), and links it into the final binary.
- **Opaque C Handle Types (`extern type`)**:
  - `[pub] extern type Db [= "sqlite3"]` defines a nominal `Copy` opaque pointer handle (`typedef <c_name>* El_Extern__<Name>;`, supporting `==`, `!=`, `Map` hashing, `clone`, `debug`, and `ffi.null()`/`ffi.is_null()`).
- **Foreign Functions (`extern fn`)**:
  - `[pub] extern fn open_db(path: CStr, out: mut Db) -> I32 = "sqlite3_open"` (optional `= "c_symbol"` defaults to the Elephant name; omitted `-> Ret` defaults to `Nil`).
  - Allowed parameter types (by value, `&T`, or `mut T` out-pointer): numeric primitives (`Int`/`I64`, `I8`–`U64`, `Float`/`F64`, `F32`), `Bool`, `RawPtr`, `CStr`, and `extern type`. Return types also allow `Nil` and `Never` (both emitted as C `void`). Generic type parameters and parameter default values are disallowed.
  - Packages without `extern include` emit guarded `extern` prototypes; packages with `extern include` rely on the included headers for declarations.

---

## 9. Built-in `test` Blocks

Top-level `test "name" { ... }` blocks declare unit tests inside any `.elph` file (including standalone library files without `main` or test files inside a package directory):
- A `test` block takes a non-empty plain string literal name, cannot be marked `pub`, and its body must evaluate to `Nil`.
- Test blocks inside the same package share full access to package-private functions, constants, and types. During `check`, `build`, and `run`, `*_test.elph` files and `test` blocks are skipped (unless a `*_test.elph` file is passed directly to `elephant check`). During `elephant test`, imported packages' `*_test.elph` files are skipped unless `--all` is passed.
- Tests are omitted from normal `elephant build` / `elephant run` binaries and run only via `elephant test`.
- Each test runs in its own forked child process so a failing `assert` / `assert_eq` / `assert_ne` reports its failure without aborting remaining tests.

---

## 10. Patterns: Keeping References Out of Structs

Because Elephant forbids storing `&T`, `mut T`, `StrView`, or `Slice(a)` inside structs, containers, tuples, `Option`/`Result`, or returning `&T`/`mut T`, there are no lifetime annotations (`'a`). Named user functions may return bare `StrView`/`Slice(a)` directly; for everything else, use these five idiomatic patterns instead:

1. **Owning struct + per-call `mut` / `&` borrow** *(parsers, VMs, state machines)*:
   - Store the owned `String` or `Vec` in the struct and pass `mut p` / `&p` to helper functions (`Parser(src: String, pos: Int)` in `examples/calc.elph`, `Vm(stack: Vec(Int), pc: Int, steps: Int)` in `examples/stack_vm.elph`).
   - Inside left-associative loops, move and reassign directly (`lhs = Bin(op, box.new(lhs), box.new(rhs))`) without dummy `mem.replace` placeholders.

2. **Cursor / index struct + borrowed data passed per call** *(lexers, scanners, large shared buffers)*:
   - Keep only `Copy` offsets or indices in the struct (`Cursor(pos: Int, line: Int)`) and pass the input view on each call (`next_token(src: StrView, cur: mut Cursor) -> Token`).
   - Works with zero allocation even for large borrowed buffers (`examples/ckw/scanner.elph`).

3. **Internal iteration over second-class closures** *(transformations, searches, splitting)*:
   - Instead of returning a borrowing iterator struct, pass a non-escaping closure into `&v |> vec.filter(...) |> vec.map(...)`, `vec.fold`, `vec.each`, `vec.any`, `vec.all`, `vec.find`, `vec.find_index`, `str.each_split`, or `str.each_line`.
   - Closures borrow outer locals directly (`&` or `mut`) and compile to plain monomorphized C loops with zero heap allocation.

4. **`Copy` handles paired with an owner** *(graphs, parent-linked trees, ASTs, interned strings)*:
   - Store `Handle(a)` (with `Pool(a)`) or `ArenaRef(a)` / `ArenaSlice(a)` / `ArenaStr` (with `Arena`) inside structs (`PathBatch(arena: Arena, paths: ArenaSlice(ArenaStr))` in `examples/ckw/walker.elph`, `Node` with `Handle(Node)` in `examples/graph.elph`).
   - Handles are `Copy`, generation-checked at runtime, and never dangle.

5. **Owned consuming iteration** *(pipelines, work queues)*:
   - Use `for item in items` to move owned elements out of a `Vec(a)` one by one, or `option.map` / `result.and_then` to transform owned `Option` / `Result` pipelines without intermediate cloning.
