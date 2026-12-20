# Elephant (`.elph`) Changelog

Completed work, moved out of [ROADMAP.md](ROADMAP.md). Open work lives there.

## Self-Hosting Stages (`compiler/` in `.elph`)

- **Stage 0: `embed_str`** — compile-time `embed_str("relative/path")` resolved relative to the `.elph` file, emitted as static `unsigned char[]` C11 data; works in `const` and coerces to `StrView`; documented in SPEC with ASan tests.
- **Stage 1: Front-end** (`span`, `ast`, `lexer`, `parser`, `package`) — tokenizer, AST, recursive-descent + Pratt parser, Odin-style multi-file package loader; parses every file in `examples/` and `compiler/`.
- **Stage 2: Type system & typechecker** (`types`, `typecheck`) — unification inference, generics + inferred capabilities, destructuring, labeled/default args, view coercions, exhaustiveness, const eval, `embed_str`; matches Rust `check` on valid and negative tests.
- **Stage 3: Borrow checker & monomorphizer** (`borrowcheck`, `mono`) — ownership/move states, aliasing, frozen `case &x`, view provenance, loop definite-reassignment, drop flags/schedules, reachable monomorphization.
- **Stage 4: C11 codegen & CLI** (`codegen_c`, `main`) — embeds `runtime/elephant_rt.h`, emits strict ISO C11, wires `check`, `build`, `run`, `test`, `--checked`/`--release`, `--asan`.
- **Stage 5: 3-stage fixed-point bootstrap** — `stage0` (Rust) → `stage1` → `stage2` → `stage3`; `stage2` and `stage3` emit byte-identical C and pass the full integration/ASan suite.

## Language

