# Elephant (`.elph`) Specification Appendix

Companion reference to [SPEC.md](SPEC.md) containing worked examples, trait matrices, drop-flag details, view-provenance propagation rules, and CLI/FFI specifics. Standard library APIs live in [STDLIB.md](STDLIB.md).

---

## Worked Examples

### Records, Mutable Bindings & Consuming Functions

```gleam
pub type User {
  User(name: String, age: Int)
}

pub type Tree(a) {
  Leaf
  Node(value: a, left: Box(Tree(a)), right: Box(Tree(a)))
}

fn birthday(u: User) -> User {
  let mut u = u
  u.age += 1
  u
}

fn read_len(v: &Vec(Int)) -> Int { vec.len(v) }
fn append_one(v: mut Vec(Int)) -> Nil { vec.push(mut v, 1) }
fn take_all(v: Vec(Int)) -> Int { vec.len(&v) }

fn grow(v: Vec(Int)) -> Vec(Int) {
  let mut v = v
  vec.push(mut v, 1)
  v
}
```

### Shadowing & Cloning

```gleam
let v = vec.new()
let v = vec.with(v, 10)

let a = vec.new() |> vec.with(1)
let b = clone(&a)
```

### Loops & Ranges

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

for item in &items {
  io.println(item)
}

for i, item in &items {
  io.println("{i}: {item}")
}

for owned in items {
  consume(owned)
}
```

*(Character literals are integers, so `'a'..='c'` prints `97`, `98`, `99`.)*

### Lifetime-Free View Returns

```gleam
fn first_word(s: StrView) -> StrView { ... }
fn find_match(items: &Vec(String), prefix: StrView) -> StrView { ... }
fn slice_head(xs: Slice(a), n: Int) -> Slice(a) {
  if n <= 0 { &[] } else { slice.sub(xs, 0, n) }
}
```

### Single-Pass State Machine (`case mut` Field-Granular Freeze)

```gleam
type State {
  Idle
  Reading
  Failed(reason: String)
}

type Machine {
  Machine(state: State, cmd: String, errs: Int)
}

fn step(m: mut Machine, b: Int) -> Nil {
  case mut m.state {
    Idle -> {
      str.push_byte(mut m.cmd, b)
      m.state = Reading
    }
    Failed(reason) -> {
      m.errs += 1
      str.clear(mut m.cmd)
      str.push_byte(mut reason, b)
    }
    Reading -> {
      m.state = Idle
    }
  }
}
```

Disjoint sibling fields (`m.cmd`, `m.errs`) remain usable inside every arm because `case mut m.state` freezes only `m.state`. Payload-less unit arms (`Idle`, `Reading`) release the freeze so `m.state = ...` is allowed directly, while arms that bind a payload (`Failed(reason)`) keep `m.state` frozen so `m.state = Idle` cannot invalidate `reason`.

### Inferred At-Most-Once Closures

```gleam
fn maybe_apply(run: Bool, f: fn() -> String) -> Option(String) {
  if run { Some(f()) } else { None }
}

fn forward(run: Bool, f: fn() -> String) -> Option(String) {
  maybe_apply(run, f)
}

