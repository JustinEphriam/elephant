# Elephant Surface-Area Audit (UNIFY Pass 3 — Track B)

> **Status:** Report only — zero code or existing-doc changes made. Awaiting owner approval before Pass 4.
> **Baseline:** Commit `34b3088` (`Unify Pass 3 (Track A): rough-edge fixes A1-A7`, local `master`).
> **Corpus:** **101 non-test `.elph` files** (55 `compiler/`, 26 `std/`, 20 `examples/`), plus **9 `benchmarks/`** and **42 test files** (`tests/` + `*_test.elph`).
> **Spec:** [SPEC.md](file:///home/justin/Projects/elephant/SPEC.md) — **434 lines / 51,551 bytes**; §2–§5 = **284 lines / ~41.4 KB** (~80% of the document).

## Executive Summary

1. **The four-rule mental model holds up remarkably well.** A fresh agent given *only* the 16-line Mental Model + [STDLIB.md](file:///home/justin/Projects/elephant/STDLIB.md) wrote **5 realistic programs totaling 824 lines** (a recursive-descent parser, a `Pool` graph with BFS/toposort, a scoped threaded worker pool, a log/word-frequency text processor, and a byte-level protocol FSM). All 5 compiled and passed `--asan` cleanly, and `parser.elph` (250 lines) passed on **Attempt #1 with zero errors**.
2. **Surface-area complexity comes from two distinct sources:**
   - **A long tail of zero-use syntax sugar** added incrementally over time: default parameters, labeled function calls, local nested `fn`, `once fn`, `if let`/`while let &&` chains, `case` guards, record update `Type(..rec, f: v)`, destructuring `fn` parameters, `mut` in owned patterns, and `vec.get_with`/`slice.get_with` each have **0 non-test uses** across all 101 production files.
   - **One genuine borrow-checker inconsistency** (`case mut m.state` freezes the whole root struct `m`, unlike `for x in mut s.a` and calls `f(mut p.a, mut p.b)` which freeze field-granularly) plus **three missing one-line facts in the Mental Model** (no unary `*` dereference operator, `?` error propagation, and strict `Nil` statement typing).

**Note on scan methodology:** Usage counts come from string- and char-literal-stripped regex scans across `.elph` files, with manual inspection of low-count hits to filter false positives (for example, raw matches for `labeled fn call` caught an escaped `:` inside a string literal in `std/toml/toml.elph:93`, and raw matches for `mut in owned pattern` in non-test files matched `fn(a: &Int, b: &Int)` callback signatures).

---

## 1. Complete Inventory of `SPEC.md` §2–§5 Syntax Forms & Special Rules

Legend:
- **Rule (1–4):** Which [SPEC.md](file:///home/justin/Projects/elephant/SPEC.md) Mental Model rule the feature derives from (`1` ownership/drop, `2` second-class borrows, `3` owned/handle links, `4` compile-time checking/derivation, or `Syntax sugar`).
- **1-Sentence?:** Whether the rule can be stated accurately in a single sentence from Rules 1–4.
- **Names Built-in/Form?:** Whether the rule names a specific built-in or special syntax form (a warning sign of a patch rather than a principle).
- **Counts:** `comp` = `compiler/` (55), `std` = `std/` (26), `ex` = `examples/` (20), `Non-Test` = `comp + std + ex`, `bench` = `benchmarks/` (9), `tests` = `tests/` + `*_test.elph` (42).
- **Classification:** `keep`, `merge` (absorb into a general rule), `infer` (compiler infers it so syntax can go), or `remove`.

| Form / Rule | SPEC | Rule (1–4) | 1-Sentence? | Names Built-in/Form? | comp | std | ex | Non-Test | bench | tests | Classification |
|---|---|---|---|---|---:|---:|---:|---:|---:|---:|---|
| Primitives (`Int`/`I8`–`U64`/`Float`/`F32`/`Bool`/`Nil`/`Never`/`RawPtr`/`CStr`) | §2.1 | Rule 1, 4 | Yes | No | core | core | core | core | core | core | `keep` |
| Owned containers (`String`, `Vec`, `Box`, `Map`, `Pool`, `Arena`, `Mutex`, `Thread`, `Chan`, `WaitGroup`) | §2.2 | Rule 1, 3 | Yes | No | `Box` 701, `Pool` 13, `Mutex` 30, `Chan` 0, `WG` 0, `arena.new` 0 | 0 | `Box` 26, `Pool` 6, `Mutex` 5, `Chan` 19, `WG` 13, `arena.new` 0 | heavy (`arena.new` 0) | `Box` 12, `Pool` 8, `arena.new` 1 | heavy | `keep` |
| User ADTs & single-variant records (`type T { ... }`, `.field`, `Box` auto-deref) | §2.4, §2.6 | Rule 1, 3 | Yes | No | heavy | heavy | heavy | heavy | heavy | heavy | `keep` |
| Labeled record constructors (`User(name: "Ada", age: 30)`) | §2.4 | Rule 4 | Yes | No | 552 | 52 | 30 | **634** | 6 | 65 | `keep` |
| Field punning (`User(name:, age:)`) | §2.4 | Syntax sugar | Yes | No | 0 | 0 | 3 | **3** | 0 | 9 | `keep` (tiny parser sugar, pairs with labeled ctors/patterns) |
| `Copy` vs `Move` & inferred capabilities (`==`, `Ord`/`<`/`vec.sort`, `Hash`, `Clone`) | §2.5 | Rule 1, 4 | Yes | No | heavy | heavy | heavy | heavy | heavy | heavy | `keep` |
| No partial moves of Move fields | §2.6 | Rule 1 | Yes | No | rule | rule | rule | rule | rule | rule | `keep` |
| Mutable owned params (`fn f(mut x: T)`) | §2.6, §4.1 | Syntax sugar | Yes | No | 1 | 0 | 0 | **1** | 0 | 6 | `remove` (visually confused with `x: mut T`; 1 non-test site) |
| Owned record update (`Type(..rec, f: v)`) | §2.6 | Rule 1 | No (many restrictions) | Yes (single-variant named records only) | 0 | 0 | 0 | **0** | 0 | 7 | `remove` |
| Disjoint field borrows (`f(mut p.a, mut p.b)`) | §2.6 | Rule 2 | Yes | No | rule | rule | rule | rule | rule | rule | `keep` (extend to `case`!) |
| Fixed-size stack arrays (`[T; N]`, `[val; N]`) | §2.6 | Rule 1 | Yes | No | 3 | 19 | 14 | **36** | 4 | 10 | `keep` |
| Anonymous tuples (`(A, B)`, `.0`/`.1`, destructuring) | §2.6 | Rule 1, 4 | Yes | No | 28 (`.0`) | 41 | 46 | **115** | 71 | 226 | `keep` |
| Direct container indexing (`v[i]`, `arr[i]`, `s[i]`, `m[&k]`, `p[h]`, `a[r]`) | §2.6 | Rule 1, 2 | Yes | No | heavy | heavy | heavy | heavy | heavy | heavy | `keep` |
| Top-level `const` + `embed_str` | §3.1 | Rule 4 | Yes | Yes (`embed_str`) | 105 / 21 | 79 / 0 | 13 / 0 | **197 / 21** | 2 / 0 | 15 / 1 | `keep` |
| `let`, `let mut`, shadowing, compound assign (`+=` etc.) | §3.1 | Rule 1 | Yes | No | 368 (`+=`) | 134 | 50 | **552** | 36 | 138 | `keep` |
| Irrefutable `let` destructuring | §3.1 | Rule 1 | Yes | No | heavy | heavy | heavy | heavy | heavy | heavy | `keep` |
| `mut` inside owned patterns (`let (a, mut b) = ...`) | §2.6 | Syntax sugar | Yes | No | 0 | 0 | 0 | **0** | 0 | 26 | `remove` |
| Destructuring fn/closure parameters (`fn f((a, b): (A, B))`) | §3.1 | Syntax sugar | Yes | No | 0 | 0 | 0 | **0** | 0 | 4 | `remove` |
| Default parameters (`fn f(x: Int = 5)`) | §3.1 | Syntax sugar | Yes | No | 0 | 0 | 0 | **0** | 0 | 3 | `remove` |
| Labeled function calls (`connect("api", tls: False)`) | §3.1 | Syntax sugar | Yes | No | 0 | 0 | 0 | **0** | 0 | 3 | `remove` |
| Move semantics, RAII implicit `drop`, drop flags, explicit `clone(&x)` | §3.2–§3.4 | Rule 1 | Yes | No | heavy | heavy | heavy | heavy | heavy | heavy | `keep` |
| `mem.swap` / `mem.replace` | §3 / STDLIB | Rule 1 | Yes | No | 127 | 3 | 1 | **131** | 1 | 6 | `keep` |
| Call-site `&x` / `mut x` + auto-materialized temp `&` + `&Copy` auto-copy | §4.1 | Rule 2 | Yes | No | heavy | heavy | heavy | heavy | heavy | heavy | `keep` |
| Scoped local `&` aliases (`let v = &place`) | §4.1 | Rule 2 | Yes | No | 92 | 1 | 0 | **93** | 1 | 9 | `keep` (align field-granular freeze with `for`) |
| Single-writer aliasing & two-phase borrows | §4.2 | Rule 2 | Yes | No | rule | rule | rule | rule | rule | rule | `keep` |
| Inline second-class closures (`fn(...) { ... }`) | §4.3 | Rule 2 | Yes | No | heavy | heavy | heavy | heavy | heavy | heavy | `keep` |
| `once fn(...)` contextual modifier | §4.3 | Rule 2, 4 | No (separate keyword + call-once rules) | No (generalized in Pass 1) | 0 | 0 | 0 | **0** | 0 | 3 | `infer` (infer `CapOnce` from callee body & remove keyword) |
| Scoped local closures (`let f = fn(...) { ... }`) | §4.3 | Rule 2 | Yes | No | 4 | 0 | 0 | **4** | 0 | 14 | `keep` (covers local helper role if nested `fn` is removed) |
| Local nested `fn helper(...)` | §4.3 | Syntax sugar | No (hoisted, non-capturing, no `pub`, separate rules) | Yes (`fn` in block) | 0 | 0 | 0 | **0** | 0 | 14 | `remove` |
| Escaping owned closures (`Fn(...) -> R`) | §4.4 | Rule 1, 3 | Yes | No | 0 | 0 | 0 | **0** | 0 | 5 | `keep` (essential for user app code/callbacks; praised in review) |
| Lifetime-free view returns (`-> StrView` / `-> Slice(a)`) | §4.5 | Rule 2 | No (callee + caller provenance rules) | Yes (`StrView`, `Slice`) | 1 / 0 | 0 / 0 | 0 / 0 | **1 / 0** | 0 / 0 | 15 / 3 | `keep` (core answer to returning borrowed data without `'a`) |
| `String` vs `StrView` one-sentence conversion rule & `Map` view keys | §4.6 | Rule 2 | Yes | No | heavy | heavy | heavy | heavy | heavy | heavy | `keep` |
| `if` / `else` + strict `Nil` trailing-expression rule | §5.1 | Rule 4 | Yes | No | heavy | heavy | heavy | heavy | heavy | heavy | `keep` (fix diagnostic span propagation through `Never`) |
| `case` (owned, `&x`, `mut x`), exhaustiveness, reachability, string/const/range/`\|` or-patterns | §5.2 | Rule 1, 2, 4 | Yes | No | `&` 906 / `mut` 35 / `\|` 511 / range 0 | `&` 9 / `mut` 2 / `\|` 6 | `&` 2 / `mut` 0 / `\|` 3 / range 2 | **`&` 917 / `mut` 37 / `\|` 520 / range 2** | `\|` 1 / range 1 | `&` 60 / `mut` 12 / `\|` 7 | `keep` + `merge` (add field-granular freeze to `case &`/`case mut`) |
| Borrowed tuple scrutinees (`case (&a, mut b)`) | §5.2 | Rule 2 | No (currently 110-word special rule) | Yes (tuple in `case`/`let`/`while let`) | 33 | 0 | 0 | **33** | 0 | 20 | `merge` (absorb into ordinary `case` on tuple of per-element modes) |
| Rest patterns (`User(name:, ..)`) | §5.2 | Syntax sugar | Yes | No | 0 | 0 | 0 | **0** | 0 | 6 | `keep` (pairs cleanly with labeled record patterns; tiny cost) |
| `let ... else` pattern bindings | §5.2 | Rule 1, 2 | Yes | No | 363 | 27 | 4 | **394** | 1 | 28 | `keep` (workhorse: 394 uses) |
| Pattern guards (`pat if guard ->`) | §5.2 | Syntax sugar | No (read-only guard borrow + drop-flag + non-exhaustiveness rules) | Yes (`case` arm `if`) | 0 | 0 | 0 | **0** | 0 | 14 | `remove` |
| `if let` / `while let &&` chains | §5.2 | Syntax sugar | No (short-circuit drop flags + `\|\|` ban rules) | Yes (`if let`, `while let &&`) | 0 / 0 | 0 / 0 | 0 / 0 | **0 / 0** | 0 / 0 | 10 / 0 | `remove` (keep plain `while let pat = expr`) |
| Simple `while let pat = expr` | §5.2 | Rule 1, 2 | Yes | No | 0 | 0 | 4 | **4** | 0 | 5 | `keep` (clean stream/iterator loop; drop only `&&` chaining) |
| Pattern test operator (`expr is Pat`) | §5.2 | Syntax sugar | Yes | Yes (contextual `is`, bans bindings) | 2 | 0 | 0 | **2** | 0 | 10 | `remove` (2 non-test uses; replaceable with `case` or helper) |
| `while`, `for i in a..<b`/`a..=b`, `for x in &xs`, `for x in mut xs`, `for x in xs`, `break`/`continue` | §5.3 | Rule 1, 2 | Yes | No | range 662 / `&` 782 / `mut` 0 | 81 / 10 / 0 | 23 / 11 / 0 | **range 766 / `&` 803 / `mut` 0 (new)** | 31 / 1 / 0 | 48 / 95 / 21 | `keep` |
| Reverse loop modifier (`for ... rev`) | §5.3 | Syntax sugar | Yes | Yes (contextual `rev`) | 1 | 0 | 0 | **1** | 0 | 15 | `remove` (1 non-test site: `compiler/ir/opt_cfg.elph:2223`) |
| `return` and error propagation `?` | §5.4 | Rule 1, 4 | Yes | Yes (`Option`/`Result`) | 1188 | 88 | 24 | **1300** | 0 | 19 | `keep` (workhorse — add 1 sentence to Mental Model!) |
| `defer` statements | §5.5 | Rule 1, 2 | Yes | No | 7 | 10 | 2 | **19** | 0 | 45 | `keep` |
| Pipe operator (`\|>`) | §5.6 | Syntax sugar | Yes | No | 4 | 0 | 21 | **25** | 0 | 17 | `keep` (1-sentence desugar, idiomatic in examples/pipelines) |
| `spawn`, `thread.scope`, `spawn clone(...)` | §2.2 / STDLIB | Rule 1, 2, 3 | Yes | Yes (`spawn clone`) | `spawn` 13 / `scope` 13 / `clone` 0 | 0 / 0 / 0 | 2 / 1 / 0 | **15 / 14 / 0** | 0 / 1 / 0 | 4 / 2 / 1 | `keep` (fresh-eyes `workers.elph` used `spawn clone` immediately) |
| Container `get` / `get_clone` / `with` / `get_with` | Mental Model / STDLIB | Rule 1, 2 | Yes | Yes (`*_get_with`) | `map.get` 49 / `map.get_clone` 122 / `map.with` 81 / `vec.get` 1 / `vec.get_clone` 3 / `slice.get_clone` 1 / `*_get_with` 0 | `map.get` 1 / `map.get_clone` 2 / `slice.get_clone` 2 | `map.get` 1 / `vec.get` 1 / `vec.get_clone` 1 | **`get` 53 / `get_clone` 131 / `with` 97 / `get_with` 0** | `with` 1 | `get` 17 / `get_clone` 42 / `with` 14 / `get_with` 10 | `keep` `get`/`get_clone`/`with`, `remove` `vec.get_with`/`slice.get_with` |

*Other notable counts from the corpus:* `or-pattern (arm |)` = 520 non-test (511 / 6 / 3; 7 tests), `string interpolation` = 2,563 non-test (2,473 / 46 / 44; 538 tests), `raw string r"/r#"` = 8 non-test (7 / 1 / 0; 18 tests), `vec.sort_by` = 44 non-test (37 / 3 / 4; 3 tests — **15** are trivial natural-order comparators `str.cmp(a, b)` or `a - b`!), `vec.sort` = 0 non-test (just added; 11 tests), `map.update` = 1 non-test (`examples/wordfreq.elph`; 4 tests), `Never` = 1 non-test (4 tests), `-> StrView` = 1 non-test (`compiler/fmt/fmt.elph:257`; 15 tests), `-> Slice` = 0 non-test (3 tests), `loop { ... }` = 0, labeled `break`/`continue` = 0, `[a..b]` slice indexing = 0.

---

## 2. Focused Analysis of Key Feature Groups

### 2.1 `case &x`, `case mut x`, and `case (&a, mut b)`
- **Borrowed tuple scrutinees (`33` non-test, `20` tests):** All 33 non-test uses are inside `compiler/` and already mix places and arbitrary expressions (e.g. `case (&lhs.kind, expr_len_container(g, rhs))`). Rather than documenting "borrowed tuple scrutinees" as a 110-word special rule, **merge** it in both Mental Model and spec as: *"`case` over a tuple matches each element with its own mode (`&`/`mut`/owned), applying the same pairwise aliasing rules as function call arguments."*
- **Major borrow-checker inconsistency (Fresh-Eyes Surprise A):** `for x in &s.a` and `for x in mut s.a` already perform field-granular freezing via `for_freeze_paths: Vec(Vec(Int))` and `for_mut_freeze_paths: Vec(Vec(Int))` in [state.elph](file:///home/justin/Projects/elephant/compiler/borrowcheck/state.elph#L28-L31). By contrast, `case_freeze_spans` and `case_mut_freeze_spans` lack path vectors ([state.elph](file:///home/justin/Projects/elephant/compiler/borrowcheck/state.elph#L26-L27)), so `case mut m.state` freezes the **entire root variable `m`** across every arm (even payload-less arms like `Idle -> m.state = ReadCmd`). Unifying `case &place` / `case mut place` (and `let v = &place`) onto the exact same path-based freeze mechanism eliminates the #1 newcomer surprise with **0 migration cost**.

### 2.2 `fn`, `once fn`, `Fn`, local `let f = fn`, and local nested `fn`
- **`fn` vs `Fn`:** **Keep.** The split (stack-borrowed non-escaping vs heap-owned escaping) is clean, cheap, and praised by external review.
- **`once fn` (`0` non-test, `3` tests):** Currently a contextual parameter modifier generalized in Pass 1. Applying Rule 4 (infer mechanical properties, just like `CapEq`/`CapHash`/`CapOrd`/`CapClone`), the compiler can **infer `CapOnce`** from callee bodies — removing the `once fn` keyword entirely and letting any user higher-order function accept move-capturing closures automatically.
  - *Trade-off:* Changing a `pub fn`'s body to call `f` twice becomes a caller-visible breaking change (the exact same contract trade-off Elephant already accepts for inferred `Eq`/`Hash`/`Ord`/`Clone`).
  - *Recommendation:* **`infer` + remove `once fn` keyword** (or keep only if explicit public API contracts outweigh surface simplicity).
- **Local `let f = fn(...)` (`4` non-test, `14` tests) vs local nested `fn helper(...)` (`0` non-test, `14` tests):** `let f = fn(...)` composes cleanly with closures and already serves real code (`compiler/ir/opt_ssa.elph:1490-1493`). Local nested `fn` has 0 non-test uses and brings hoisting, non-capturing, and no-`pub` special rules. **Remove** local nested `fn`; **keep** `let f = fn(...)`.

### 2.3 Sugar Audit: `let ... else`, `spawn clone`, `if let` Chains, Default/Labeled Args, Record Update, `is`, `rev`
- **`let ... else` (`394` non-test, `28` tests):** Emphatic **`keep`** — second-largest control-flow workhorse after `?`.
- **`spawn clone(...)` (`0` non-test, `1` test):** Keep! Even with 0 repo non-test hits, the fresh-eyes tester **immediately reached for `spawn clone(jobs, results, done)`** in `workers.elph` and praised how clean it was compared to 3 boilerplate `let c = clone(&x)` bindings per worker thread.
- **`if let` / `while let &&` chains (`0` / `0` non-test, `10` / `0` tests):** High semantic complexity (short-circuit drop flags, borrow-freeze release before `else`, `||` ban) for zero production use. **`remove`** (keep simple `while let pat = expr`, which has 4 example uses and 5 tests).
- **Default params (`0` non-test, `3` tests) & labeled function calls (`0` non-test, `3` tests):** Zero production use. **`remove`** both, while keeping labeled *record constructors* (`634` non-test uses).
- **Record update `Type(..rec, f: v)` (`0` non-test, `7` tests):** Long restriction list (single-variant named records only, no `..&rec`, no empty update, no tuples/enums) for zero production use. **`remove`**.
- **`expr is Pat` (`2` non-test, `10` tests) & `for ... rev` (`1` non-test, `15` tests):** Contextual keywords with tiny non-test footprints (`compiler/ir/opt_passes.elph:5135`, `compiler/ir/opt_cfg.elph:2088`, `compiler/ir/opt_cfg.elph:2223`). **`remove`** is optional / lower priority (costs only 3 line edits total and removes 2 contextual keywords plus reverse-iterator lowering).
- **Additional zero/near-zero sugar flagged:** `case` guards (`0` non-test, `14` tests), `mut` in owned patterns (`0` non-test, `26` tests), destructuring `fn` params (`0` non-test, `4` tests), and `mut x: T` owned params (`1` non-test at `compiler/ir/pkg_unit.elph:404`, `6` tests — creates visual confusion with `x: mut T`!).

### 2.4 Container Accessors: `get` vs `get_clone` (and `*_get_with`)
Exact non-test / test counts across all 6 containers:

| Container | `get` | `get_clone` | `with` / `with_mut` | `get_with` / `get_with_mut` |
|---|---:|---:|---:|---:|
| `map` | 51 (15 tests) | 124 (37 tests) | 81 (1 bench, 13 tests) | — |
| `vec` | 2 (0 tests) | 4 (1 test) | — | 0 (8 tests) |
| `slice` | 0 (1 test) | 3 (1 test) | — | 0 (2 tests) |
| `pool` | 0 (0 tests) | 0 (3 tests) | 0 (0 tests) | — |
| `mutex` | 0 (1 test) | 0 (0 tests) | 16 (1 test) | — |
| `arena` | 0 (0 tests) | 0 (0 tests) | — | — |
| **Total** | **53 (17 tests)** | **131 (42 tests)** | **97 (1 bench, 14 tests)** | **0 (10 tests)** |

- **Option A (Recommended): Keep `get` / `get_clone` split; remove `vec.get_with` / `slice.get_with`.** Explicit `_clone` matches Elephant's `clone(&x)` philosophy by keeping heap allocations visible at call sites. `vec.get_with`/`slice.get_with` have **0** non-test uses because `case &v[i]` and `let r = &v[i]` already cover them.
- **Option B (Alternative): Unify `get` for any `Clone` type** (zero-overhead copy for `Copy`, clone for `Move`), removing `get_clone` across all 6 containers. Exact migration cost: **131 non-test + 42 test call sites**. Left as an explicit owner choice below rather than pushed into the top 8.

### 2.5 `map.update` (A7)
- Track A already implemented owner decision **(a)**: kept existing behavior, renamed `default` → `initial` in [STDLIB.md](file:///home/justin/Projects/elephant/STDLIB.md), and documented "inserted as-is when absent without calling `f`."
- Corpus footprint: **1 non-test site** (`examples/wordfreq.elph`) + **4 test sites**. If the owner ever wants Gleam-style `f: fn(Option(v)) -> v` (option c), total migration cost is only 5 call sites.

### 2.6 Shadowing Built-in / Imported Module Names (A6)
- `examples/workers.elph` (`let wg = wg.new()`) was the **only** occurrence in the entire repo (fixed in Track A).
- **Recommendation:** Make local/parameter shadowing of an in-scope built-in or imported module name a **compile-time error** (or warning if warnings are introduced) — **0 migration cost** and prevents confusing type errors where `wg.wait(...)` breaks because `wg` now refers to a local binding.

---

## 3. Fresh-Eyes Surprise Test Log

**Setup:** A fresh subagent was given *only* [SPEC.md](file:///home/justin/Projects/elephant/SPEC.md) lines 1–30 (Mental Model + Lexical Structure) and [STDLIB.md](file:///home/justin/Projects/elephant/STDLIB.md), and asked to write 5 realistic programs in `scratch/audit_fresh/` with zero comments and verify each under `--asan`.

### 3.1 Program Summary

| Program | Lines | Attempts to Pass | Compile Errors Hit | Runtime Errors Hit | Final `--asan` Output |
|---|---:|---:|---:|---:|---|
| `parser.elph` | 250\* | 1 | 0 | 0 | **PASS** — `parser ok: Ok(88)` |
| `graph.elph` | 167 | 4 | 8 (4 root causes) | 0 | **PASS** — `graph ok: Ok(["A", "C", "D"])` |
| `workers.elph` | 126 | 2 | 1 | 0 | **PASS** — `workers ok: sum=4533, matched=95, jobs=10` |
| `text.elph` | 105 | 4 | 2 | 1 (own test math) | **PASS** — `text ok: top=on(4), modules=cache,db,net` |
| `fsm.elph` | 176 | 2 | 19 (1 root cause) | 0 | **PASS** — `fsm ok: ok=4, err=1, bytes=53` |

*\*`parser.elph` grew to 250 lines largely because `?` was not mentioned in the Mental Model or `STDLIB.md`, forcing ~100 lines of `case ... { Ok(e) -> e  Err(msg) -> return Err(msg) }` boilerplate.*

### 3.2 Complete 9-Entry Surprise Log

| # | Program & Attempt | Location | Root Cause | Genuine Surprise? | Fix |
|---|---|---|---|---|---|
| 1 | `graph.elph` #1 | L37, L42 | `pool.set(...)` returns `Bool`; `None -> Nil` clashed and loop body expected `Nil` | **Partially** (strict `Nil` rule without `;`) | `let _ = pool.set(mut g.nodes, h, node)` |
| 2 | `graph.elph` #1 | L65, L113 | `vec.push(mut order, node.name)` moved owned field out of record | **No** (stated in Mental Model) | Destructure `Some(Node(name: name, edges: edges))` |
| 3 | `graph.elph` #2 | L86, L99, L131 | `for h in handles` moved `handles`, failing on 2nd/3rd loops | **No** (follows Rule 1; surfaced after #1 cleared) | `for h in &handles` |
| 4 | `graph.elph` #3 | L90 | `for nxt in node.edges` attempted partial move of field `edges` | **No** (no partial moves; surfaced after #2 cleared) | `for nxt in &node.edges` |
| 5 | `workers.elph` #1 | L23 (caused by L45) | `chan.send(...)` returns `Bool`; `None -> break` (`Never`) unified to `Bool`, so `case` reported `expected Nil, found Bool` 22 lines above the offending call | **YES** (strict `Nil` + `Never` span shift) | `let _ = chan.send(&results, ...)` |
| 6 | `text.elph` #1 | L82 | `*v` on `v: &Int` rejected (`unexpected token '*' in expression`) | **YES** (no unary `*` deref; `&Copy` auto-copies) | `count: v` |
| 7 | `text.elph` #2 | L48 | `str.each_line(raw_logs, ...)` on `let raw_logs = r"..."` rejected without `&` | **Mild** (`let`-bound raw string is owned `String`) | `str.each_line(&raw_logs, ...)` |
| 8 | `text.elph` #3 | L93 (runtime) | `assert_eq(map.get(&freq, "on"), Some(3))` failed (`left: Some(4)`) | **No** (manual word-count typo in test) | Fixed expected counts |
| 9 | `fsm.elph` #1 | L55–L107 (19 errors) | `case mut m.state` mutably borrowed *all* of `m` for the whole `case` block, banning both disjoint fields (`m.cur_cmd`, `m.stats`) AND `m.state = ...` transitions | **YES — Major** (whole-struct borrow + lexical duration) | Return `Copy` `Action` enum from `case mut m.state`, then mutate/transition in a second `case` |

### 3.3 Detailed Breakdown of the Genuine Surprises
- **Surprise A — `case mut m.state` whole-struct freeze (`fsm.elph`, 19 errors):** Matching `case mut m.state` froze the entire root struct `m` (rejecting `m.stats.frames_err = ...` and `str.clear(mut m.cur_cmd)`) and held the freeze across payload-less arms (`Idle`, `ReadCmd`), rejecting `m.state = ReadCmd`. Switching to field-granular path freezing (matching `for x in mut s.a`) resolves the disjoint-field errors completely.
- **Surprise B — No unary `*` dereference (`text.elph`):** Reaching for `*v` on `v: &Int` failed to parse because Elephant has no `*` operator (`&T` auto-copies for `Copy` types and auto-derefs for `.field`/`case`). Even `STDLIB.md` prose wrote `*opt`. One line in the Mental Model prevents this completely.
- **Surprise C — Strict `Nil` typing + `Never` span shift (`workers.elph` & `graph.elph`):** Omitting `let _ =` before `chan.send(...)` (or `pool.set(...)`) inside a `case` arm paired with `None -> break` (`Never`) unified the `case` expression to `Bool` and reported `expected Nil, found Bool` on the `case` header **22 lines away** from the actual call.
- **Surprise D — `let`-bound raw string literal requires `&` (`text.elph`):** `let raw_logs = r"..."` creates an owned `String` local, so passing it to `str.each_line` needs `&raw_logs` per the one-sentence `String`/`StrView` rule. Diagnostic gave the exact fix immediately.
- **Missing Mental Model note — `?` operator (`parser.elph`):** Not mentioned in the Mental Model or `STDLIB.md`, producing ~100 lines of manual `case ... { Ok(...) -> ... Err(e) -> return Err(e) }` boilerplate.

### 3.4 What Worked Nicer Than Expected
1. **`parser.elph` (250 lines) passed `--asan` on Attempt #1 with zero errors** — recursive `Box(Expr)` ADTs, auto-deref through `&Box(Expr)`, `StrView` indexing, and `"{other}"` interpolation on custom enums all worked first try.
2. **Scoped multithreading (`workers.elph`)** — `thread.scope` with `spawn clone(jobs, results, done)` borrowing `&data` and `&stats` directly with zero `Arc` ceremony compiled cleanly and passed ASan.
3. **Zero-ceremony `&Copy` ergonomics** — once `*` was dropped, passing `&Handle(Node)` or `&Int` directly to `Copy` parameters worked seamlessly without deref noise.
4. **Zero-allocation `Map` lookups with `StrView` / literals** — `map.get(&freq, "on")` worked directly on `Map(String, Int)`.
5. **In-place `for f in mut m.frames`** — mutating struct fields directly in a loop worked on Attempt #1.
6. **Actionable diagnostics** — nearly every error printed the exact fix (`write '&raw_logs'`, `discard the value with 'let _ = ...'`, `borrow 'handles' with '&handles'`).

---

## 4. Spec Density Proposal (`SPEC.md` §2–§5)

### Current Breakdown
[SPEC.md](file:///home/justin/Projects/elephant/SPEC.md) is **434 lines / 51,551 bytes**, with **80% of its weight inside §2–§5** (many bullets are 150–250-word paragraphs listing edge cases and negative examples):

| Section | Current Lines | Proposed Lines | Notes |
|---|---:|---:|---|
| Title & Mental Model | 24 (L1–L24) | ~27 | Add 3 one-line consequences (see below) |
| §1 Lexical Structure | 32 (L25–L56) | ~25 | Move literal/escape edge cases to appendix |
| §2 Types | 95 (L57–L151) | ~35 | Table + 1 sentence per type/rule; move hash/eq exclusion matrices to appendix |
| §3 Bindings, Ownership & Drop | 34 (L152–L185) | ~18 | 1 sentence per rule |
| §4 Second-Class Borrows | 70 (L186–L255) | ~32 | Keep the 1-sentence `String`/`StrView` rule; move provenance lists & edge cases to appendix |
| §5 Control Flow & Patterns | 85 (L256–L340) | ~35 | 1 sentence per form; shrink after Pass 4 removals |
| §6–§10 (STDLIB link, C11, pkgs, FFI, tests, patterns) | 94 (L341–L434) | ~65 | Keep concise links and FFI/import syntax |
| **Total `SPEC.md`** | **434 (~51.5 KB)** | **~237 (~15 KB)** | **§2–§5 cut from 284 → ~120 lines (~58% lines / ~65% bytes)** |

### Proposed Restructuring
1. **Tighten the Mental Model (+3 one-line consequences):**
   - *"There is no unary `*` dereference operator; `&T` auto-copies for `Copy` types and auto-derefs for `.field` and `case`."* (Prevents Surprise B.)
   - *"`?` propagates `Err`/`None` out of `Result`/`Option`-returning functions."* (Prevents `parser.elph` boilerplate.)
   - *"Trailing expressions in `Nil`-typed positions (block tails, loop bodies, `Nil` `case` arms) must evaluate to `Nil`; use `let _ = expr` to discard a value."* (Prevents Surprise C.)
2. **Enforce "4 rules + 1 sentence per sub-rule" in `SPEC.md` §2–§5:** Move multi-line code examples, hashable-type exclusion lists, drop-flag corner cases, provenance propagation lists, and design rationale into a companion **`SPEC_APPENDIX.md`**. This keeps `SPEC.md` readable end-to-end in ~5 minutes and compact enough to drop into any fresh agent prompt.

---

## 5. Ranked Proposed Consolidations (8 Items Max)

Ordered by **impact & surprise reduction per migration cost**.

| Rank | Consolidation | Type | Non-Test Migration | Test Migration | Impact |
|---:|---|---|---:|---:|---|
| 1 | Field-granular freezing for `case &`/`case mut` (and `let v = &place`) | `merge` | **0** | **0** | Fixes Surprise A (19 errors in `fsm.elph`) |
| 2 | Propagate expected `Nil` into `case`/`if` arms (fix `Never` span shift) | `merge` | **0** | **0** | Fixes Surprise C (22-line span shift in `workers.elph`) |
| 3 | Unify `case (&a, mut b)` into ordinary `case` over per-element mode tuples | `merge` | **0** | **0** | Eliminates 110-word special rule (`33` compiler sites unchanged) |
| 4 | Tighten Mental Model (+3 lines) & split `SPEC.md` §2–§5 into `SPEC_APPENDIX.md` | `merge` | **0** (docs) | **0** | Fixes Surprises B, C, and missing `?`; cuts §2–§5 by ~65% bytes |
| 5 | Remove zero-use fn/helper sugar (default params, labeled fn calls, local nested `fn`, destructuring fn params, `mut x: T` owned params) | `remove` | **1** | **30** | Drops 5 syntax/typecheck features + `mut x: T` vs `x: mut T` confusion |
| 6 | Remove zero-use pattern/expr sugar (`if let`/`while let &&` chains, `case` guards, record update, `mut` in owned patterns, `*_get_with`; opt. `is`/`rev`) | `remove` | **0** (core 5) / **3** (+`is`,`rev`) | **67** / **92** | Cuts complex drop-flag/guard machinery + 2 contextual keywords |
| 7 | Infer `once` (`CapOnce`) on `fn(...)` params & remove `once fn` keyword | `infer`+`remove` | **0** | **3** | Applies Rule 4 to closures; deletes an unused keyword |
| 8 | Reject shadowing in-scope built-in/imported module names (`let wg = wg.new()`) | `merge` | **0** | **0**\* | Prevents silent module-qualifier clobbering (A6) |

*\*Verify no intentional shadowing tests exist when implementing #8.*

### Item Details

1. **Field-granular freezing for `case &place` / `case mut place` (and `let v = &place`)** (`merge`)
   - *Evidence:* Fresh-eyes Surprise A (`fsm.elph`, 19 errors). `for x in &s.a` / `for x in mut s.a` already use `for_freeze_paths` / `for_mut_freeze_paths` in [state.elph](file:///home/justin/Projects/elephant/compiler/borrowcheck/state.elph#L28-L31).
   - *Change:* Add path vectors to `case_freeze_spans` / `case_mut_freeze_spans` (and local `&` alias freezes) so matching `case mut m.state` only freezes `m.state`, allowing disjoint reads/mutations on `m.stats` and `m.cur_cmd`. Also evaluate releasing the freeze inside payload-less unit arms (e.g. `Idle -> m.state = ReadCmd`).
   - *Migration cost:* **0** non-test, **0** test call sites.
   - *Risk:* Low; existing soundness tests must continue rejecting overlapping field/parent mutations.

2. **Propagate expected `Nil` type into `case` / `if` arms** (`merge` / diagnostic fix)
   - *Evidence:* Fresh-eyes Surprise C (`workers.elph` L23 reported error caused at L45).
   - *Change:* When a `case` or `if` sits in a `Nil`-expected statement/loop position, propagate `Expected(Nil)` into each arm body so `chan.send(...)` is flagged directly instead of unifying with `Never` from `None -> break` and reporting on the `case` header.
   - *Migration cost:* **0** non-test, **0** test call sites.
   - *Risk:* Very low; strictly improves diagnostic location (check `tests/cli_test.elph` if any span expectation matches the old line).

3. **Unify `case (&a, mut b)` into ordinary `case` over per-element mode tuples** (`merge`)
   - *Evidence:* `33` compiler sites, `20` test sites; currently a 110-word special rule in `SPEC.md` §5.2 even though the implementation already handles mixed places/expressions.
   - *Change:* Document and unify the mental model: a tuple in `case`/`let`/`while let` scrutinee position keeps each element's own `&`/`mut`/owned mode using call-argument aliasing rules; second-class values remain disallowed inside stored tuple values.
   - *Migration cost:* **0** non-test, **0** test call sites.
   - *Risk:* None (pure conceptual + spec unification).

4. **Tighten Mental Model (+3 one-liners) & split `SPEC.md` §2–§5 with `SPEC_APPENDIX.md`** (`merge` / spec consolidation)
   - *Evidence:* Fresh-eyes Surprises B (`*v`), C (`Nil`), and `parser.elph` (~100 lines without `?`); §2–§5 = 284 lines / ~41.4 KB.
   - *Change:* Add the 3 missing one-liners to Mental Model; trim §2–§5 to ~120 lines (4 rules + 1 sentence per sub-rule) and move examples/edge-case matrices to `SPEC_APPENDIX.md`.
   - *Migration cost:* **0** code call sites (docs only).
   - *Risk:* None.

5. **Remove zero-use function-signature & helper sugar** (`remove`)
   - *Evidence:* Default params (`0` non-test / `3` tests), labeled fn calls (`0` / `3`), local nested `fn` (`0` / `14`), destructuring fn params (`0` / `4`), `mut x: T` owned params (`1` / `6`).
   - *Change:* Remove all 5 features from parser/typecheck/lowering while keeping labeled record constructors (`634` non-test), `let f = fn(...)` (`4` non-test), and `x: mut T` mut-borrow params.
   - *Migration cost:* **1** non-test site (`compiler/ir/pkg_unit.elph:404`) + **30** test sites.
   - *Risk:* Low; simplifies parser, typechecker, and removes the `mut x: T` vs `x: mut T` visual trap.

6. **Remove zero-use pattern / expression sugar** (`remove`)
   - *Evidence:* Core 5 — `if let`/`while let &&` chains (`0` non-test / `10` tests), `case` guards (`0` / `14`), record update `Type(..rec, f: v)` (`0` / `7`), `mut` in owned patterns (`0` / `26`), `vec.get_with`/`slice.get_with` (`0` / `10`). Optional contextual keywords — `expr is Pat` (`2` non-test / `10` tests) and `for ... rev` (`1` / `15`).
   - *Change:* Remove core 5 (keeping plain `while let pat = expr` with 4 example uses) and optionally remove `is` and `rev` (3 trivial edits: `compiler/ir/opt_cfg.elph:2088`, `compiler/ir/opt_passes.elph:5135`, `compiler/ir/opt_cfg.elph:2223`).
   - *Migration cost:* **0** non-test + **67** test sites for core 5 (**3** non-test + **92** test sites with `is` + `rev`).
   - *Risk:* Low; deletes substantial drop-flag, guard-borrow, and reverse-iterator code.

7. **Infer `once` (`CapOnce`) on `fn(...)` parameters and remove `once fn` syntax** (`infer` + `remove`)
   - *Evidence:* `0` non-test uses (`3` tests); already generalized beyond a built-in list in Pass 1.
   - *Change:* Record `CapOnce` per `fn`-typed parameter during checking (just like `CapEq`/`CapHash`/`CapOrd`/`CapClone`), allow move-capturing inline closures wherever a callee uses its callback at most once, and remove the `once fn` keyword.
   - *Migration cost:* **0** non-test + **3** test sites.
   - *Risk:* Public API trade-off — editing a `pub fn` body to invoke a callback twice becomes a breaking change for callers moving values into it (matching Elephant's existing implicit capability contract).

8. **Reject shadowing of in-scope built-in / imported module names** (`merge` / safety rule)
   - *Evidence:* Track A item A6 (`examples/workers.elph`, only hit in repo, already fixed).
   - *Change:* Emit a compile error when a `let` binding or parameter shadows an in-scope built-in or imported module name (unless warnings are added first).
   - *Migration cost:* **0** non-test, **0** test call sites (confirm during implementation).
   - *Risk:* Very low; prevents silent clobbering of module qualifiers.

### Notable Items Outside the Top 8
- **Optional cleanup — migrate trivial `vec.sort_by` → `vec.sort`:** **15** of the 44 non-test `vec.sort_by` sites are natural-order comparators (`str.cmp(a, b)` or `a - b`) that can now use `vec.sort` (added in Pass 2/3). No language change required.
- **Explicit owner choice — `get` / `get_clone` unification:** Unifying `get` over `Clone` would remove `get_clone` across all 6 containers at a cost of **131 non-test + 42 test call sites**; keeping the split preserves explicit allocation cost signaling.

---

## Decision Checklist (Awaiting Owner Approval)

Check which items to approve for Pass 4 (no code changes will be made until approved):

- [ ] **#1** Field-granular freezing for `case &`/`case mut` (and `let v = &place`) — *0 migration cost*
- [ ] **#2** Propagate expected `Nil` into `case`/`if` arms (fix `Never` span shift) — *0 migration cost*
- [ ] **#3** Unify `case (&a, mut b)` wording into ordinary per-element tuple `case` — *0 migration cost*
- [ ] **#4** Tighten Mental Model (+3 lines) & split `SPEC.md` §2–§5 into `SPEC_APPENDIX.md` — *docs only*
- [ ] **#5** Remove default params, labeled fn calls, local nested `fn`, destructuring fn params, `mut x: T` — *1 non-test, 30 tests*
- [ ] **#6a** Remove `if let`/`while let &&` chains, `case` guards, record update, `mut` in owned patterns, `*_get_with` — *0 non-test, 67 tests*
- [ ] **#6b** Also remove contextual `expr is Pat` and `for ... rev` — *3 non-test, 25 tests*
- [ ] **#7** Infer `once` (`CapOnce`) & remove `once fn` keyword — *0 non-test, 3 tests*
- [ ] **#8** Reject shadowing built-in/imported module names — *0 non-test*
- [ ] **`get` / `get_clone`:** **(A)** Keep split & drop `*_get_with` *(recommended)* / **(B)** Unify `get` over `Clone` *(131 non-test, 42 tests)*
- [ ] **Optional:** Migrate 15 trivial `vec.sort_by` sites to `vec.sort`