- `if` / `else` expressions; `while`, `for` (borrowed, owned, ranges `..<` / `..=`).
- Diverging `break` / `continue` / `return` as expressions (`Never` type) and `?` propagation for `Result` / `Option`.
- Direct indexing, container place borrows, fixed-size arrays `[T; N]`.
- Second-class views `StrView` / `Slice(a)`; ownership helpers `mem.swap` / `mem.replace`.
- Second-class (non-escaping) closures and escaping owned closures `Fn(a) -> b` (zero-alloc when capture-free; clonable unless capturing `Thread`/`Arena`).
- Compiler-derived `==` / `!=`, `Map` hashing, `debug` / `echo`, and string interpolation (including nested string literals inside `{...}`).
- Sized numeric types (`I8`…`U64`, `F32`, `F64`) and `bit.*` operations (replaced symbolic bitwise operators).
- Top-level `const`; named record construction, field punning, partial patterns; `let` destructuring; labeled/default arguments.
- `defer`; `while let`; `let ... else`; byte/char literals; `const`, range and or-patterns in `case`; assignment as bare `case` arm; discardable `Bool` built-in results.
- Nested irrefutable single-variant patterns in exhaustiveness checks.
- Move-then-reassign in loops (definite-reassignment analysis).
- Inferred capability constraints for generics (no `where` clauses), with multi-hop diagnostics.
- `Box(T)` auto-deref on field access; scoped local `&` aliases (`let v = &vec[i]`); `case mut x`.
- String literal bindings coerce to `StrView`; `let v: StrView = "lit"`.
- **Anonymous tuples `(A, B)`** — 2–16 element anonymous product types (`__Tuple2`..`__Tuple16`) with `(a, b)` literals, `(A, B)` types, `.0`/`.1` and chained `.0.1` access/mutation/disjoint borrows, `let`/`case`/`while let`/`let ... else`/fn/closure destructuring, `Box` auto-deref, structural `==`/`!=`/hash/`clone`, and `debug` formatting as `(a, b)`; rejected `()`, 1-tuples, and views inside tuples. Decided to keep explicit `&` required for owned `String` → `StrView` call-site borrows.
- **Language ergonomics batch** — `bit.wrapping_add` / `bit.wrapping_sub` / `bit.wrapping_mul` (no-panic modular arithmetic on every integer type, C, native, and `const` evaluation); raw string literals `r"..."` / `r#"..."#` (including inside `{...}` interpolations); disjoint field borrows in `for` loops (`for x in &s.a` and `for x in vec.as_slice(&s.a)` freeze only `s.a`, so `mut s.b` and `s.n += x` are allowed); recursive `Copy` element binding for `for x in &[...]` literals (including nested arrays and `Option(Int)`); top-level `const` fixed-size arrays (flat, nested, `[v; N]`, annotated `[U8; 3]`); `vec.from([...])` and `vec.from([val; N])` (including pipe support); `..` rest patterns (`let P(a, b, ..) = &p`) covered by regression tests.
- Ergonomic `spawn` captures (`spawn clone(ch, wg) { ... }`, `spawn f(args)`).
- Compile-time overflow/bounds mode switch (`--checked` / `--release`).
- Short-circuit `&&` / `||` conditional move tracking with drop flags (matching `if` / `else` soundness).
- `clone(&b)` on `Box(T)` clones the `Box(T)` rather than auto-dereferencing into `&T` on unconstrained generic type parameters.
- `Never` usable in type annotations (`fn fail() -> Never`, `Result(Int, Never)`), with `os.exit(code: Int) -> Never`, invariant container/fn-type checks, and `Never` divergence propagation.
- Fixed misleading type-mismatch diagnostics (removed `;` suggestion on `Nil` mismatch; updated `String` vs numeric/bool help to `int.to_string` and `"{{...}}"`).
- Better diagnostics: move/borrow note chains, fix suggestions, inferred types in "cannot infer", typo suggestions, loop-move notes naming the skipping path.
- Front-end ergonomics & correctness: scientific float literals (`1e15`, `1.5e-3`, `1e-9f32`, `1_000e+2`); string literal & `const String` patterns in `case`; Maranget pattern-matrix exhaustiveness across nested multi-variant patterns; owned `case` wildcard `_ ->` scrutinee move/drop/reassignment tracking; optional `&` on `==`/`!=` operands (`&a == b`); break-free `while True` divergence (`Never`); `import "std:<pkg>"` resolution (`$ELEPHANT_ROOT/std`, `<exe_dir>/std`, `./std`); human-readable parser token names and targeted hints (`;`, `++`, `thread.scope(...)`, interpolation `{`/`}`); demangled `sub.Type` / `sub.fn` names in cross-package diagnostics.
- Lexer, parser & package fixes: preserve `newline_before` across multiline strings/interpolations (`return "a\nb"`); reject out-of-radix digits in `0b`/`0o` literals (`0b102`, `0o78`); skip `//` comments inside `{...}` interpolations; support `1f32`/`0f64` integer-form float suffixes; reject chained empty constructor parens (`Some()(42)`); allow `spawn clone(a) "hi {a}"` and `[return]`; shift nested string interpolation token spans; rewrite complex callees (`sub.make_adder(5)(10)`) and enforce private callee checks; preserve package qualifiers on unresolved array-length constants; reject `std:.`; tighten `demangle_pkg_names` boundary/casing rules.
- Typechecker soundness & validation fixes: reject unannotated `Fn` closures returning `StrView`/`Slice` and reject capturing `Thread` or `ArenaRef`/`ArenaSlice`/`ArenaStr` in `Fn`; reject `spawn` returning second-class views; reject unbound lowercase `TyParam` names in annotations; propagate `CapNoThread` through generic functions and check resolved `let` bindings for `Chan`/`Mutex` holding `Thread`; validate `Never` binary LHS operands and exact pattern matching against `Never` (`Result(T, Never)`); reject duplicate pattern variable bindings (`Pair(x, x)`); validate `Map` key hashability across forward-declared and generic ADTs; enforce `Int` range on const array lengths; stop over-propagating `Eq`/`Hash`/`Clone` through `Handle`/`ArenaRef`/`ArenaSlice`; range-check untyped operands in const binary/comparison/bitwise ops, reject `INT_MIN % -1` and const call labels; reserve `Pool`, `Handle`, and `Mutex` type names.
- Borrowchecker & monomorphizer soundness fixes: enforce exclusive `&` freeze inside `case mut`; detect aliasing/moves inside compound call arguments, `Fn` calls, binary RHS, and multi-step assignment/place index sub-expressions; merge 0-iteration loop paths and emit drop-flagged `pre_drop` for iteration 2+ reassignment of previously moved outer variables; snapshot/restore ownership state across `defer` and reject reassigning moved outer variables inside `defer`; preserve view provenance across `case` bindings and `thread.scope`; fix `merge_branch_states` `[OsMaybeMoved, OsMoved]` drop-flag tracking and `assign_seq` propagation; enforce `Chan(Thread)` check and polymorphic recursion depth/specialization limits in `mono`.
- Panic semantics finalized: panics abort without unwinding (`defer` and RAII drops are skipped; recoverable errors use `Result`/`Option`, documented in `SPEC.md` §6.1).
- First-class C FFI: `extern include`, `extern link`, `extern source`, opaque `extern type` handles, `extern fn` declarations, `RawPtr`, `CStr` (with string literal/constant coercion), `ffi.*` pointer/buffer/memory helpers, and CLI `-I`/`-L`/`-l` flags.
- SPEC §10: patterns for keeping references out of structs.

