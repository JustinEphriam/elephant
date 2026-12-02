# Elephant (`.elph`) Roadmap

Planned improvements for language ergonomics, second-class borrow capabilities, runtime/stdlib, compiler performance, and tooling—all while keeping Elephant lifetime-free (`'a`), GC-free, and race-free.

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

## 2. Runtime & Standard Library

- [x] **`str.*` / `view.*` API alignment & collection helpers**
  - Unified all read-only string operations under `str.*` on `StrView` with automatic `&String`/literal coercion, `Option(Int)` returns for `str.find_byte` / `str.find_sub`, `str.starts_with` / `str.ends_with`, `str.push` accepting `StrView`, `StrView`-aware `io.*` / `int.parse` / `float.parse`, `&Vec(a)`/`&[T; N]` coercion to `Slice(a)`, and `vec.with_capacity(n)`.
- [ ] **First-class C FFI (`extern fn`)**
  - `extern fn` bindings with C header includes and linker flags (`-lsqlite3`, `-lraylib`, `-lz`, etc.) to tap the C library ecosystem directly.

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
- [ ] **Self-hosted Elephant compiler in `.elph`**
  - Rewrite lexer, parser, AST, typechecker, borrowchecker, monomorphizer, and C11 backend in `.elph` using Odin-style packages.
- [ ] **Future native backend (Flat Basic-Block SSA vs. Sea of Nodes)**
  - Replace reliance on an external C compiler (`cc`) with a direct native backend (instruction selection + register allocation for fast builds).
  - **Recommended: Flat Basic-Block SSA with block parameters** (QBE / Cranelift / V8 Turboshaft style) stored in flat `Vec` arrays—fast compilation, simple memory semantics, easy to inspect/debug, avoids complex global code motion scheduling, and fits single-owner self-hosting in `.elph` naturally.
  - **Alternative exploration: Sea of Nodes IR** (unified control/data dependency graph for peepholes and GVN)—worth exploring if deliberately building a Cliff Click / *Simple*-style graph compiler, trading away IR simplicity and adding scheduling/memory-edge complexity.
- [ ] **`elephant fmt` formatter**
  - Canonical formatting for `.elph` files (pairs naturally with zero-comment AGENTS rules and Neovim save hooks).
- [x] **Built-in `test` blocks (`elephant test [--asan]`)**
  - First-class `test "name" { ... }` blocks with `assert`/`assert_eq`/`assert_ne` runnable directly across packages (`--all`, `--filter`, and `--asan` leak/race verification).
- [ ] **LSP server (`elephant lsp`)**
  - Diagnostics, go-to-definition, and hover types wired directly into Neovim's `vim.lsp` config.