fn demo() -> Option(String) {
  let msg = str.to_string("moved once")
  forward(True, fn() { msg })
}
```

Because `maybe_apply` and `forward` invoke or forward `f` at most once along every control-flow path (never in a loop or inside a reusable closure), the compiler infers `f` as single-use and allows moving `msg` into the closure body. Calling `f` twice or inside a loop keeps `f` reusable and rejects move captures.

---

## Structural Traits Matrix

| Type | `Copy` | `==` / `!=` | `Ord` (`<`, `vec.sort`) | `Map` Hash Key | `clone` |
|---|---|---|---|---|---|
| `Int`/`I8`–`U64` | Yes | Yes | Yes | Yes | Yes |
| `Float`/`F32` | Yes | Yes (IEEE-754) | Yes (IEEE-754 `<`; NaN-last `vec.sort`) | No | Yes |
| `Bool`, `Nil` | Yes | Yes | Yes | Yes | Yes |
| `RawPtr`, `CStr` | Yes | Yes | No | Yes | Yes |
| `String` | No | Yes | Yes | Yes | Yes |
| `StrView`, `Slice(a)` | View (2nd-class) | Yes | Yes | Lookup key only | No |
| `Handle(a)`, `ArenaRef`/`ArenaSlice`/`ArenaStr`/`ArenaMark` | Yes | Yes | No | Yes | Yes |
| `[T; N]` | If `T` `Copy` | If `T` `Eq` | If `T` `Ord` | If `T` `Hash` | If `T` `Clone` |
| `Vec(a)`, `Box(a)`, tuples, ADTs | ADTs/tuples: if fields `Copy` | If fields `Eq` | If fields `Ord` | If fields `Hash` | If fields `Clone` |
| `Map(k, v)`, `Pool(a)` | No | If fields `Eq` | No | `Map`: if `v` `Hash`; `Pool`: if `a` `Hash` | If fields `Clone` |
| `Arena` | No | No | No | No | No |
| `Mutex(a)`, `Chan(a)`, `WaitGroup` | No | No | No | No | Yes (shared handle) |
| `Thread(a)` | No | No | No | No | No |
| `fn(...)` (2nd-class) | No | No | No | No | No |
| `Fn(...)` (owned escaping) | No | No | No | No | Unless capturing `Arena`/`Thread` |

- `==`, `Ord` (`<`/`<=`/`>`/`>=`), and `Map` lookup operations accept optional `&` on operands without moving them.
- Inferred capabilities propagate transitively across generic calls (including mutual recursion) and fail at the instantiating call site with a note pointing at the requirement.

---

## View-Return Provenance

- **Callee rules**: returned bare `StrView` / `Slice(a)` (implicit block tail or explicit `return`) may derive only from static literals, `StrView`/`Slice` parameters, or `&`/`mut` parameters.
- **Provenance propagation**: read-only borrow provenance flows through `let` aliases, `case &x` / `case opt`, `let ... else`, and `for x in &xs` / `for x in xs`.
- **Rejected callee returns**: views borrowing local variables, owned non-view parameters (including `Copy` `[T; N]` params), temporaries, or mutable variables pinned by a pending `defer`.
- **Caller rules**: view-returning user calls reject temporary arguments (such as `id_view(&str.to_string("hi"))` or `id_slice(&[1, 2])`) and conservatively freeze the union of all borrowed/view arguments' provenances until the returned view is no longer live.
- **Boundaries**: compound types containing views (`Option(StrView)`, `Result(StrView, E)`, `(StrView, Int)`, structs, ADTs, containers, `[T; N]`), closures (`fn`/`Fn`), `spawn`, `extern fn`, `const`, and instantiating generic type parameters with views are banned.

---

## Drop Flags & Control-Flow Corner Cases

- **Conditional moves**: moving a variable in only one arm of `case`/`if` or short-circuit `&&`/`||` introduces a compiler drop flag so the value drops if and only if unmoved.
- **Uncalled single-use closure moves**: closures passed to inferred at-most-once parameters emit an idempotent caller-side `__called` flag guaranteeing uncalled moved captures drop cleanly on every exit path, including early `?` in subsequent arguments.
- **Wildcard owned `case` arm**: `_ ->` may move/return or reassign the scrutinee directly (`case x { Special(a) -> ..., _ -> x }`), or drop it if unmoved.
- **Loop moves**: outer Move variables may be moved in a `while`/`for` body only when definitely reassigned on every path before loop end and every `continue`; a `break` taken while moved leaves the variable partially moved (dropped via flag, unusable until reassigned). Outer variables cannot be moved in a `while` condition.
- **Reverse iteration (`rev`)**: ranges are overflow/underflow-safe across `INT64_MIN`/`INT64_MAX`; borrowed collections iterate back-to-front; owned `Vec` pops from the back and drops unvisited elements on `break`/`return`/`?`.
- **`defer`**: deferred actions interleave with RAII drops in strict LIFO order, pin referenced outer Move variables against moving, and forbid moving outer variables or using `return`/`?`.

---

## CLI & FFI Details

### Import Syntax
```gleam
import "lexer"
import p "compiler/parser"
import "std:fs"
```
`std:<pkg>` searches `$ELEPHANT_ROOT/std/<pkg>`, `<exe_dir>/std/<pkg>`, and `./std/<pkg>`, rejecting empty, absolute, or `..` subpaths.

### CLI Modes
- `elephant check <file.elph | dir> [--allow-ffi]`
- `elephant build <file.elph | dir> [-o <out>] [--emit-c] [--backend=c] [--checked | --release] [--asan] [--allow-ffi] [-I <dir>] [-L <dir>] [-l <lib>]`
- `elephant run <file.elph | dir> [--checked | --release] [--asan] [--allow-ffi] [-I <dir>] [-L <dir>] [-l <lib>] [-- <args>...]`
- `elephant test [file.elph | dir] [--asan] [--all] [--backend=c] [--checked | --release] [--allow-ffi] [--no-capture] [--filter <pattern>] [-I <dir>] [-L <dir>] [-l <lib>]`
- `elephant fmt [--check] <file.elph | dir>...`

Cache env vars: `ELEPHANT_CACHE_DIR`, `ELEPHANT_NO_CACHE`, `ELEPHANT_JOBS`.

### C FFI (`extern`)
- Headers/libs/shims (package-private, `pub` rejected): `extern include "<header.h>"`, `extern link "sqlite3"`, `extern source "./shim.c"`.
- Opaque handle types: `[pub] extern type Db [= "sqlite3"]` (`Copy`, nullable C pointer, `==`, `!=`, hashable, `clone`, `debug`, `ffi.null()`/`ffi.is_null()`).
- Foreign functions: `[pub] extern fn open_db(path: CStr, out: mut Db) -> I32 = "sqlite3_open"`; allowed types are numeric primitives, `Bool`, `RawPtr`, `CStr`, `extern type`, plus `Nil`/`Never` returns (no generics).

---

## Features Removed in UNIFY Pass 4

To keep the surface area compact around the four-rule mental model, the following zero-/near-zero-use features were removed (see [UNIFY_AUDIT.md](UNIFY_AUDIT.md) and [UNIFY.md](UNIFY.md)):

- `once fn(...)` syntax (replaced by automatic at-most-once inference)
- Default function parameter values (`x: Int = 5`)
- Labeled function call arguments (labeled record constructors and patterns remain)
- Local nested `fn helper(...)` declarations (use top-level `fn` or `let f = fn(...)`)
- Destructured function/closure parameters (use `let` in the body)
- Mutable owned parameters (`mut x: T`; use `let mut x = x`, keeping `x: mut T` for mutable borrows)
- `if let` and `while let ... &&` chains (plain `while let pat = expr` remains)
- `case` arm `if` guards (use `if`/`else` inside the arm body)
- Owned record update syntax (`Type(..rec, field: val)`)
- `mut` bindings inside owned patterns (`let (a, mut b) = ...`)
- `vec.get_with`, `vec.get_with_mut`, and `slice.get_with`
- `option.take` (replaced by `mem.take` for `Option`, `Vec`, `String`, and `Map`)