## Runtime & Standard Library

- `str.*` / `slice.*` alignment: `str.cmp`, `<` / `>` on strings, `split`, `lines`, `trim*`, `rfind_byte`, `rfind_sub`, `each_split`, `each_line`, `Option(Int)` find returns, `vec.with_capacity`.
- Combinators: `vec.each/map/filter/fold/any/all/find/find_index`; `option.*` and `result.*`.
- `map.update`, `map.with`, `map.with_mut`.
- `Arena` (bump / stack / fixed-budget) with `ArenaRef`, `ArenaSlice`, `ArenaStr`, `ArenaMark`; reusable buffers (`vec.clear`/`reserve`, `str.clear`/`reserve`, `map.clear`).
- Generational `Pool(a)` / `Handle(a)`.
- Owned `Mutex(a)`; `Chan`, `WaitGroup`, `Thread`, `thread.scope`.
- **Unified flat `std:*` standard library (17 packages)**: migrated `char`, `path`, `time`, `io`, `fs`, and `os` (plus `DirEntry` / `CmdOutput`) out of compiler built-ins into `std/<pkg>/` (removing 49 built-ins from the compiler and dead OS/path/char C helpers from `runtime/elephant_rt.h`), expanded their APIs (`time.Instant`/monotonic, `fs.copy`/`file_size`/`read_bytes`/`write_bytes`, `os.env_set`/`env_remove`/`set_cwd`, `path.with_ext`/`has_ext`/`components`, `io.flush`/`eflush`, `char.is_ascii`/`is_printable`/`is_control`/`hex_value`), and populated `std:math`, `std:rand`, `std:sort`, `std:set`, `std:deque`, `std:bytes`, `std:hash`, `std:json`, `std:csv`, `std:args`, and `std:net` (documented in `SPEC.md` §6.2).
- **Standard library expansion Wave 2 (26 packages total)**: deepened `std:fs` (streaming `File` handle, `open_*`, `file_read`/`write`/`seek`/`sync`/`close`, `symlink`/`read_link`/`is_symlink`), `std:time` (UTC `DateTime` & RFC 3339 format/parse), `std:hash` (`hmac_sha256*`), and `std:os` (`EnvVar`, `env_all`, `home_dir`), and added 9 new packages: `std:utf8`, `std:heap`, `std:fmt`, `std:log`, `std:uuid`, `std:url`, `std:http`, `std:regex` (Thompson NFA), and `std:toml`.

## Tooling

- `#line` directives in emitted C for `gdb`/`lldb`/ASan source mapping.
- Built-in `test "name" { ... }` blocks (`elephant test [--asan] [--all] [--filter]`).
- Self-hosted compiler in `.elph` (see stages above).
- Simplified `examples/calc.elph` using move-then-reassign.

## Compiler Speed & Build Performance

- **Parallel C sharding & content-hashed `.o` cache** — builds with ≥16 fns split across CPU shards (`thread.scope` + `spawn`), 128-bit content-hashed reuse (`ELEPHANT_CACHE_DIR`); warm self-compile ~60 s → ~0.77 s; `check` ~5.7 s → ~1.15 s (`3ab53e9`).
- **Slim `el_decls.h`** — moved heavy monomorphized helpers into parallel `.c` shards, kept hot accessors `static inline`: `el_decls.h` 2.7 MB → 779 KB, `./elephant` 18 MB → 4.6 MB, `check` 1.15 s → 0.57 s, warm `--release` 0.81 s, cold dev (`-O0`) self-compile 4.47 s.
- **Prune uncalled monomorphized helpers** (`compiler/codegen_c/needed.elph`) — AST reachability closure: helper shards 1.72 MB → 405 KB, `el_decls.h` 509 KB, `./elephant` 3.6 MB, cold `--release` 18.93 s → 8.64 s, cold dev 4.47 s → 1.94 s, warm `--release` 0.76 s, `check` 0.52 s, `--emit-c` 0.69 s.
- **Zero-copy `TypeSig` lookups & parser `Token` move/borrow dispatch** — converted `map.get_clone(&...types, ...)` sites across `types`, `typecheck`, `mono`, and `codegen_c` to `map.with` / `map.with_mut` (plus `CtorLookupInfo` extracting only the matched variant), and replaced `Token` clones in `compiler/parser/parser.elph` with borrow dispatch + `take_token`; `./elephant check compiler/main.elph` `0.59s` → `0.52s` median real (`0.52s` → `0.46s` user).
- **Native x86_64 backend & SSA optimizer wave** — inline `OpFSqrt`/`OpFAbs` (with `.Lf64_abs`/`.Lf32_abs` masks), IR `sroa_fn` + `copy_slot_elide_fn`, `OpBitXor(cmp, 1)` inversion and commutative constant canonicalization, constant array `.rodata` lowering, CFG jump threading (`use_count == 1` guard) and cold panic placement, alias-aware selective GVN invalidation, `TermCondBr`-preheader-splitting LICM (with call-free scalar load hoisting), wider inlining (`<= 45` insts / `<= 8` blocks), `rdx` caller-saved GP allocation (10 GP regs), expanded `imm_only`, `AddrMode` (`AmSlot`/`AmBaseDisp`/`AmSib`) folding with iterative refinement/safety guards, fused `fcmp` branch emission, loop-depth spill weights, 2-address coalescing hints, exact-endpoint coalescing, frameless leaf prologues, 16-byte XMM `memcpy`/`memset`, branchless power-of-2 signed divide and known-RHS check elision, parallel GP/XMM call-arg moves, `test r, r` zero compares, and skipping `xor eax, eax` on non-variadic `el_*` calls (plus C-backend `-Werror=parentheses` fix on `CpkOr`). Fixed-point 3-stage native `--release` bootstrap passed (`stage2 == stage3`, `9.23 MB` vs `12.19 MB`, `-24.3%`; self-compile `6.66s`). Final `hyperfine` vs old native / GCC `-O2`: `matmul 256` `19.4` → `10.2 ms` (`0.91x` GCC, 9% faster), `tree d=16` `17.1` → `16.2 ms` (`0.83x` GCC, 17% faster), `check compiler/main.elph` `1.552` → `1.260 s` (`1.12x` GCC), `nbody 200k` `21.0` → `12.7 ms` (`1.14x` GCC), `sort 200k` `16.8` → `14.2 ms` (`1.16x` GCC), `map 80k` `6.6` → `6.6 ms` (`1.20x` GCC), `ttt` `27.0` → `15.7 ms` (`1.27x` GCC), `sieve 2M` `11.7` → `9.9 ms` (`1.39x` GCC).
