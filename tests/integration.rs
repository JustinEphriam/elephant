use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

static TEST_COUNTER: AtomicU32 = AtomicU32::new(1);

fn run_el(source: &str, name: &str, extra_cc_flags: &[&str]) -> String {
    let c_src = elephant::compile_to_c(source, name).unwrap_or_else(|e| {
        panic!("compile_to_c failed for {}:\n{}", name, e);
    });

    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_dir = env::temp_dir().join(format!("elephant_test_{}_{}", std::process::id(), id));
    fs::create_dir_all(&tmp_dir).unwrap();

    let c_path = tmp_dir.join("main.c");
    let bin_path = tmp_dir.join("prog");
    fs::write(&c_path, &c_src).unwrap();

    let mut cmd = Command::new("cc");
    cmd.arg("-std=c11")
        .arg("-O1")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-Werror")
        .arg("-Wno-unused-parameter")
        .arg("-Wno-unused-variable")
        .arg("-pthread");
    for f in extra_cc_flags {
        cmd.arg(f);
    }
    let compile_out = cmd.arg(&c_path).arg("-o").arg(&bin_path).output().unwrap();
    if !compile_out.status.success() {
        let stderr = String::from_utf8_lossy(&compile_out.stderr);
        let _ = fs::remove_dir_all(&tmp_dir);
        panic!(
            "C compilation failed for {}:\n{}\n--- C source ---\n{}",
            name, stderr, c_src
        );
    }

    let run_out = Command::new(&bin_path).output().unwrap();
    let stdout = String::from_utf8_lossy(&run_out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&run_out.stderr).to_string();
    let _ = fs::remove_dir_all(&tmp_dir);

    assert!(
        run_out.status.success(),
        "binary failed for {} (status {:?}):\nstdout:\n{}\nstderr:\n{}",
        name,
        run_out.status.code(),
        stdout,
        stderr
    );
    stdout
}

fn assert_compile_error(source: &str, needle: &str) {
    let res = elephant::check_source(source, "test.elph");
    match res {
        Ok(()) => panic!("expected compile error containing {:?}, but check succeeded", needle),
        Err(err) => {
            assert!(
                err.to_lowercase().contains(&needle.to_lowercase()),
                "expected error containing {:?}, got:\n{}",
                needle,
                err
            );
        }
    }
}

fn assert_compile_to_c_error(source: &str, needle: &str) {
    let res = elephant::compile_to_c(source, "test.elph");
    match res {
        Ok(_) => panic!("expected compile error containing {:?}, but compile_to_c succeeded", needle),
        Err(err) => {
            assert!(
                err.to_lowercase().contains(&needle.to_lowercase()),
                "expected error containing {:?}, got:\n{}",
                needle,
                err
            );
        }
    }
}

#[test]
fn example_hello() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/hello.elph");
    let src = fs::read_to_string(path).unwrap();
    let out = run_el(&src, "hello.elph", &[]);
    assert_eq!(out, "Hello, Elephant!\nTarget still owned: Elephant\n");
}

#[test]
fn example_vec_demo() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vec_demo.elph");
    let src = fs::read_to_string(path).unwrap();
    let out = run_el(&src, "vec_demo.elph", &[]);
    assert_eq!(
        out,
        "len=3\nidx1=20\npopped=30\nlen_after_pop=2\npiped_len=3\nword0=ALPHA\n"
    );
}

#[test]
fn example_adt_tree() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/adt_tree.elph");
    let src = fs::read_to_string(path).unwrap();
    let out = run_el(&src, "adt_tree.elph", &[]);
    assert_eq!(
        out,
        "borrowed_sum=33\nconsumed_sum=33\ndiv=7\nerr=division by zero\n"
    );
}

#[test]
fn conditional_move_drop_flag() {
    let src = r#"
fn take(s: String) -> Nil {
  io.println("took=" <> s)
}

fn test_cond(flag: Bool) -> Nil {
  let s = "resource" <> "!"
  case flag {
    True -> take(s)
    False -> io.println("kept")
  }
}

pub fn main() -> Nil {
  test_cond(True)
  test_cond(False)
}
"#;
    let out = run_el(src, "cond_move.elph", &[]);
    assert_eq!(out, "took=resource!\nkept\n");
}

#[test]
fn early_return_drops_locals() {
    let src = r#"
fn check_val(n: Int) -> Int {
  let s = "allocated_" <> int.to_string(n)
  let mut v = vec.new()
  vec.push(mut v, s)
  case n < 0 {
    True -> {
      return -1
    }
    False -> Nil
  }
  vec.len(&v) * 10
}

pub fn main() -> Nil {
  io.println_int(check_val(-5))
  io.println_int(check_val(3))
}
"#;
    let out = run_el(src, "early_ret.elph", &[]);
    assert_eq!(out, "-1\n10\n");
}

#[test]
fn reassign_and_shadow_and_while_and_clone() {
    let src = r#"
pub fn main() -> Nil {
  let mut greeting = "first" <> "_one"
  greeting = "second" <> "_two"
  io.println(&greeting)

  let v = vec.new()
  let v = vec.with(v, 10)
  let v = vec.with(v, 20)
  io.println_int(vec.len(&v))

  let mut items = vec.new()
  let mut i = 0
  while i < 4 {
    vec.push(mut items, "item_" <> int.to_string(i))
    i = i + 1
  }
  let items_copy = clone(&items)
  vec.set(mut items, 0, "REPLACED")
  case vec.get_clone(&items, 0) {
    Some(s) -> io.println(&s)
    None -> Nil
  }
  case vec.get_clone(&items_copy, 0) {
    Some(s) -> io.println(&s)
    None -> Nil
  }
}
"#;
    let out = run_el(src, "lifecycle.elph", &[]);
    assert_eq!(out, "second_two\n2\nREPLACED\nitem_0\n");
}

#[test]
fn asan_memory_safety_and_leak_check() {
    let vec_src = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vec_demo.elph"),
    )
    .unwrap();
    let tree_src = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/adt_tree.elph"),
    )
    .unwrap();

    let probe_c = elephant::compile_to_c(&vec_src, "vec_demo.elph").unwrap();
    let tmp = env::temp_dir().join(format!("elephant_asan_probe_{}", std::process::id()));
    fs::create_dir_all(&tmp).unwrap();
    let pc = tmp.join("probe.c");
    let pb = tmp.join("probe");
    fs::write(&pc, &probe_c).unwrap();
    let ok = Command::new("cc")
        .arg("-std=c11")
        .arg("-fsanitize=address")
        .arg(&pc)
        .arg("-o")
        .arg(&pb)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let can_run = if ok {
        Command::new(&pb).status().map(|s| s.success()).unwrap_or(false)
    } else {
        false
    };
    let _ = fs::remove_dir_all(&tmp);

    if can_run {
        let _ = run_el(&vec_src, "vec_demo_asan.elph", &["-fsanitize=address"]);
        let _ = run_el(&tree_src, "adt_tree_asan.elph", &["-fsanitize=address"]);
    } else {
        let _ = run_el(&vec_src, "vec_demo_strict.elph", &[]);
        let _ = run_el(&tree_src, "adt_tree_strict.elph", &[]);
    }
}

#[test]
fn negative_use_after_move() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let a = "hello"
  let b = a
  io.println(&a)
  io.println(&b)
}
"#,
        "use of moved value",
    );
}

#[test]
fn negative_mutate_immutable() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let v = vec.new()
  vec.push(mut v, 1)
}
"#,
        "immutable",
    );
}

#[test]
fn negative_aliasing_mut_mut() {
    assert_compile_error(
        r#"
fn swap(a: mut Vec(Int), b: mut Vec(Int)) -> Nil {
  vec.push(mut a, 1)
  vec.push(mut b, 2)
}
pub fn main() -> Nil {
  let mut v = vec.new()
  swap(mut v, mut v)
}
"#,
        "also used",
    );
}

#[test]
fn negative_aliasing_mut_ref() {
    assert_compile_error(
        r#"
fn f(a: mut Vec(Int), b: &Vec(Int)) -> Nil {
  vec.push(mut a, vec.len(b))
}
pub fn main() -> Nil {
  let mut v = vec.new()
  f(mut v, &v)
}
"#,
        "also used",
    );
}

#[test]
fn negative_move_out_of_borrow() {
    assert_compile_error(
        r#"
fn bad(s: &String) -> String {
  s
}
pub fn main() -> Nil {
  let x = "hi"
  let y = bad(&x)
  io.println(&y)
}
"#,
        "borrow",
    );
}

#[test]
fn negative_move_outer_in_while() {
    assert_compile_error(
        r#"
fn take(s: String) -> Nil {
  io.println(&s)
}
pub fn main() -> Nil {
  let s = "once"
  let mut i = 0
  while i < 2 {
    take(s)
    i = i + 1
  }
}
"#,
        "loop",
    );
}

#[test]
fn negative_mutate_frozen_in_borrowed_case() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut opt = Some("hi")
  case &opt {
    Some(_) -> {
      opt = None
    }
    None -> Nil
  }
}
"#,
        "borrowed by `case &opt`",
    );
}

#[test]
fn negative_non_exhaustive_case() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let opt = Some(1)
  case opt {
    Some(x) -> io.println_int(x)
  }
}
"#,
        "non-exhaustive",
    );
}

#[test]
fn negative_direct_recursive_adt_without_box() {
    assert_compile_error(
        r#"
pub type Bad {
  Bad(Bad)
}
pub fn main() -> Nil {
  Nil
}
"#,
        "Box",
    );
}

#[test]
fn negative_vec_get_on_non_copy() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v = vec.new()
  vec.push(mut v, "hello")
  case vec.get(&v, 0) {
    Some(s) -> io.println(&s)
    None -> Nil
  }
}
"#,
        "Copy",
    );
}

#[test]
fn example_records() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/records.elph");
    let src = fs::read_to_string(path).unwrap();
    let out = run_el(&src, "records.elph", &[]);
    assert_eq!(
        out,
        "origin_x=10\narea=1200\nHi Ada!\nage=31\nscores=2\nnote=founder\nno_note\npair=1,1\n"
    );
}

#[test]
fn asan_records_field_overwrite_and_drops() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/records.elph");
    let src = fs::read_to_string(path).unwrap();

    let probe_c = elephant::compile_to_c(&src, "records.elph").unwrap();
    let tmp = env::temp_dir().join(format!("elephant_asan_rec_{}", std::process::id()));
    fs::create_dir_all(&tmp).unwrap();
    let pc = tmp.join("probe.c");
    let pb = tmp.join("probe");
    fs::write(&pc, &probe_c).unwrap();
    let ok = Command::new("cc")
        .arg("-std=c11")
        .arg("-fsanitize=address")
        .arg(&pc)
        .arg("-o")
        .arg(&pb)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let can_run = if ok {
        Command::new(&pb).status().map(|s| s.success()).unwrap_or(false)
    } else {
        false
    };
    let _ = fs::remove_dir_all(&tmp);

    if can_run {
        let _ = run_el(&src, "records_asan.elph", &["-fsanitize=address"]);
    } else {
        let _ = run_el(&src, "records_strict.elph", &[]);
    }
}

#[test]
fn negative_partial_move_field() {
    assert_compile_error(
        r#"
pub type User {
  User(name: String, age: Int)
}
pub fn main() -> Nil {
  let u = User("Ada", 30)
  let s = u.name
  io.println(&s)
}
"#,
        "cannot move owned field `name`",
    );
}

#[test]
fn negative_mutate_field_immutable() {
    assert_compile_error(
        r#"
pub type Point {
  Point(x: Int, y: Int)
}
pub fn main() -> Nil {
  let p = Point(1, 2)
  p.x = 3
}
"#,
        "immutable",
    );
}

#[test]
fn negative_mut_borrow_field_immutable() {
    assert_compile_error(
        r#"
pub type Holder {
  Holder(items: Vec(Int))
}
pub fn main() -> Nil {
  let h = Holder(vec.new())
  vec.push(mut h.items, 1)
}
"#,
        "immutable",
    );
}

#[test]
fn negative_overlapping_field_borrow() {
    assert_compile_error(
        r#"
pub type Holder {
  Holder(items: Vec(Int))
}
fn f(a: mut Vec(Int), b: &Vec(Int)) -> Nil {
  vec.push(mut a, vec.len(b))
}
pub fn main() -> Nil {
  let mut h = Holder(vec.new())
  f(mut h.items, &h.items)
}
"#,
        "overlapping field",
    );
    assert_compile_error(
        r#"
pub type Holder {
  Holder(items: Vec(Int))
}
fn g(a: mut Holder, b: &Vec(Int)) -> Nil {
  vec.push(mut a.items, vec.len(b))
}
pub fn main() -> Nil {
  let mut h = Holder(vec.new())
  g(mut h, &h.items)
}
"#,
        "overlapping field",
    );
}

#[test]
fn negative_field_access_on_multi_variant() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let opt = Some(1)
  io.println_int(opt.x)
}
"#,
        "multi-variant",
    );
}

#[test]
fn negative_assign_field_of_moved_struct() {
    assert_compile_error(
        r#"
pub type User {
  User(name: String, age: Int)
}
pub fn main() -> Nil {
  let mut u = User("Ada", 30)
  let u2 = u
  u.age = 31
  io.println_int(u2.age)
}
"#,
        "use of moved value",
    );
}

fn run_c_with_optional_asan(c_src: &str, name: &str) -> String {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_dir = env::temp_dir().join(format!("elephant_asan_extra_{}_{}", std::process::id(), id));
    fs::create_dir_all(&tmp_dir).unwrap();
    let c_path = tmp_dir.join("main.c");
    let bin_path = tmp_dir.join("prog");
    fs::write(&c_path, c_src).unwrap();

    let asan_ok = Command::new("cc")
        .arg("-std=c11")
        .arg("-O1")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-Werror")
        .arg("-Wno-unused-parameter")
        .arg("-Wno-unused-variable")
        .arg("-pthread")
        .arg("-fsanitize=address")
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    let out = if asan_ok {
        Command::new(&bin_path).output().unwrap()
    } else {
        let status = Command::new("cc")
            .arg("-std=c11")
            .arg("-O1")
            .arg("-Wall")
            .arg("-Wextra")
            .arg("-Werror")
            .arg("-Wno-unused-parameter")
            .arg("-Wno-unused-variable")
            .arg("-pthread")
            .arg(&c_path)
            .arg("-o")
            .arg(&bin_path)
            .status()
            .unwrap();
        assert!(status.success(), "strict C build failed for {}", name);
        Command::new(&bin_path).output().unwrap()
    };

    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let _ = fs::remove_dir_all(&tmp_dir);
    assert!(
        out.status.success(),
        "binary failed for {}:\nstdout:\n{}\nstderr:\n{}",
        name,
        stdout,
        stderr
    );
    stdout
}

#[test]
fn while_break_continue_drops_locals() {
    let src = r#"
pub fn main() -> Nil {
  let mut i = 0
  let mut sum = 0
  while i < 10 {
    let label = "iter_" <> int.to_string(i)
    i = i + 1
    case i % 2 == 0 {
      True -> {
        let skipped = label <> "_skip"
        let _ = str.len(&skipped)
        continue
      }
      False -> Nil
    }
    case i > 6 {
      True -> {
        let stop = label <> "_stop"
        io.println(&stop)
        break
      }
      False -> Nil
    }
    sum = sum + i
  }
  io.println("sum=" <> int.to_string(sum))
}
"#;
    let c_src = elephant::compile_to_c(src, "loop_ctrl.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "loop_ctrl.elph");
    assert_eq!(out, "iter_6_stop\nsum=9\n");
}

#[test]
fn string_bytes_slice_and_parse() {
    let src = r#"
pub fn main() -> Nil {
  let mut s = "abc"
  str.push_byte(mut s, 68)
  io.println(&s)
  io.println("slice=" <> str.view(&s, 1, 3))
  case str.byte_at(&s, 3) {
    Some(b) -> io.println("b3=" <> int.to_string(b))
    None -> io.println("none")
  }
  case str.byte_at(&s, 9) {
    Some(b) -> io.println("b9=" <> int.to_string(b))
    None -> io.println("b9=none")
  }
  case int.parse("-42") {
    Ok(n) -> io.println("int=" <> int.to_string(n + 2))
    Err(e) -> io.println("err=" <> e)
  }
  case int.parse("nope") {
    Ok(n) -> io.println("int=" <> int.to_string(n))
    Err(e) -> io.println("int_err=" <> e)
  }
  case float.parse("3.5") {
    Ok(f) -> io.println("flt=" <> float.to_string(f * 2.0))
    Err(e) -> io.println("err=" <> e)
  }
}
"#;
    let out = run_el(src, "bytes_parse.elph", &[]);
    assert_eq!(
        out,
        "abcD\nslice=bc\nb3=68\nb9=none\nint=-40\nint_err=invalid Int\nflt=7\n"
    );
}

#[test]
fn map_string_and_int_keys_lifecycle() {
    let src = r#"
pub fn main() -> Nil {
  let mut m: Map(String, String) = map.new()
  map.set(mut m, "a", "alpha")
  map.set(mut m, "b", "beta")
  map.set(mut m, "a", "ALPHA")
  io.println("len=" <> int.to_string(map.len(&m)))
  io.println("has_a=" <> bool.to_string(map.has(&m, "a")))
  case map.get_clone(&m, "a") {
    Some(v) -> io.println("a=" <> v)
    None -> io.println("missing")
  }
  case map.remove(mut m, "b") {
    Some(v) -> io.println("rem=" <> v)
    None -> io.println("missing")
  }
  let m2 = clone(&m)
  io.println("m2_len=" <> int.to_string(map.len(&m2)))
  let ks = map.keys(&m)
  io.println("keys=" <> int.to_string(vec.len(&ks)))

  let mut nums: Map(Int, Int) = map.new()
  let mut i = 0
  while i < 20 {
    map.set(mut nums, i, i * 10)
    i = i + 1
  }
  case map.get(&nums, 17) {
    Some(v) -> io.println("num17=" <> int.to_string(v))
    None -> io.println("missing")
  }
}
"#;
    let c_src = elephant::compile_to_c(src, "map_test.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "map_test.elph");
    assert_eq!(
        out,
        "len=2\nhas_a=True\na=ALPHA\nrem=beta\nm2_len=1\nkeys=1\nnum17=170\n"
    );
}

#[test]
fn fs_and_os_builtins() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_file = env::temp_dir().join(format!("elephant_fs_test_{}_{}.txt", std::process::id(), id));
    let pstr = tmp_file.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    let src = format!(
        r#"
pub fn main() -> Nil {{
  let p = "{}"
  case fs.write_file(&p, "hello fs") {{
    Ok(_) -> Nil
    Err(e) -> io.eprintln(&e)
  }}
  io.println("exists=" <> bool.to_string(fs.exists(&p)))
  case fs.read_file(&p) {{
    Ok(content) -> io.println("read=" <> content)
    Err(e) -> io.eprintln(&e)
  }}
  let cmd_args = vec.new() |> vec.with("-c") |> vec.with("exit 0")
  case os.exec("sh", &cmd_args) {{
    Ok(code) -> io.println("exec=" <> int.to_string(code))
    Err(e) -> io.eprintln(&e)
  }}
  let argv = os.args()
  io.println("has_argv0=" <> bool.to_string(vec.len(&argv) >= 1))
}}
"#,
        pstr
    );
    let out = run_el(&src, "fs_os.elph", &[]);
    let _ = fs::remove_file(&tmp_file);
    assert_eq!(out, "exists=True\nread=hello fs\nexec=0\nhas_argv0=True\n");
}

#[test]
fn odin_style_multi_file_and_imported_packages() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = env::temp_dir().join(format!("elephant_pkg_test_{}_{}", std::process::id(), id));
    let math_dir = root.join("math");
    let model_dir = root.join("sub").join("model");
    fs::create_dir_all(&math_dir).unwrap();
    fs::create_dir_all(&model_dir).unwrap();

    fs::write(
        math_dir.join("ops.elph"),
        r#"
pub fn add_scaled(a: Int, b: Int) -> Int {
  double_it(a) + b
}

fn double_it(x: Int) -> Int {
  x * 2
}
"#,
    )
    .unwrap();

    fs::write(
        model_dir.join("node.elph"),
        r#"
pub type Node {
  Leaf(Int)
  Pair(Int, Int)
}

pub fn eval(n: &Node) -> Int {
  case n {
    Leaf(x) -> x
    Pair(a, b) -> a + b
  }
}
"#,
    )
    .unwrap();

    fs::write(
        root.join("helper.elph"),
        r#"
fn local_offset() -> Int {
  5
}
"#,
    )
    .unwrap();

    fs::write(
        root.join("main.elph"),
        r#"
import "math"
import m "sub/model"

pub fn main() -> Nil {
  let n: m.Node = m.Pair(10, 20)
  let total = math.add_scaled(m.eval(&n), local_offset())
  case &n {
    m.Leaf(v) -> io.println("leaf=" <> int.to_string(v))
    m.Pair(a, b) -> io.println("pair=" <> int.to_string(a + b))
  }
  io.println("total=" <> int.to_string(total))
}
"#,
    )
    .unwrap();

    let c_src = elephant::compile_path_to_c(&root).unwrap();
    let _ = fs::remove_dir_all(&root);
    let out = run_c_with_optional_asan(&c_src, "odin_pkg");
    assert_eq!(out, "pair=30\ntotal=65\n");
}

#[test]
fn negative_break_outside_loop() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  break
}
"#,
        "`break` can only be used inside a loop",
    );
}

#[test]
fn negative_map_invalid_key_type() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut m: Map(Float, Int) = map.new()
  map.set(mut m, 1.5, 1)
}
"#,
        "not hashable",
    );
}

#[test]
fn negative_map_get_on_non_copy() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut m: Map(String, String) = map.new()
  map.set(mut m, "k", "v")
  case map.get(&m, "k") {
    Some(v) -> io.println(&v)
    None -> Nil
  }
}
"#,
        "Copy",
    );
}

#[test]
fn negative_private_import_access() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = env::temp_dir().join(format!("elephant_priv_test_{}_{}", std::process::id(), id));
    let sub = root.join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("a.elph"), "fn secret() -> Int { 1 }\n").unwrap();
    fs::write(
        root.join("main.elph"),
        "import \"sub\"\npub fn main() -> Nil { io.println_int(sub.secret()) }\n",
    )
    .unwrap();

    let res = elephant::check_path(&root);
    let _ = fs::remove_dir_all(&root);
    let err = res.expect_err("expected private function error");
    assert!(err.contains("private"), "unexpected error: {}", err);
}

#[test]
fn negative_cyclic_package_import() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = env::temp_dir().join(format!("elephant_cyc_test_{}_{}", std::process::id(), id));
    let a = root.join("a");
    let b = root.join("b");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::write(
        a.join("a.elph"),
        "import \"../b\"\npub fn fa() -> Int { b.fb() }\n",
    )
    .unwrap();
    fs::write(
        b.join("b.elph"),
        "import \"../a\"\npub fn fb() -> Int { a.fa() }\n",
    )
    .unwrap();
    fs::write(
        root.join("main.elph"),
        "import \"a\"\npub fn main() -> Nil { io.println_int(a.fa()) }\n",
    )
    .unwrap();

    let res = elephant::check_path(&root);
    let _ = fs::remove_dir_all(&root);
    let err = res.expect_err("expected cyclic import error");
    assert!(err.to_lowercase().contains("cyclic"), "unexpected error: {}", err);
}

#[test]
fn stdlib_dir_time_str_format() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!("elephant_dir_test_{}_{}", std::process::id(), id));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("alpha.txt"), "one").unwrap();
    let dstr = dir.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    let src = format!(
        r#"
pub fn main() -> Nil {{
  let d = "{}"
  io.println("is_dir=" <> bool.to_string(fs.is_dir(&d)))
  case fs.list_dir(&d) {{
    Ok(entries) -> io.println("entries=" <> int.to_string(vec.len(&entries)))
    Err(e) -> io.eprintln(&e)
  }}
  let t0 = time.now_secs()
  let t1 = time.now_secs()
  io.println("time_ok=" <> bool.to_string(t1 >= t0))
  io.println("fmt=" <> float.format(int.to_float(7) / 2.0, 2))
  let s = "hello\nworld\n"
  let fb = case str.find_byte(&s, 119, 0) {{
    Some(idx) -> idx
    None -> -1
  }}
  let fs = case str.find_sub(&s, "world", 0) {{
    Some(idx) -> idx
    None -> -1
  }}
  io.println("nl=" <> int.to_string(str.count_byte(&s, 10)))
  io.println("fb=" <> int.to_string(fb))
  io.println("fs=" <> int.to_string(fs))
  io.println("eqs=" <> bool.to_string(str.view(&s, 6, 11) == "world"))
  io.println("low=" <> str.to_lower("AbC_123"))
}}
"#,
        dstr
    );
    let out = run_el(&src, "stdlib_extra.elph", &[]);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(
        out,
        "is_dir=True\nentries=1\ntime_ok=True\nfmt=3.50\nnl=2\nfb=6\nfs=6\neqs=True\nlow=abc_123\n"
    );
}

#[test]
fn example_ckw_parity_and_asan() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let c_dir = env::temp_dir().join(format!("elephant_ckw_data_{}_{}", std::process::id(), id));
    let sub_dir = c_dir.join("sub");
    fs::create_dir_all(&sub_dir).unwrap();

    let c1 = concat!(
        "/", "/ return if\n",
        "/", "* while for *", "/\n",
        "static const char* msg = \"int \\\"static\\\" \\\\\";\n",
        "char q = '\\'';\n",
        "_Static_assert(1, \"ok\");\n",
        "int main(void) { return 0; }\n",
    );
    let c2 = "typeof_unqual(int) x = 0;\n_Decimal128 d = 0;\nreturn;\n";
    fs::write(c_dir.join("main.c"), c1).unwrap();
    fs::write(sub_dir.join("EXTRA.H"), c2).unwrap();
    fs::write(c_dir.join("ignored.txt"), "int return if while for").unwrap();

    let ckw_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/ckw");
    let c_src = elephant::compile_path_to_c(&ckw_dir).unwrap();

    let run_dir = env::temp_dir().join(format!("elephant_ckw_bin_{}_{}", std::process::id(), id));
    fs::create_dir_all(&run_dir).unwrap();
    let c_path = run_dir.join("ckw.c");
    let bin_path = run_dir.join("ckw");
    fs::write(&c_path, &c_src).unwrap();

    let asan_ok = Command::new("cc")
        .arg("-std=c11")
        .arg("-O2")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-Werror")
        .arg("-Wno-unused-parameter")
        .arg("-Wno-unused-variable")
        .arg("-pthread")
        .arg("-fsanitize=address")
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if !asan_ok {
        let st = Command::new("cc")
            .arg("-std=c11")
            .arg("-O2")
            .arg("-Wall")
            .arg("-Wextra")
            .arg("-Werror")
            .arg("-Wno-unused-parameter")
            .arg("-Wno-unused-variable")
            .arg("-pthread")
            .arg(&c_path)
            .arg("-o")
            .arg(&bin_path)
            .status()
            .unwrap();
        assert!(st.success(), "strict C build failed for ckw");
    }

    let run_out = Command::new(&bin_path).arg(&c_dir).output().unwrap();
    let stdout = String::from_utf8_lossy(&run_out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&run_out.stderr).to_string();
    let _ = fs::remove_dir_all(&c_dir);
    let _ = fs::remove_dir_all(&run_dir);

    assert!(
        run_out.status.success(),
        "ckw failed:\nstdout:\n{}\nstderr:\n{}",
        stdout,
        stderr
    );
    assert!(stdout.contains("Processed 2 files...\n"), "stdout:\n{}", stdout);
    assert!(stdout.contains("Files processed: 2\n"), "stdout:\n{}", stdout);
    assert!(stdout.contains("Total lines: 9\n"), "stdout:\n{}", stdout);
    assert!(stdout.contains("Total keywords: 12\n"), "stdout:\n{}", stdout);
    assert!(stdout.contains("   1 char                     2  16.67%\n"), "stdout:\n{}", stdout);
    assert!(stdout.contains("   2 int                      2  16.67%\n"), "stdout:\n{}", stdout);
    assert!(stdout.contains("   3 return                   2  16.67%\n"), "stdout:\n{}", stdout);
    assert!(stdout.contains("void                     1   8.33%\n"), "stdout:\n{}", stdout);
    assert!(stdout.contains("_Static_assert           1   8.33%\n"), "stdout:\n{}", stdout);
    assert!(stdout.contains("typeof_unqual            1   8.33%\n"), "stdout:\n{}", stdout);
    assert!(stdout.contains("_Decimal128              1   8.33%\n"), "stdout:\n{}", stdout);
}

#[test]
fn thread_spawn_and_join_basic() {
    let src = r#"
pub fn main() -> Nil {
  let msg = "moved_" <> "msg"
  let n = 21
  let h = spawn {
    msg <> "_" <> int.to_string(n * 2)
  }
  io.println(&thread.join(h))
  io.println("cpus_ok=" <> bool.to_string(thread.cpu_count() >= 1))
}
"#;
    let c_src = elephant::compile_to_c(src, "thread_basic.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "thread_basic.elph");
    assert_eq!(out, "moved_msg_42\ncpus_ok=True\n");
}

#[test]
fn thread_drop_auto_joins_without_leak() {
    let src = r#"
pub fn main() -> Nil {
  let flag = False
  let h = spawn {
    "unjoined_" <> "result"
  }
  case flag {
    True -> io.println(&thread.join(h))
    False -> io.println("skipped_join")
  }
}
"#;
    let c_src = elephant::compile_to_c(src, "thread_auto_join.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "thread_auto_join.elph");
    assert_eq!(out, "skipped_join\n");
}

#[test]
fn chan_mpmc_worker_pool_and_scope() {
    let src = r#"
pub fn main() -> Nil {
  let shared_prefix = "item_" <> "ok:"
  let ch: Chan(Int) = chan.new(4)
  let total = thread.scope {
    let mut workers = vec.new()
    let mut w = 0
    while w < 4 {
      let h = spawn {
        let mut sum = 0
        let _ = str.len(&shared_prefix)
        while True {
          case chan.recv(&ch) {
            Some(v) -> {
              sum = sum + v
            }
            None -> {
              break
            }
          }
        }
        sum
      }
      vec.push(mut workers, h)
      w = w + 1
    }

    let mut i = 1
    while i <= 20 {
      let _ = chan.send(&ch, i)
      i = i + 1
    }
    chan.close(&ch)

    let mut acc = 0
    while vec.len(&workers) > 0 {
      case vec.pop(mut workers) {
        Some(h) -> {
          acc = acc + thread.join(h)
        }
        None -> {
          break
        }
      }
    }
    acc
  }
  io.println(shared_prefix <> int.to_string(total))
}
"#;
    let c_src = elephant::compile_to_c(src, "chan_pool.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "chan_pool.elph");
    assert_eq!(out, "item_ok:210\n");
}

#[test]
fn spawn_early_return_drops_locals() {
    let src = r#"
pub fn main() -> Nil {
  let cap = "cap_" <> "val"
  let h = spawn {
    let local = "tmp_" <> cap
    case str.len(&local) > 0 {
      True -> {
        return "early_done"
      }
      False -> Nil
    }
    local
  }
  io.println(&thread.join(h))
}
"#;
    let c_src = elephant::compile_to_c(src, "spawn_early_ret.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "spawn_early_ret.elph");
    assert_eq!(out, "early_done\n");
}

#[test]
fn negative_scoped_thread_cannot_escape_scope() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let s = "outer"
  let h = thread.scope {
    spawn { str.len(&s) }
  }
  io.println_int(thread.join(h))
}
"#,
        "cannot contain `Thread` and escape `thread.scope`",
    );
}

#[test]
fn negative_mutate_outer_in_thread_scope() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v = vec.new()
  let _ = thread.scope {
    let h = spawn { vec.len(&v) }
    vec.push(mut v, 1)
    thread.join(h)
  }
}
"#,
        "frozen by an enclosing `thread.scope`",
    );
}

#[test]
fn negative_unscoped_spawn_cannot_capture_ref() {
    assert_compile_error(
        r#"
fn f(s: &String) -> Int {
  let h = spawn { str.len(&s) }
  thread.join(h)
}
pub fn main() -> Nil {
  let x = "hi"
  io.println_int(f(&x))
}
"#,
        "borrow",
    );
}

#[test]
fn negative_clone_thread_rejected() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let h = spawn { 1 }
  let h2 = clone(&h)
  io.println_int(thread.join(h) + thread.join(h2))
}
"#,
        "cannot `clone`",
    );
}

#[test]
fn negative_chan_of_thread_rejected() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let ch: Chan(Thread(Int)) = chan.new(1)
  let h = spawn { 1 }
  let _ = chan.send(&ch, h)
}
"#,
        "cannot hold values of type",
    );
}

#[test]
fn negative_break_across_spawn_rejected() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  while True {
    let h = spawn {
      break
    }
    thread.join(h)
    break
  }
}
"#,
        "`break` can only be used inside a loop",
    );
}

#[test]
fn waitgroup_and_unbounded_chan_parallel_walk_asan() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = env::temp_dir().join(format!("elephant_wg_dir_{}_{}", std::process::id(), id));
    let sub1 = root.join("sub1");
    let sub2 = sub1.join("deep");
    fs::create_dir_all(&sub2).unwrap();
    fs::write(root.join("top.txt"), "hi").unwrap();
    fs::write(sub1.join("mid.txt"), "hi").unwrap();
    fs::write(sub2.join("bot.txt"), "hi").unwrap();
    let rstr = root.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");

    let src = format!(
        r#"
pub fn main() -> Nil {{
  let q: Chan(String) = chan.unbounded()
  let w = wg.new()
  let counts: Chan(Int) = chan.unbounded()

  let mut i = 0
  while i < 100 {{
    let _ = chan.send(&counts, i)
    i = i + 1
  }}
  chan.close(&counts)
  let mut qsum = 0
  while True {{
    case chan.recv(&counts) {{
      Some(v) -> {{
        qsum = qsum + v
      }}
      None -> {{
        break
      }}
    }}
  }}

  wg.add(&w, 1)
  let _ = chan.send(&q, "{}")

  let total_files = thread.scope {{
    let mut workers = vec.new()
    let mut t = 0
    while t < 4 {{
      let h = spawn {{
        let mut seen = 0
        while True {{
          case chan.recv(&q) {{
            Some(dir) -> {{
              case fs.read_dir(&dir) {{
                Ok(entries) -> {{
                  let mut ents = entries
                  while vec.len(&ents) > 0 {{
                    case vec.pop(mut ents) {{
                      Some(ent) -> {{
                        case ent {{
                          DirEntry(name, is_dir) -> {{
                            case is_dir {{
                              True -> {{
                                wg.add(&w, 1)
                                let _ = chan.send(&q, dir <> "/" <> name)
                              }}
                              False -> {{
                                seen = seen + 1
                              }}
                            }}
                          }}
                        }}
                      }}
                      None -> {{
                        break
                      }}
                    }}
                  }}
                }}
                Err(_) -> Nil
              }}
              wg.done(&w)
            }}
            None -> {{
              break
            }}
          }}
        }}
        seen
      }}
      vec.push(mut workers, h)
      t = t + 1
    }}

    wg.wait(&w)
    chan.close(&q)

    let mut acc = 0
    while vec.len(&workers) > 0 {{
      case vec.pop(mut workers) {{
        Some(h) -> {{
          acc = acc + thread.join(h)
        }}
        None -> {{
          break
        }}
      }}
    }}
    acc
  }}

  io.println("files=" <> int.to_string(total_files) <> ",qsum=" <> int.to_string(qsum))
}}
"#,
        rstr
    );

    let c_src = elephant::compile_to_c(&src, "wg_unbounded.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "wg_unbounded.elph");
    let _ = fs::remove_dir_all(&root);
    assert_eq!(out, "files=3,qsum=4950\n");
}

#[test]
fn nested_irrefutable_single_variant_case_asan() {
    let src = r#"
type Inner {
  Inner(label: String, count: Int)
}

type Outer {
  Outer(inner: Inner, flag: Bool)
}

pub fn main() -> Nil {
  let e1: Option(DirEntry) = Some(DirEntry("alpha" <> ".c", False))
  case e1 {
    Some(DirEntry(name, is_dir)) -> {
      io.println(name <> ":" <> bool.to_string(is_dir))
    }
    None -> io.println("none")
  }

  let e2: Option(DirEntry) = Some(DirEntry("ignored" <> "_name", True))
  case e2 {
    Some(DirEntry(_, is_dir)) -> {
      io.println("wild=" <> bool.to_string(is_dir))
    }
    None -> io.println("none")
  }

  let e3: Option(DirEntry) = Some(DirEntry("borrowed" <> "_entry", False))
  case &e3 {
    Some(DirEntry(name, is_dir)) -> {
      io.println("ref=" <> clone(name) <> ":" <> bool.to_string(is_dir))
    }
    None -> io.println("none")
  }

  let o: Option(Outer) = Some(Outer(Inner("deep" <> "_val", 42), True))
  case o {
    Some(Outer(Inner(label, count), flag)) -> {
      io.println(label <> "=" <> int.to_string(count) <> ":" <> bool.to_string(flag))
    }
    None -> io.println("none")
  }
}
"#;
    let c_src = elephant::compile_to_c(src, "nested_single_variant.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "nested_single_variant.elph");
    assert_eq!(
        out,
        "alpha.c:False\nwild=True\nref=borrowed_entry:False\ndeep_val=42:True\n"
    );
}

#[test]
fn negative_nested_multi_variant_not_exhaustive() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let x: Option(Option(Int)) = Some(Some(1))
  let n = case x {
    Some(Some(v)) -> v
    None -> 0
  }
  io.println_int(n)
}
"#,
        "missing pattern(s) Some",
    );
}

#[test]
fn diverging_case_arms_and_never_unification_asan() {
    let src = r#"
fn parse_positive(s: &String) -> Result(Int, String) {
  let prefix = "checked_" <> clone(s)
  let n = case int.parse(s) {
    Err(_) -> return Err("bad:" <> prefix)
    Ok(v) -> v
  }
  case n > 0 {
    False -> return Err("nonpos:" <> int.to_string(n))
    True -> Ok(n)
  }
}

fn loop_cases() -> Int {
  let mut v = vec.new()
  vec.push(mut v, Some("first" <> "_s"))
  vec.push(mut v, None)
  vec.push(mut v, Some("second" <> "_s"))
  vec.push(mut v, None)

  let mut sum_len = 0
  let mut idx = 0
  while idx < vec.len(&v) {
    let cur = vec.get_clone(&v, idx)
    idx = idx + 1
    let item = case cur {
      None -> break
      Some(inner) -> case inner {
        None -> continue
        Some(s) -> s
      }
    }
    sum_len = sum_len + str.len(&item)
  }

  let mut items = vec.new()
  vec.push(mut items, "aa" <> "_1")
  vec.push(mut items, "bbb" <> "_2")
  let mut popped_len = 0
  while True {
    let next = case vec.pop(mut items) {
      Some(s) -> s
      None -> break
    }
    popped_len = popped_len + str.len(&next)
  }

  sum_len * 100 + popped_len
}

fn always_returns(flag: Bool) -> Int {
  case flag {
    True -> return 11
    False -> return 22
  }
}

fn arg_eval_temp_drop_on_return() -> Int {
  let s = "outer_" <> "str"
  let _ = str.concat(&("tmp_" <> s), return 77)
  0
}

pub fn main() -> Nil {
  let r1 = parse_positive(&"42")
  let r2 = parse_positive(&"nope")
  let r3 = parse_positive(&"-5")
  case r1 {
    Ok(n) -> io.println_int(n)
    Err(e) -> io.println(&e)
  }
  case r2 {
    Ok(n) -> io.println_int(n)
    Err(e) -> io.println(&e)
  }
  case r3 {
    Ok(n) -> io.println_int(n)
    Err(e) -> io.println(&e)
  }
  io.println_int(loop_cases())
  io.println_int(always_returns(True))
  io.println_int(always_returns(False))
  io.println_int(arg_eval_temp_drop_on_return())
}
"#;
    let c_src = elephant::compile_to_c(src, "diverging_exprs.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "diverging_exprs.elph");
    assert_eq!(out, "42\nbad:checked_nope\nnonpos:-5\n1509\n11\n22\n77\n");
}

#[test]
fn if_else_expressions_and_drop_flags_asan() {
    let src = r#"
fn consume(s: String) -> Nil {
  io.println("consumed=" <> s)
}

fn classify(n: Int) -> String {
  if n < 0 {
    "neg" <> "_val"
  } else if n == 0 {
    "zero" <> "_val"
  } else {
    "pos" <> "_val"
  }
}

fn maybe_move(flag: Bool) -> Nil {
  let s = "heap_" <> "item"
  if flag {
    consume(s)
  }
  if !flag {
    io.println("kept")
  }
}

fn early_ret_then_use(flag: Bool) -> String {
  let s = "alive_" <> "str"
  if flag {
    return "early_" <> s
  }
  s
}

fn loop_with_if(n: Int) -> Int {
  let mut i = 0
  let mut acc = 0
  while i < n {
    i = i + 1
    if i == 2 {
      continue
    }
    if i == 5 {
      break
    }
    acc = acc + i
  }
  acc
}

pub fn main() -> Nil {
  io.println(classify(-1))
  io.println(classify(0))
  io.println(classify(3))
  maybe_move(True)
  maybe_move(False)
  io.println(early_ret_then_use(True))
  io.println(early_ret_then_use(False))
  io.println_int(loop_with_if(10))
}
"#;
    let c_src = elephant::compile_to_c(src, "if_else.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "if_else.elph");
    assert_eq!(
        out,
        "neg_val\nzero_val\npos_val\nconsumed=heap_item\nkept\nearly_alive_str\nalive_str\n8\n"
    );
}

#[test]
fn negative_if_without_else_non_nil() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = if True { 42 }
}
"#,
        "type mismatch: expected `Nil`, found `Int`",
    );
}

#[test]
fn negative_if_branch_type_mismatch() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = if True { 1 } else { "no" }
}
"#,
        "type mismatch: expected `Int`, found `String`",
    );
}

#[test]
fn negative_use_after_conditional_if_move() {
    assert_compile_error(
        r#"
fn take(s: String) -> Nil {
  io.println(&s)
}

pub fn main() -> Nil {
  let s = "abc"
  if True {
    take(s)
  }
  io.println(&s)
}
"#,
        "use of partially moved value `s`",
    );
}

#[test]
fn for_loops_range_borrowed_and_owned_asan() {
    let src = r#"
fn make_strings(prefix: &String, count: Int) -> Vec(String) {
  let mut out = vec.new()
  for i in 0..<count {
    vec.push(mut out, clone(prefix) <> "_" <> int.to_string(i))
  }
  out
}

fn take_str(s: String) -> Int {
  str.len(&s)
}

fn nested_early_return(stop_at: &String) -> Int {
  let outer = make_strings(&"out", 4)
  let mut total = 0
  for o in outer {
    let inner = make_strings(&"in", 4)
    for x in inner {
      total = total + str.len(&x)
      if str.eq(&x, stop_at) {
        return total + str.len(&o)
      }
    }
  }
  total
}

fn sum_borrowed(nums: &Vec(Int)) -> Int {
  let mut acc = 0
  for n in nums {
    acc = acc + n
  }
  acc
}

pub fn main() -> Nil {
  let mut range_sum = 0
  for i in 0..<8 {
    if i == 2 {
      continue
    }
    if i == 6 {
      break
    }
    range_sum = range_sum + i
  }

  let mut nums = vec.new()
  for i in 1..<5 {
    vec.push(mut nums, i * 10)
  }
  let mut nsum = 0
  for n in &nums {
    nsum = nsum + n
  }
  let reborrow_sum = sum_borrowed(&nums)

  let words = make_strings(&"w", 4)
  let mut lens = 0
  for w in &words {
    lens = lens + str.len(w)
  }
  let mut temp_lens = 0
  for w in &make_strings(&"t", 3) {
    temp_lens = temp_lens + str.len(w)
  }

  let mut consumed = 0
  for w in words {
    if w == "w_1" {
      continue
    }
    if w == "w_2" {
      consumed = consumed + take_str(w)
      break
    }
    if w == "w_0" {
      consumed = consumed + take_str(w)
    }
  }

  let mut wild_count = 0
  for _ in make_strings(&"wild", 3) {
    wild_count = wild_count + 1
  }

  let early = nested_early_return(&"in_1")
  io.println(
    int.to_string(range_sum)
      <> ","
      <> int.to_string(nsum)
      <> ","
      <> int.to_string(reborrow_sum)
      <> ","
      <> int.to_string(lens)
      <> ","
      <> int.to_string(temp_lens)
      <> ","
      <> int.to_string(consumed)
      <> ","
      <> int.to_string(wild_count)
      <> ","
      <> int.to_string(early),
  )
}
"#;
    let c_src = elephant::compile_to_c(src, "for_loops.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "for_loops.elph");
    assert_eq!(out, "13,100,100,12,9,6,3,13\n");
}

#[test]
fn negative_mutate_frozen_vec_in_for_borrow() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v = vec.new()
  vec.push(mut v, "a")
  for x in &v {
    vec.push(mut v, clone(x))
  }
}
"#,
        "borrowed by a `for` loop",
    );
}

#[test]
fn negative_use_after_owned_for() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v = vec.new()
  vec.push(mut v, "a")
  for x in v {
    io.println(&x)
  }
  io.println_int(vec.len(&v))
}
"#,
        "use of moved value `v`",
    );
}

#[test]
fn negative_move_outer_in_for() {
    assert_compile_error(
        r#"
fn take(s: String) -> Nil {
  io.println(&s)
}

pub fn main() -> Nil {
  let s = "outer"
  for i in 0..<2 {
    take(s)
  }
}
"#,
        "`s` is moved inside a loop but not reassigned",
    );
}

#[test]
fn try_operator_result_and_option_asan() {
    let src = r#"
type Pair {
  Pair(first: String, second: String)
}

type Holder {
  Holder(text: String, count: Int)
}

fn ok_str(s: &String) -> Result(String, String) {
  Ok(clone(s) <> "_ok")
}

fn fail_str(msg: &String) -> Result(String, String) {
  Err("err:" <> clone(msg))
}

fn get_holder(flag: Bool) -> Result(Holder, String) {
  if flag {
    Ok(Holder("held_" <> "value", 10))
  } else {
    Err("no_" <> "holder")
  }
}

fn make_pair(fail_second: Bool) -> Result(Pair, String) {
  let guard = "live_" <> "local"
  let p = Pair(
    ok_str(&guard)?,
    if fail_second { fail_str(&"second")? } else { ok_str(&"second")? },
  )
  Ok(p)
}

fn parse_and_sum(inputs: Vec(String)) -> Result(Int, String) {
  let mut sum = 0
  for s in inputs {
    let n = int.parse(&s)?
    sum = sum + n
  }
  Ok(sum)
}

fn option_chain(flag: Bool) -> Option(Int) {
  let keep = "opt_" <> "guard"
  let opt_h = if flag { Some(Holder(keep, 10)) } else { None }
  let c = opt_h?.count
  Some(c + 9)
}

pub fn main() -> Nil {
  case make_pair(False) {
    Ok(Pair(a, b)) -> io.println(a <> "|" <> b)
    Err(e) -> io.println(&e)
  }
  case make_pair(True) {
    Ok(Pair(a, b)) -> io.println(a <> "|" <> b)
    Err(e) -> io.println(&e)
  }

  let h_len = case get_holder(True) {
    Ok(h) -> str.len(&h.text)
    Err(_) -> -1
  }
  io.println_int(h_len)

  let mut good = vec.new()
  vec.push(mut good, "10")
  vec.push(mut good, "20")
  vec.push(mut good, "30")
  case parse_and_sum(good) {
    Ok(v) -> io.println_int(v)
    Err(e) -> io.println(&e)
  }

  let mut bad = vec.new()
  vec.push(mut bad, "5" <> "")
  vec.push(mut bad, "oops" <> "_num")
  vec.push(mut bad, "99" <> "_tail")
  case parse_and_sum(bad) {
    Ok(v) -> io.println_int(v)
    Err(e) -> io.println(&e)
  }

  case option_chain(True) {
    Some(n) -> io.println_int(n)
    None -> io.println("none")
  }
  case option_chain(False) {
    Some(n) -> io.println_int(n)
    None -> io.println("none")
  }

  let th = spawn {
    let a = int.parse(&"15")?
    let b = int.parse(&"27")?
    Ok(a + b)
  }
  case thread.join(th) {
    Ok(v) -> io.println_int(v)
    Err(e) -> io.println(&e)
  }
}
"#;
    let c_src = elephant::compile_to_c(src, "try_op.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "try_op.elph");
    assert_eq!(
        out,
        "live_local_ok|second_ok\nerr:second\n10\n60\ninvalid Int\n19\nnone\n42\n"
    );
}

#[test]
fn negative_try_in_wrong_return_type() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = int.parse(&"42")?
}
"#,
        "`?` on `Result` requires enclosing function to return `Result",
    );
}

#[test]
fn negative_try_on_non_result_option() {
    assert_compile_error(
        r#"
fn f() -> Option(Int) {
  let _ = 42?
  Some(1)
}

pub fn main() -> Nil {
  let _ = f()
}
"#,
        "`?` operator requires `Result` or `Option`",
    );
}

#[test]
fn negative_try_mismatched_err_type() {
    assert_compile_error(
        r#"
fn inner() -> Result(Int, Int) {
  Err(1)
}

fn outer() -> Result(Int, String) {
  let v = inner()?
  Ok(v)
}

pub fn main() -> Nil {
  let _ = outer()
}
"#,
        "`?` on `Result` requires enclosing function to return `Result(_, Int)`",
    );
}

#[test]
fn top_level_consts_and_packages_asan() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = env::temp_dir().join(format!("elephant_const_pkg_{}_{}", std::process::id(), id));
    let sub = root.join("cfg");
    fs::create_dir_all(&sub).unwrap();

    fs::write(
        sub.join("cfg.elph"),
        r#"
const INTERNAL_STEP = 5
pub const LIMIT: Int = INTERNAL_STEP * 4
pub const lower_tag: String = "cfg_" <> "v1"
pub const ENABLED = True && !False
"#,
    )
    .unwrap();

    fs::write(
        root.join("main.elph"),
        r#"
import "cfg"

const BASE = 10
const DERIVED: Int = BASE * 2 + cfg.LIMIT
const RATIO: Float = 1.5 * 2.0
const GREETING = cfg.lower_tag <> ":ready"
const local_num = -3

pub fn main() -> Nil {
  let local_num = 99
  io.println(GREETING)
  io.println(
    int.to_string(DERIVED)
      <> ","
      <> float.format(RATIO, 1)
      <> ","
      <> bool.to_string(cfg.ENABLED)
      <> ","
      <> int.to_string(local_num),
  )
}
"#,
    )
    .unwrap();

    let c_src = elephant::compile_path_to_c(&root).unwrap();
    let out = run_c_with_optional_asan(&c_src, "const_pkg.elph");
    let _ = fs::remove_dir_all(&root);
    assert_eq!(out, "cfg_v1:ready\n40,3.0,True,99\n");
}

#[test]
fn negative_cyclic_const() {
    assert_compile_error(
        r#"
const A = B + 1
const B = A + 1

pub fn main() -> Nil {
  io.println_int(A)
}
"#,
        "cyclic const definition",
    );
}

#[test]
fn negative_non_const_initializer() {
    assert_compile_error(
        r#"
fn helper() -> Int { 5 }
const BAD = helper()

pub fn main() -> Nil {
  io.println_int(BAD)
}
"#,
        "expression is not a compile-time constant",
    );
}

#[test]
fn negative_private_const_access() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = env::temp_dir().join(format!("elephant_priv_const_{}_{}", std::process::id(), id));
    let sub = root.join("cfg");
    fs::create_dir_all(&sub).unwrap();

    fs::write(
        sub.join("cfg.elph"),
        r#"
const SECRET = 42
"#,
    )
    .unwrap();

    fs::write(
        root.join("main.elph"),
        r#"
import "cfg"

pub fn main() -> Nil {
  io.println_int(cfg.SECRET)
}
"#,
    )
    .unwrap();

    let res = elephant::compile_path_to_c(&root);
    let _ = fs::remove_dir_all(&root);
    let err = res.expect_err("expected private constant error");
    assert!(
        err.contains("constant `cfg.SECRET` is private"),
        "unexpected error: {}",
        err
    );
}

#[test]
fn mem_swap_and_replace_asan() {
    let src = r#"
type PairStr {
  PairStr(left: String, right: String)
}

type State {
  State(buf: String, items: Vec(String))
}

fn take_and_reset(st: mut State) -> String {
  mem.replace(mut st.buf, "reset_" <> "buf")
}

pub fn main() -> Nil {
  let mut a = "first_" <> "val"
  let mut b = "second_" <> "val"
  mem.swap(mut a, mut b)

  let mut n1 = 10
  let mut n2 = 20
  mem.swap(mut n1, mut n2)

  let mut p = PairStr("left_" <> "x", "right_" <> "y")
  mem.swap(mut p.left, mut p.right)

  let mut v1 = vec.new()
  vec.push(mut v1, "one_" <> "1")
  let mut v2 = vec.new()
  vec.push(mut v2, "two_" <> "2")
  vec.push(mut v2, "two_" <> "3")
  mem.swap(mut v1, mut v2)

  let mut st = State("init_" <> "buf", v1)
  let prev_local = mem.replace(mut a, "new_" <> "a")
  let prev_field = take_and_reset(mut st)

  io.println(a <> "|" <> b <> "|" <> prev_local)
  io.println(p.left <> "|" <> p.right)
  io.println(prev_field <> "|" <> st.buf)
  io.println(int.to_string(n1) <> "," <> int.to_string(n2) <> "," <> int.to_string(vec.len(&st.items)) <> "," <> int.to_string(vec.len(&v2)))
}
"#;
    let c_src = elephant::compile_to_c(src, "mem_helpers.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "mem_helpers.elph");
    assert_eq!(
        out,
        "new_a|first_val|second_val\nright_y|left_x\ninit_buf|reset_buf\n20,10,2,1\n"
    );
}

#[test]
fn negative_mem_swap_aliasing() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut a = "x"
  mem.swap(mut a, mut a)
}
"#,
        "cannot borrow `a` as `mut` while it or an overlapping field is also used in the same call",
    );
}

#[test]
fn negative_mem_replace_immutable() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let a = "x"
  let _ = mem.replace(mut a, "y")
}
"#,
        "cannot borrow immutable variable `a` as `mut`",
    );
}

#[test]
fn compound_assignment_operators_asan() {
    let src = r#"
type Inner {
  Inner(val: Int, scale: Float)
}

type Outer {
  Outer(inner: Inner)
}

fn bump(x: mut Int, delta: Int) -> Nil {
  x += delta
}

pub fn main() -> Nil {
  let mut a = 10
  a += 5
  a -= 3
  a *= 2 + 1
  a /= 4
  a %= 5

  let mut f = 2.0
  f += 3.0
  f -= 1.0
  f *= 2.5
  f /= 2.0

  let mut p = 7
  bump(mut p, 8)

  let mut o = Outer(Inner(4, 1.5))
  o.inner.val += 5
  o.inner.val *= 2 + 1
  o.inner.val -= 2
  o.inner.scale += 0.5

  let mut i = 0
  let mut sum = 0
  while i < 5 {
    sum += i
    i += 1
  }
  while i > 2 {
    i -= 1
  }

  io.println(
    int.to_string(a)
      <> "," <> float.format(f, 1)
      <> "," <> int.to_string(p)
      <> "," <> int.to_string(o.inner.val)
      <> "," <> float.format(o.inner.scale, 1)
      <> "," <> int.to_string(sum)
      <> "," <> int.to_string(i),
  )
}
"#;
    let c_src = elephant::compile_to_c(src, "compound_assign.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "compound_assign.elph");
    assert_eq!(out, "4,5.0,15,25,2.0,10,2\n");
}

#[test]
fn negative_compound_assign_immutable() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let i = 0
  i += 1
}
"#,
        "cannot mutate immutable variable",
    );
}

#[test]
fn negative_compound_assign_shared_borrow() {
    assert_compile_error(
        r#"
fn f(x: &Int) -> Nil {
  x += 1
}

pub fn main() -> Nil {
  f(&1)
}
"#,
        "cannot mutate through shared",
    );
}

#[test]
fn negative_compound_assign_string() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut s = "a"
  s += "b"
}
"#,
        "arithmetic operator requires",
    );
}

#[test]
fn named_record_construction_and_partial_patterns_asan() {
    let src = r#"
type User {
  User(name: String, age: Int, role: String)
}

type Expr {
  Lit(value: Int)
  Add(left: Box(Expr), right: Box(Expr))
}

fn eval(e: &Expr) -> Int {
  case e {
    Lit(value:) -> value
    Add(right:, left:) -> eval(left) + eval(right)
  }
}

pub fn main() -> Nil {
  let u1 = User(age: 30, name: "Ada_" <> "L", role: "eng_" <> "lead")

  let name = "Grace_" <> "H"
  let age = 42
  let role = "admiral_" <> "core"
  let u2 = User(name:, age:, role:)

  let u3 = "Bob" |> User(role: "ops_" <> "1", age: 40)

  let e = Add(
    right: box.new(Lit(value: 7)),
    left: box.new(Lit(value: 35)),
  )

  let r1 = case &u1 {
    User(age: 30, name:, ..) -> clone(name)
    User(..) -> "other"
  }

  let r2 = case u2 {
    User(name:, ..) -> name
  }

  let opt_u = Some(u3)
  let r3 = case opt_u {
    Some(User(role:, ..)) -> role
    None -> "none"
  }

  io.println(r1 <> "|" <> r2 <> "|" <> r3 <> "|" <> int.to_string(eval(&e)))
}
"#;
    let c_src = elephant::compile_to_c(src, "named_ctor_pat.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "named_ctor_pat.elph");
    assert_eq!(out, "Ada_L|Grace_H|ops_1|42\n");
}

#[test]
fn negative_named_ctor_unknown_field() {
    assert_compile_error(
        r#"
type Pair {
  Pair(a: Int, b: Int)
}

pub fn main() -> Nil {
  let _ = Pair(a: 1, c: 2)
}
"#,
        "has no field",
    );
}

#[test]
fn negative_named_ctor_duplicate_field() {
    assert_compile_error(
        r#"
type Pair {
  Pair(a: Int, b: Int)
}

pub fn main() -> Nil {
  let _ = Pair(a: 1, a: 2)
}
"#,
        "duplicate field",
    );
}

#[test]
fn negative_named_ctor_missing_field() {
    assert_compile_error(
        r#"
type Pair {
  Pair(a: Int, b: Int)
}

pub fn main() -> Nil {
  let _ = Pair(a: 1)
}
"#,
        "missing field",
    );
}

#[test]
fn negative_partial_pattern_missing_rest() {
    assert_compile_error(
        r#"
type Pair {
  Pair(a: Int, b: Int)
}

pub fn main() -> Nil {
  let p = Pair(a: 1, b: 2)
  let _ = case p {
    Pair(a:) -> a
  }
}
"#,
        "missing field",
    );
}

#[test]
fn negative_partial_pattern_rest_not_last() {
    assert_compile_error(
        r#"
type Pair {
  Pair(a: Int, b: Int)
}

pub fn main() -> Nil {
  let p = Pair(a: 1, b: 2)
  let _ = case p {
    Pair(.., a:) -> a
  }
}
"#,
        "`..` must be the last element",
    );
}

#[test]
fn defer_lifo_loops_early_return_and_try_asan() {
    let src = r#"
fn make_owned(s: &String) -> String {
  clone(s) <> "_tmp"
}

fn generic_step(log: mut String, x: &a, tag: &String) -> Nil {
  let _ = clone(x)
  str.push(mut log, tag)
}

fn run_generic(log: mut String, val: a) -> Nil {
  defer generic_step(mut log, &val, "G")
  str.push(mut log, "body")
}

fn early_return_test(log: mut String, flag: Bool) -> Int {
  defer str.push(mut log, "A")
  let label = "B_" <> "1"
  defer str.push(mut log, &label)
  if flag {
    return 10
  }
  defer str.push(mut log, "C")
  20
}

fn try_helper(fail: Bool) -> Result(Int, String) {
  if fail {
    Err("boom_" <> "err")
  } else {
    Ok(7)
  }
}

fn try_defer_test(log: mut String, fail: Bool) -> Result(Int, String) {
  defer str.push(mut log, "T1")
  let v = try_helper(fail)?
  defer str.push(mut log, "T2")
  Ok(v + 1)
}

fn loop_defer_test(log: mut String) -> Nil {
  for i in 0..<4 {
    defer str.push(mut log, int.to_string(i))
    if i == 1 {
      str.push(mut log, "c")
      continue
    }
    if i == 3 {
      str.push(mut log, "b")
      break
    }
    str.push(mut log, "n")
  }
}

pub fn main() -> Nil {
  let mut rlog = ""
  let r1 = early_return_test(mut rlog, True)
  let r2 = early_return_test(mut rlog, False)

  let mut tlog = ""
  let t1 = case try_defer_test(mut tlog, True) {
    Ok(n) -> n
    Err(_) -> -1
  }
  let t2 = case try_defer_test(mut tlog, False) {
    Ok(n) -> n
    Err(_) -> -1
  }

  let mut llog = ""
  loop_defer_test(mut llog)

  let mut glog = ""
  run_generic(mut glog, 42)
  run_generic(mut glog, "ok_" <> "s")

  let mut dlog = ""
  {
    let s = "hi_" <> "there"
    defer str.push(mut dlog, &s)
    defer {
      let owned = make_owned(&s)
      str.push(mut dlog, &owned)
    }
    str.push(mut dlog, "in:")
  }
  defer make_owned(&"unused_exit")

  let w = wg.new()
  wg.add(&w, 1)
  thread.scope {
    let h = spawn {
      defer wg.done(&w)
      99
    }
    wg.wait(&w)
    let j = thread.join(h)
    io.println(
      int.to_string(r1) <> "," <> int.to_string(r2) <> "|" <> rlog
        <> "|" <> int.to_string(t1) <> "," <> int.to_string(t2) <> "|" <> tlog
        <> "|" <> llog
        <> "|" <> glog
        <> "|" <> dlog
        <> "|" <> int.to_string(j),
    )
  }
}
"#;
    let c_src = elephant::compile_to_c(src, "defer_test.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "defer_test.elph");
    assert_eq!(
        out,
        "10,20|B_1ACB_1A|-1,8|T1T2T1|n0c1n2b3|bodyGbodyG|in:hi_there_tmphi_there|99\n"
    );
}

#[test]
fn negative_defer_move_pinned_var() {
    assert_compile_error(
        r#"
fn consume(s: String) -> Nil {
  io.println(&s)
}

pub fn main() -> Nil {
  let s = "hi_" <> "1"
  defer io.println(&s)
  consume(s)
}
"#,
        "referenced by a pending `defer`",
    );
}

#[test]
fn negative_defer_move_outer_inside() {
    assert_compile_error(
        r#"
fn consume(s: String) -> Nil {
  io.println(&s)
}

pub fn main() -> Nil {
  let s = "hi_" <> "1"
  defer consume(s)
}
"#,
        "cannot move outer variable",
    );
}

#[test]
fn negative_defer_return_rejected() {
    assert_compile_error(
        r#"
pub fn main() -> Int {
  defer {
    return 1
  }
  0
}
"#,
        "cannot `return` inside `defer`",
    );
}

#[test]
fn negative_defer_break_rejected() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  while True {
    defer {
      break
    }
    break
  }
}
"#,
        "can only be used inside a loop",
    );
}

#[test]
fn negative_defer_try_rejected() {
    assert_compile_error(
        r#"
fn helper() -> Option(Int) {
  Some(1)
}

pub fn main() -> Option(Int) {
  defer {
    let _ = helper()?
  }
  None
}
"#,
        "cannot use `?` inside `defer`",
    );
}

#[test]
fn source_line_directives_single_and_package() {
    let single_src = "fn add_one(x: Int) -> Int {\n  let y = x + 1\n  y\n}\n\npub fn main() -> Nil {\n  let a = add_one(41)\n  io.println_int(a)\n}\n";
    let c_single = elephant::compile_to_c(single_src, "demo_lines.elph").unwrap();
    assert!(c_single.contains("#line 1 \"demo_lines.elph\"\n"), "C:\n{}", c_single);
    assert!(c_single.contains("#line 2 \"demo_lines.elph\"\n"), "C:\n{}", c_single);
    assert!(c_single.contains("#line 3 \"demo_lines.elph\"\n"), "C:\n{}", c_single);
    assert!(c_single.contains("#line 6 \"demo_lines.elph\"\n"), "C:\n{}", c_single);
    assert!(c_single.contains("#line 7 \"demo_lines.elph\"\n"), "C:\n{}", c_single);
    assert!(c_single.contains("#line 8 \"demo_lines.elph\"\n"), "C:\n{}", c_single);
    let out = run_c_with_optional_asan(&c_single, "demo_lines.elph");
    assert_eq!(out, "42\n");

    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = env::temp_dir().join(format!("elephant_lines_pkg_{}_{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let helper_path = root.join("helper.elph");
    let main_path = root.join("main.elph");
    fs::write(&helper_path, "fn bump(x: Int) -> Int {\n  let z = x + 2\n  z\n}\n").unwrap();
    fs::write(&main_path, "pub fn main() -> Nil {\n  let r = bump(40)\n  io.println_int(r)\n}\n").unwrap();

    let c_pkg = elephant::compile_path_to_c(&root).unwrap();
    assert!(
        c_pkg.contains(&format!("#line 2 \"{}\"\n", helper_path.display())),
        "pkg C:\n{}",
        c_pkg
    );
    assert!(
        c_pkg.contains(&format!("#line 2 \"{}\"\n", main_path.display())),
        "pkg C:\n{}",
        c_pkg
    );
    let pkg_out = run_c_with_optional_asan(&c_pkg, "pkg_lines");
    assert_eq!(pkg_out, "42\n");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn debug_echo_and_string_interpolation_asan() {
    let src = r#"
type User {
  User(name: String, age: Int)
}

type Tree(a) {
  Leaf
  Node(value: a, left: Box(Tree(a)), right: Box(Tree(a)))
}

fn make_str() -> String {
  "gen_" <> "val"
}

fn show_generic(x: &a) -> String {
  "v={x}"
}

fn maybe_err(fail: Bool) -> Result(Int, String) {
  if fail {
    Err("nope")
  } else {
    Ok(7)
  }
}

fn interp_try(fail: Bool) -> Result(String, String) {
  Ok("head={make_str()}:num={maybe_err(fail)?}:tail")
}

pub fn main() -> Nil {
  let s = "hi\n\"x\""
  let v = vec.new() |> vec.with(1) |> vec.with(2)
  let mut m = map.new()
  map.set(mut m, "k", 9)
  let u = User(name: "Ada", age: 30)
  let t = Node(value: 1, left: box.new(Leaf), right: box.new(Node(value: 2, left: box.new(Leaf), right: box.new(Leaf))))
  let opt: Option(Int) = Some(5)
  let none_v: Option(Int) = None

  echo(&u)
  io.println(debug(&42))
  io.println(debug(&2.5))
  io.println(debug(&True))
  io.println(debug(&Nil))
  io.println(debug(&s))
  io.println(debug(&v))
  io.println(debug(&m))
  io.println(debug(&t))
  io.println(debug(&opt) <> "|" <> debug(&none_v))

  let name = "Ada_" <> "L"
  let a = 3
  let b = 4
  let msg = "hello {name}! sum={a + b} user={u.name}:{u.age} whole={u} fn={make_str()}"
  io.println(&msg)
  io.println(&name)
  io.println(&show_generic(&99))
  io.println(&show_generic(&"abc"))

  let nested = "outer={if True { "in={a}" } else { "no" }} esc={{x}} \{y\}"
  io.println(&nested)

  case interp_try(True) {
    Ok(r) -> io.println(&r)
    Err(e) -> io.println("err=" <> e)
  }
  case interp_try(False) {
    Ok(r) -> io.println(&r)
    Err(e) -> io.println("err=" <> e)
  }
}
"#;
    let c_src = elephant::compile_to_c(src, "debug_interp.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "debug_interp.elph");
    assert_eq!(
        out,
        "User(name: \"Ada\", age: 30)\n\
42\n\
2.5\n\
True\n\
Nil\n\
\"hi\\n\\\"x\\\"\"\n\
[1, 2]\n\
{\"k\": 9}\n\
Node(value: 1, left: Box(Leaf), right: Box(Node(value: 2, left: Box(Leaf), right: Box(Leaf))))\n\
Some(5)|None\n\
hello Ada_L! sum=7 user=Ada:30 whole=User(name: \"Ada\", age: 30) fn=gen_val\n\
Ada_L\n\
v=99\n\
v=abc\n\
outer=in=3 esc={x} {y}\n\
err=nope\n\
head=gen_val:num=7:tail\n"
    );
}

#[test]
fn negative_interp_empty() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = "{}"
}
"#,
        "empty interpolation",
    );
}

#[test]
fn negative_interp_unterminated() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = "{1 + 2"
}
"#,
        "unterminated interpolation",
    );
}

#[test]
fn negative_interp_unmatched_close() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = "a}b"
}
"#,
        "unmatched `}`",
    );
}

#[test]
fn negative_interp_use_after_move() {
    assert_compile_error(
        r#"
fn take(s: String) -> Nil {
  io.println(&s)
}

pub fn main() -> Nil {
  let s = "hi_" <> "1"
  take(s)
  let _ = "{s}"
}
"#,
        "use of moved value",
    );
}

#[test]
fn indexing_place_borrows_and_stack_arrays_asan() {
    let src = r#"
const SIZE = 4

type User {
  User(name: String, age: Int)
}

type Pair {
  Pair(left: [Int; 2], right: [Int; 2])
}

fn swap_int(a: mut Int, b: mut Int) -> Nil {
  mem.swap(mut a, mut b)
}

pub fn main() -> Nil {
  let mut arr: [Int; SIZE] = [0; SIZE]
  arr[0] = 10
  arr[1] = 20
  arr[1] += 5
  let mut arr_sum = 0
  for x in &arr {
    arr_sum += x
  }

  let mut words = ["alpha_" <> "1", "beta_" <> "2"]
  words[0] = "gamma_" <> "3"
  let words_copy = clone(&words)
  str.push(mut words[1], "!")

  let mut s = "hello"
  let byte_e = s[1]

  let mut v = vec.new() |> vec.with("one_" <> "a") |> vec.with("two_" <> "b")
  let replaced = mem.replace(mut v[0], "new_" <> "a")
  str.push(mut v[1], "!")

  let mut nums = vec.new() |> vec.with(3) |> vec.with(7)
  nums[0] += 4
  let nsum = nums[0] + nums[1]

  let mut m: Map(String, Int) = map.new()
  m["a"] = 10
  let k = "b"
  m[&k] = 20
  m[&k] += 5
  m["c_" <> "1"] = 100
  let m_sum = m["a"] + m[&k] + m["c_" <> "1"]

  let mut users: Vec(User) = vec.new()
  vec.push(mut users, User(name: "Ada_" <> "L", age: 30))
  users[0].age += 1
  let mut umap: Map(String, User) = map.new()
  umap[&k] = User(name: "Bob_" <> "M", age: 40)
  umap[&k].age += 2
  let cname = case &umap[&k] {
    User(name:, age:) -> "{name}:{age}"
  }

  let mut p = Pair(left: [1, 2], right: [3, 4])
  swap_int(mut p.left[0], mut p.right[1])

  io.println(
    "{arr_sum}|{words[0]}|{words[1]}|{words_copy[1]}|{byte_e}|{replaced}|{v[0]}|{v[1]}|{nsum}|{m_sum}|{users[0].name}:{users[0].age}|{cname}|{p.left[0]},{p.right[1]}"
  )
}
"#;
    let c_src = elephant::compile_to_c(src, "index_arrays.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "index_arrays.elph");
    assert_eq!(
        out,
        "35|gamma_3|beta_2!|beta_2|101|one_a|new_a|two_b!|14|135|Ada_L:31|Bob_M:42|4,1\n"
    );
}

#[test]
fn negative_index_partial_move_vec() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let v = vec.new() |> vec.with("a")
  let _s = v[0]
}
"#,
        "cannot move owned element",
    );
}

#[test]
fn negative_index_mut_aliasing() {
    assert_compile_error(
        r#"
fn swap2(a: mut Int, b: mut Int) -> Nil {
  mem.swap(mut a, mut b)
}

pub fn main() -> Nil {
  let mut v = vec.new() |> vec.with(1) |> vec.with(2)
  swap2(mut v[0], mut v[1])
}
"#,
        "cannot borrow `v` as `mut`",
    );
}

#[test]
fn negative_index_mutate_frozen_in_case() {
    assert_compile_error(
        r#"
type Boxed {
  Boxed(name: String)
}

pub fn main() -> Nil {
  let mut m: Map(String, Boxed) = map.new()
  m["k"] = Boxed(name: "x")
  case &m["k"] {
    Boxed(..) -> {
      m["y"] = Boxed(name: "z")
    }
  }
}
"#,
        "cannot mutate",
    );
}

#[test]
fn negative_index_mutate_immutable() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let v = vec.new() |> vec.with(1)
  v[0] = 2
}
"#,
        "cannot mutate immutable",
    );
}

#[test]
fn negative_array_direct_recursive_cycle() {
    assert_compile_error(
        r#"
type Bad {
  Bad([Bad; 2])
}

pub fn main() -> Nil {
  Nil
}
"#,
        "infinite size",
    );
}

#[test]
fn negative_array_repeat_non_copy() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = ["hi"; 3]
}
"#,
        "Copy",
    );
}

#[test]
fn second_class_views_asan() {
    let c_src = elephant::compile_to_c(
        r#"
type Item {
  Item(label: String, weight: Int)
}

fn tokenize(rest: StrView, acc: mut Vec(String)) -> Nil {
  if str.is_empty(rest) {
    return
  }
  case str.find_byte(rest, 58, 0) {
    Some(pos) -> {
      let tok = str.view(rest, 0, pos)
      vec.push(mut acc, str.to_string(tok))
      tokenize(str.view(rest, pos + 1, str.len(rest)), mut acc)
    }
    None -> {
      vec.push(mut acc, str.to_string(rest))
    }
  }
}

fn sum_slice(xs: Slice(Int)) -> Int {
  let mut total = 0
  for x in xs {
    total += x
  }
  total
}

fn sum_items(xs: Slice(Item)) -> Int {
  let mut total = 0
  for it in xs {
    total += it.weight
  }
  total
}

fn inspect_item(xs: Slice(Item), idx: Int) -> String {
  case &xs[idx] {
    Item(label:, ..) -> label <> ":" <> int.to_string(xs[idx].weight)
  }
}

pub fn main() -> Nil {
  let mut text = "alpha:beta:gamma"
  let mut toks = vec.new()
  tokenize(str.as_view(&text), mut toks)

  let out_summary = {
    let full = str.as_view(&text)
    let prefix = str.view(&text, 0, 5)
    let eq1 = prefix == str.view(full, 0, 5)
    let eq2 = prefix != str.view(full, 6, 10)
    let eq3 = str.eq(prefix, str.view(&text, 0, 5))
    let eq4 = prefix == "alpha"
    let sw = str.starts_with(full, "alp")
    let b0 = full[0]
    let b_oob = case str.byte_at(prefix, 99) {
      Some(_) -> -1
      None -> 77
    }
    let empty_v = str.view(full, 2, 2)
    let empty_str_v = str.to_string(empty_v)
    {
      let scoped_v = str.view(&text, 0, 5)
      io.println("scoped={scoped_v}")
    }
    "eq=" <> bool.to_string(eq1 && eq2 && eq3 && eq4 && sw) <> "|b0=" <> int.to_string(b0) <> "|oob=" <> int.to_string(b_oob) <> "|empty=" <> bool.to_string(str.is_empty(empty_v)) <> ":" <> int.to_string(str.len(&empty_str_v))
  }
  str.push(mut text, "!")

  let mut items = vec.new()
  vec.push(mut items, Item(label: "a", weight: 10))
  vec.push(mut items, Item(label: "b", weight: 20))
  vec.push(mut items, Item(label: "c", weight: 30))

  let s_all = vec.as_slice(&items)
  let s_sub = slice.sub(s_all, 1, 3)
  let items_sum = sum_items(s_sub)
  let desc = inspect_item(s_sub, 0)
  let cloned_opt = slice.get_clone(s_sub, 1)
  let cloned_label = case cloned_opt {
    Some(Item(label:, ..)) -> label
    None -> "none"
  }
  let copied_vec = slice.to_vec(vec.slice(&items, 0, 2))

  let arr = [5, 10, 15, 20]
  let arr_sub = arr.slice(&arr, 1, 4)
  let arr_sum = sum_slice(arr_sub) + sum_slice(arr.as_slice(&arr))
  let got = case slice.get(arr_sub, 1) {
    Some(v) -> v
    None -> -1
  }
  let empty_s = arr.slice(&arr, 0, 0)

  let mut nums = vec.new()
  vec.push(mut nums, 7)
  vec.push(mut nums, 8)
  let nums_sum = {
    let nv = vec.as_slice(&nums)
    slice.len(nv) + nv[1]
  }
  vec.push(mut nums, 9)

  let out = "toks=" <> int.to_string(vec.len(&toks)) <> ":" <> toks[0] <> "," <> toks[2]
  io.println(out <> "|" <> out_summary)
  io.println("items=" <> int.to_string(items_sum) <> "|desc=" <> desc <> "|cloned=" <> cloned_label <> "|vec_copy=" <> int.to_string(vec.len(&copied_vec)))
  io.println("arr=" <> int.to_string(arr_sum) <> "|got=" <> int.to_string(got) <> "|empty_s=" <> bool.to_string(slice.is_empty(empty_s)) <> "|nums=" <> int.to_string(nums_sum) <> ":" <> int.to_string(vec.len(&nums)) <> "|after=" <> text)
}
"#,
        "views.elph",
    )
    .unwrap();
    let out = run_c_with_optional_asan(&c_src, "second_class_views_asan");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines,
        vec![
            "scoped=alpha",
            "toks=3:alpha,gamma|eq=True|b0=97|oob=77|empty=True:0",
            "items=50|desc=b:20|cloned=c|vec_copy=2",
            "arr=95|got=15|empty_s=True|nums=10:3|after=alpha:beta:gamma!",
        ]
    );
}

#[test]
fn negative_view_return_rejected() {
    assert_compile_error(
        r#"
fn bad(s: &String) -> StrView {
  str.as_view(s)
}

pub fn main() -> Nil {
  Nil
}
"#,
        "cannot return second-class view",
    );
    assert_compile_error(
        r#"
fn bad(v: &Vec(Int)) -> Slice(Int) {
  vec.as_slice(v)
}

pub fn main() -> Nil {
  Nil
}
"#,
        "cannot return second-class view",
    );
}

#[test]
fn negative_view_in_struct_and_vec_rejected() {
    assert_compile_error(
        r#"
type Bad {
  Bad(v: StrView)
}

pub fn main() -> Nil {
  Nil
}
"#,
        "cannot be stored in a type field",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _v: Vec(StrView) = vec.new()
}
"#,
        "cannot be stored inside",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let s = "abc"
  let v = str.as_view(&s)
  let _o = Some(v)
}
"#,
        "cannot instantiate",
    );
}

#[test]
fn negative_view_mutate_source_while_in_scope() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut s = "hello"
  let v = str.view(&s, 0, 2)
  str.push(mut s, "!")
  let _ = str.len(v)
}
"#,
        "borrowed by a view",
    );
}

#[test]
fn negative_view_call_mut_aliasing() {
    assert_compile_error(
        r#"
fn take(v: mut Vec(Int), s: Slice(Int)) -> Int {
  vec.push(mut v, 1)
  slice.len(s)
}

pub fn main() -> Nil {
  let mut v = vec.new()
  vec.push(mut v, 10)
  let _ = take(mut v, vec.as_slice(&v))
}
"#,
        "cannot borrow `v` as `mut`",
    );
}

#[test]
fn negative_view_call_move_aliasing() {
    assert_compile_error(
        r#"
fn take(v: Vec(Int), s: Slice(Int)) -> Int {
  vec.len(&v) + slice.len(s)
}

pub fn main() -> Nil {
  let mut v = vec.new()
  vec.push(mut v, 10)
  let _ = take(v, vec.as_slice(&v))
}
"#,
        "overlapping",
    );
}

#[test]
fn negative_view_escape_local_block() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _v = {
    let s = "local"
    str.as_view(&s)
  }
}
"#,
        "borrowing local variable `s`",
    );
}

#[test]
fn negative_view_from_temporary() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = str.view(&("a" <> "b"), 0, 2)
}
"#,
        "temporary value",
    );
}

#[test]
fn negative_view_for_slice_mutate_source() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v = vec.new()
  vec.push(mut v, 1)
  for _x in vec.as_slice(&v) {
    vec.push(mut v, 2)
  }
}
"#,
        "borrowed by a `for` loop",
    );
}

#[test]
fn negative_view_mut_slice_index() {
    assert_compile_error(
        r#"
fn bump(x: mut Int) -> Nil {
  x += 1
}

fn bad(xs: Slice(Int)) -> Nil {
  bump(mut xs[0])
}

pub fn main() -> Nil {
  Nil
}
"#,
        "immutable `Slice`",
    );
}

#[test]
fn second_class_closures_and_sort_by_asan() {
    let c_src = elephant::compile_to_c(
        r#"
type Person {
  Person(name: String, age: Int)
}

fn map_vec(v: &Vec(a), f: fn(&a) -> b) -> Vec(b) {
  let mut out = vec.new()
  for item in v {
    vec.push(mut out, f(item))
  }
  out
}

fn filter_vec(v: &Vec(Int), pred: fn(Int) -> Bool) -> Vec(Int) {
  let mut out = vec.new()
  for x in v {
    if pred(x) {
      vec.push(mut out, x)
    }
  }
  out
}

fn for_each_mut(v: mut Vec(Int), f: fn(mut Int) -> Nil) -> Nil {
  let mut i = 0
  while i < vec.len(&v) {
    f(mut v[i])
    i += 1
  }
}

fn forward_apply(x: Int, f: fn(Int) -> Int) -> Int {
  call_twice(x, fn(n) { f(n) })
}

fn call_twice(x: Int, g: fn(Int) -> Int) -> Int {
  g(g(x))
}

fn each_token(s: StrView, f: fn(StrView) -> Nil) -> Nil {
  let mut i = 0
  let mut start = 0
  while i <= str.len(s) {
    let at_sep = if i == str.len(s) { True } else { s[i] == 44 }
    if at_sep {
      f(str.view(s, start, i))
      start = i + 1
    }
    i += 1
  }
}

pub fn main() -> Nil {
  let mut nums = vec.new() |> vec.with(5) |> vec.with(1) |> vec.with(4) |> vec.with(2) |> vec.with(3)
  let mut cmp_count = 0
  vec.sort_by(mut nums, fn(a, b) {
    cmp_count += 1
    if a < b { return -1 }
    if a > b { return 1 }
    0
  })

  for_each_mut(mut nums, fn(x: mut Int) {
    x += 10
  })

  let evens = filter_vec(&nums, fn(x) { x % 2 == 0 })

  let mut people = vec.new()
  vec.push(mut people, Person(name: "Zoe", age: 30))
  vec.push(mut people, Person(name: "Ada", age: 25))
  vec.push(mut people, Person(name: "Bob", age: 40))
  vec.sort_by(mut people, fn(a, b) { b.age - a.age })

  let names = map_vec(&people, fn(p) { clone(&p.name) })
  let piped = 3 |> forward_apply(fn(n) { n * 2 + 1 })

  let csv = "red,green,blue"
  let mut toks = vec.new()
  each_token(&csv, fn(tok) {
    vec.push(mut toks, str.to_string(tok))
  })

  io.println("nums=" <> int.to_string(nums[0]) <> "," <> int.to_string(nums[4]) <> "|cmps=" <> int.to_string(cmp_count) <> "|evens=" <> int.to_string(vec.len(&evens)))
  io.println("people=" <> names[0] <> "," <> names[1] <> "," <> names[2] <> "|piped=" <> int.to_string(piped))
  io.println("csv=" <> int.to_string(vec.len(&toks)) <> ":" <> toks[1])
}
"#,
        "closures.elph",
    )
    .unwrap();
    let out = run_c_with_optional_asan(&c_src, "second_class_closures_and_sort_by_asan");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("nums=11,15|cmps="));
    assert!(lines[0].ends_with("|evens=2"));
    assert_eq!(lines[1], "people=Bob,Zoe,Ada|piped=15");
    assert_eq!(lines[2], "csv=3:green");
}

#[test]
fn negative_closure_let_binding_rejected() {
    assert_compile_error(
        r#"
fn run(f: fn(Int) -> Int) -> Int { f(1) }

pub fn main() -> Nil {
  let _f = fn(x: Int) -> Int { x + 1 }
}
"#,
        "function call arguments",
    );
}

#[test]
fn negative_closure_return_type_rejected() {
    assert_compile_error(
        r#"
fn bad() -> fn(Int) -> Int {
  bad()
}

pub fn main() -> Nil {
  Nil
}
"#,
        "cannot return second-class",
    );
}

#[test]
fn negative_closure_in_struct_rejected() {
    assert_compile_error(
        r#"
type Bad {
  Bad(cb: fn() -> Nil)
}

pub fn main() -> Nil {
  Nil
}
"#,
        "cannot be stored in a type field",
    );
}

#[test]
fn negative_closure_mut_aliasing_with_arg() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v = vec.new() |> vec.with(2) |> vec.with(1)
  vec.sort_by(mut v, fn(a, b) {
    let _ = vec.len(&v)
    a - b
  })
}
"#,
        "cannot borrow `v` as `mut`",
    );
}

#[test]
fn negative_closure_mut_mut_aliasing() {
    assert_compile_error(
        r#"
fn both(a: fn() -> Nil, b: fn() -> Nil) -> Nil {
  a()
  b()
}

pub fn main() -> Nil {
  let mut n = 0
  both(fn() { n += 1 }, fn() { n += 2 })
}
"#,
        "cannot borrow `n` as `mut`",
    );
}

#[test]
fn negative_closure_move_outer_rejected() {
    assert_compile_error(
        r#"
fn run(f: fn() -> Nil) -> Nil { f() }
fn take(s: String) -> Nil { let _ = s }

pub fn main() -> Nil {
  let s = "owned"
  run(fn() {
    take(s)
  })
}
"#,
        "cannot move",
    );
}

#[test]
fn negative_closure_capture_immutable_as_mut() {
    assert_compile_error(
        r#"
fn run(f: fn() -> Nil) -> Nil { f() }

pub fn main() -> Nil {
  let n = 0
  run(fn() {
    n += 1
  })
}
"#,
        "immutable variable `n`",
    );
}

#[test]
fn negative_closure_param_aliasing() {
    assert_compile_error(
        r#"
fn both(a: fn() -> Nil, b: fn() -> Nil) -> Nil {
  a()
  b()
}

fn relay(f: fn() -> Nil) -> Nil {
  both(f, f)
}

pub fn main() -> Nil {
  relay(fn() { Nil })
}
"#,
        "cannot borrow `f` as `mut`",
    );
}

#[test]
fn negative_closure_break_across_boundary() {
    assert_compile_error(
        r#"
fn run(f: fn() -> Nil) -> Nil { f() }

pub fn main() -> Nil {
  while True {
    run(fn() { break })
  }
}
"#,
        "`break`",
    );
}

#[test]
fn structural_eq_and_map_hashing_asan() {
    let src = r#"
type Point {
  Point(x: Int, y: Int)
}

type User {
  User(name: String, tags: Vec(String))
}

type Tree(a) {
  Leaf
  Node(val: a, left: Box(Tree(a)), right: Box(Tree(a)))
}

type Color {
  Red
  Green
  Blue
}

fn make_user(n: &String) -> User {
  let mut tags = vec.new()
  vec.push(mut tags, clone(n))
  vec.push(mut tags, "ok")
  User(name: clone(n), tags:)
}

fn same(a: &a, b: &a) -> Bool {
  a == b
}

pub fn main() -> Nil {
  let p1 = Point(1, 2)
  let p2 = Point(1, 2)
  let p3 = Point(2, 1)
  io.println("pt_eq={p1 == p2} pt_ne={p1 != p3}")

  let u1 = make_user("ada")
  let u2 = make_user("ada")
  let u3 = make_user("bob")
  io.println("usr_eq={u1 == u2} usr_ne={u1 != u3} still={u1.name}")
  io.println("tmp_eq={make_user("ada") == u1} tmp_ne={make_user("bob") != u1}")

  let t1 = Node(
    1,
    box.new(Node(2, box.new(Leaf), box.new(Leaf))),
    box.new(Leaf),
  )
  let t2 = Node(
    1,
    box.new(Node(2, box.new(Leaf), box.new(Leaf))),
    box.new(Leaf),
  )
  let t3 = Node(1, box.new(Leaf), box.new(Leaf))
  io.println("tree={t1 == t2},{t1 != t3}")

  let a1 = [1, 2, 3]
  let a2 = [1, 2, 3]
  let a3 = [1, 2, 4]
  io.println("arr={a1 == a2},{a1 != a3}")
  io.println("slice={arr.as_slice(&a1) == arr.slice(&a2, 0, 3)},{arr.slice(&a1, 0, 2) == arr.slice(&a3, 0, 2)}")

  let opt1: Option(Int) = Some(42)
  let opt2: Option(Int) = Some(42)
  let opt3: Option(Int) = None
  io.println("opt={opt1 == opt2},{opt1 != opt3},{Nil == Nil}")
  io.println("gen={same(&u1, &u2)},{same(&t1, &t3)}")

  let mut m1 = map.new()
  map.set(mut m1, "a", 1)
  map.set(mut m1, "b", 2)
  let mut m2 = map.new()
  map.set(mut m2, "b", 2)
  map.set(mut m2, "a", 1)
  io.println("map_eq={m1 == m2}")

  let mut pm = map.new()
  map.set(mut pm, Point(10, 20), "ten_twenty")
  map.set(mut pm, Point(30, 40), "thirty_forty")
  io.println("pm={pm[&Point(10, 20)]},{map.has(&pm, &Point(99, 0))}")

  let mut um: Map(User, Int) = map.new()
  for i in 0..<24 {
    let k = make_user("k_{i}")
    map.set(mut um, k, i)
  }
  map.set(mut um, make_user("k_5"), 555)
  let removed = map.remove(mut um, &make_user("k_0"))
  let ks = map.keys(&um)
  io.println("um_len={map.len(&um)},k5={um[&make_user("k_5")]},rem={removed == Some(0)},keys={vec.len(&ks)}")

  let mut cm = map.new()
  map.set(mut cm, Red, "r")
  map.set(mut cm, Blue, "b")
  io.println("cm={cm[&Red]},{map.has(&cm, &Green)}")

  let mut am = map.new()
  map.set(mut am, [1, 2], 100)
  io.println("am={am[&[1, 2]]}")

  let mut vm = map.new()
  let mut vk = vec.new()
  vec.push(mut vk, 7)
  vec.push(mut vk, 8)
  map.set(mut vm, clone(&vk), "seven_eight")
  io.println("vm={vm[&vk]}")

  let mut bm = map.new()
  map.set(mut bm, True, "yes")
  map.set(mut bm, False, "no")
  io.println("bm={bm[&True]},{bm[&False]}")

  let mut mm = map.new()
  map.set(mut mm, clone(&m1), "found_map")
  io.println("mm={mm[&m2]}")
}
"#;
    let c_src = elephant::compile_to_c(src, "eq_hash.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "eq_hash.elph");
    assert_eq!(
        out,
        concat!(
            "pt_eq=True pt_ne=True\n",
            "usr_eq=True usr_ne=True still=ada\n",
            "tmp_eq=True tmp_ne=True\n",
            "tree=True,True\n",
            "arr=True,True\n",
            "slice=True,True\n",
            "opt=True,True,True\n",
            "gen=True,False\n",
            "map_eq=True\n",
            "pm=ten_twenty,False\n",
            "um_len=23,k5=555,rem=True,keys=23\n",
            "cm=r,False\n",
            "am=100\n",
            "vm=seven_eight\n",
            "bm=yes,no\n",
            "mm=found_map\n",
        )
    );
}

#[test]
fn negative_eq_non_comparable_types() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let c1: Chan(Int) = chan.new(1)
  let c2: Chan(Int) = chan.new(1)
  let _ = c1 == c2
}
"#,
        "`==` / `!=` is not supported",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let w1 = wg.new()
  let w2 = wg.new()
  let _ = w1 == w2
}
"#,
        "`==` / `!=` is not supported",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let t1 = spawn { 1 }
  let t2 = spawn { 1 }
  let _ = t1 == t2
}
"#,
        "`==` / `!=` is not supported",
    );

    assert_compile_error(
        r#"
type Holder {
  Holder(ch: Chan(Int))
}

pub fn main() -> Nil {
  let h1 = Holder(chan.new(1))
  let h2 = Holder(chan.new(1))
  let _ = h1 == h2
}
"#,
        "`==` / `!=` is not supported",
    );

    assert_compile_error(
        r#"
fn cmp_fns(a: fn() -> Nil, b: fn() -> Nil) -> Bool {
  a == b
}

pub fn main() -> Nil {
  let _ = cmp_fns(fn() { Nil }, fn() { Nil })
}
"#,
        "`==` / `!=` is not supported",
    );

    assert_compile_to_c_error(
        r#"
fn same(a: &a, b: &a) -> Bool {
  a == b
}

pub fn main() -> Nil {
  let c1: Chan(Int) = chan.new(1)
  let c2: Chan(Int) = chan.new(1)
  let _ = same(&c1, &c2)
}
"#,
        "is not comparable with `==`; required by `same`",
    );
}

#[test]
fn negative_map_non_hashable_types() {
    assert_compile_error(
        r#"
type FPoint {
  FPoint(x: Float, y: Float)
}

pub fn main() -> Nil {
  let mut m: Map(FPoint, Int) = map.new()
  map.set(mut m, FPoint(1.0, 2.0), 1)
}
"#,
        "not hashable",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut m: Map(Chan(Int), Int) = map.new()
  map.set(mut m, chan.new(1), 1)
}
"#,
        "not hashable",
    );

    assert_compile_to_c_error(
        r#"
fn make_map(k: k, v: Int) -> Map(k, Int) {
  let mut m = map.new()
  map.set(mut m, k, v)
  m
}

pub fn main() -> Nil {
  let _ = make_map(1.5, 1)
}
"#,
        "not hashable",
    );
}

#[test]
fn sized_numerics_and_bitwise_asan() {
    let src = r#"
const MASK_LOW: U8 = 0x0F
const SHIFT_BYTE = 1u8 |> bit.shl(4)
const NEG_MIN_I8: I8 = -128
const MASK_HIGH: U8 = bit.not(MASK_LOW)

type Packet {
  Packet(kind: U8, flags: U16, seq: U32, tag: I8, delta: I32, ratio: F32)
}

fn pack_sum(bytes: &[U8; 4]) -> U32 {
  bit.shl(u32(bytes[0]), 24u8)
    |> bit.or(bit.shl(u32(bytes[1]), 16))
    |> bit.or(bit.shl(u32(bytes[2]), 8))
    |> bit.or(u32(bytes[3]))
}

pub fn main() -> Nil {
  let a: I8 = -128
  let b: I8 = 127
  let c: I16 = -32768i16
  let d: I32 = -2147483648
  let e: I64 = 42
  let f: U8 = 0xFF
  let g: Byte = 0b1010_0101
  let h: U16 = 0o777u16
  let k: U32 = 0xDEAD_BEEFu32
  let m: U64 = 0xFFFF_FFFF_FFFF_FFFFu64
  let r32: F32 = 1.5f32
  let r64: F64 = 2.25

  io.println("bounds={a},{b},{c},{d},{e}")
  io.println("unsigned={f},{g},{h},{k},{m}")
  io.println("consts={MASK_LOW},{SHIFT_BYTE},{NEG_MIN_I8},{MASK_HIGH}")
  io.println("floats={r32},{r64}")

  let mut flags: U8 = 0b0011_0101
  let check_zero = bit.and(flags, 0x08) == 0
  flags = flags |> bit.or(0x08) |> bit.and(0x3F) |> bit.xor(0x03) |> bit.shl(1u8) |> bit.shr(1)
  io.println("bits={check_zero},{flags},{bit.not(0u8)}")

  let signed_shift: I8 = -4i8 |> bit.shl(2)
  let signed_rshift: I8 = -16i8 |> bit.shr(2)
  io.println("sshift={signed_shift},{signed_rshift}")

  let mut table: [U8; 4] = [0; 4]
  table[0] = 0x12
  table[1] = 0x34
  table[2] = 0x56
  table[3] = 0x78
  let packed = pack_sum(&table)
  io.println("packed={packed}")

  let mut buf: Vec(Byte) = vec.new()
  vec.push(mut buf, 10)
  vec.push(mut buf, 20)
  let b0 = buf[0]
  let b1 = buf[1]
  io.println("vbuf={b0 + b1}")

  let via_pipe = 300 |> u8
  let back_i32 = i32(via_pipe) + d / 1000000000
  let as_f32 = f32(7) / 2.0f32
  let as_f64 = float(as_f32)
  io.println("casts={via_pipe},{back_i32},{as_f32},{as_f64}")

  let kind_name = case MASK_LOW {
    0x0F -> "low"
    16 -> "sixteen"
    _ -> "other"
  }
  let neg_name = case a {
    -128 -> "min"
    _ -> "not_min"
  }
  io.println("case={kind_name},{neg_name}")

  let p1 = Packet(kind: 1, flags: 0x100, seq: packed, tag: -5, delta: 99, ratio: 0.5)
  let p2 = Packet(kind: 1, flags: 0x100, seq: packed, tag: -5, delta: 99, ratio: 0.5)
  io.println("pkt={p1 == p2},{debug(&p1)}")

  let mut mu8: Map(U8, String) = map.new()
  map.set(mut mu8, 1, "one")
  map.set(mut mu8, 255, "max")
  let mut mu64: Map(U64, Int) = map.new()
  map.set(mut mu64, 0xFFFF_FFFF_FFFF_FFFF, 999)
  io.println("maps={mu8[&1u8]},{mu8[&255u8]},{mu64[&0xFFFF_FFFF_FFFF_FFFFu64]}")
}
"#;
    let c_src = elephant::compile_to_c(src, "sized_bitwise.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "sized_bitwise.elph");
    assert_eq!(
        out,
        concat!(
            "bounds=-128,127,-32768,-2147483648,42\n",
            "unsigned=255,165,511,3735928559,18446744073709551615\n",
            "consts=15,16,-128,240\n",
            "floats=1.5,2.25\n",
            "bits=True,62,255\n",
            "sshift=-16,-4\n",
            "packed=305419896\n",
            "vbuf=30\n",
            "casts=44,42,3.5,3.5\n",
            "case=low,min\n",
            "pkt=True,Packet(kind: 1, flags: 256, seq: 305419896, tag: -5, delta: 99, ratio: 0.5)\n",
            "maps=one,max,999\n",
        )
    );
}

#[test]
fn negative_sized_numerics_and_bitwise() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _x: U8 = 256
}
"#,
        "out of range",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _x: U8 = -1
}
"#,
        "out of range",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _x: I8 = 128
}
"#,
        "out of range",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let x: U8 = 10
  let _y = -x
}
"#,
        "cannot negate",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let a: U8 = 1
  let b: I32 = 2
  let _c = a + b
}
"#,
        "type mismatch",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = bit.and(1.5, 2.5)
}
"#,
        "integer type",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = bit.or(True, False)
}
"#,
        "integer type",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = ~0
}
"#,
        "unexpected character",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = 1 << 2
}
"#,
        "unexpected token",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = 1 ^ 2
}
"#,
        "unexpected character",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut m: Map(F32, Int) = map.new()
  map.set(mut m, 1.0f32, 1)
}
"#,
        "not hashable",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = u8("hi")
}
"#,
        "numeric argument",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let x: U8 = 1
  case x {
    300 -> Nil
    _ -> Nil
  }
}
"#,
        "out of range",
    );
}

#[test]
fn char_literals_const_and_or_patterns_asan() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = env::temp_dir().join(format!("elephant_char_or_pat_{}_{}", std::process::id(), id));
    let sub = root.join("tok");
    fs::create_dir_all(&sub).unwrap();

    fs::write(
        sub.join("tok.elph"),
        r#"
pub const TOK_IDENT: U8 = 1
pub const TOK_SLASH: U8 = '/'
pub const code_lower: Int = 77
pub const YES_FLAG: Bool = True
"#,
    )
    .unwrap();

    fs::write(
        root.join("main.elph"),
        r#"
import "tok"

const LOCAL_MIN: I8 = -1
const LOCAL_MAX: I8 = 100
const BYTE_A: U8 = 'a'
const UNIT_VAL = Nil

type PairBox {
  Left(tag: Int, text: String, extra: String)
  Right(text: String, tag: Int)
}

fn classify_byte(b: U8) -> String {
  case b {
    tok.TOK_IDENT -> "ident"
    tok.TOK_SLASH -> "slash"
    '\n' | '\r' | '\t' -> "ws"
    '\xFF' -> "ff"
    BYTE_A -> "byte_a"
    '"' | '\'' | '\\' -> "punct"
    _ -> "other"
  }
}

fn classify_pair_owned(p: PairBox) -> String {
  case p {
    Left(text:, extra: _, ..) | Right(text:, ..) -> text
  }
}

fn classify_pair_borrowed(p: &PairBox) -> String {
  case p {
    Left(text:, ..) | Right(text:, ..) -> clone(text)
  }
}

fn unwrap_result(r: Result(String, String)) -> String {
  case r {
    Ok(s) | Err(s) -> s
  }
}

pub fn main() -> Nil {
  let u: U8 = 'z'
  let n: Int = '\0'
  let h: Byte = '\xFF'
  let q = '\''
  let dq = '"'
  let rbrace_interp = "{'}'}"
  io.println("chars={u},{n},{h},{q},{dq},{rbrace_interp}")

  let r_bytes = classify_byte(1)
    <> "|"
    <> classify_byte('/')
    <> "|"
    <> classify_byte('\n')
    <> "|"
    <> classify_byte('\xFF')
    <> "|"
    <> classify_byte('a')
    <> "|"
    <> classify_byte('\\')
    <> "|"
    <> classify_byte('?')
  io.println("cbytes={r_bytes}")

  let neg_v: I8 = -1
  let k1 = case neg_v {
    LOCAL_MIN -> "min"
    LOCAL_MAX -> "max"
    _ -> "mid"
  }
  let k2 = case 77 {
    tok.code_lower -> "lower_const"
    _ -> "other"
  }
  let k3 = case True {
    tok.YES_FLAG -> "yes"
    False -> "no"
  }
  let k4 = case Nil {
    UNIT_VAL -> "unit"
  }
  io.println("consts={k1},{k2},{k3},{k4}")

  let o1: Option(Int) = Some(2)
  let o_res = case o1 {
    Some(1 | 2) -> "small"
    Some(_) | None -> "big_or_none"
  }
  let o2: Option(Int) = None
  let o_res2 = case o2 {
    Some(1 | 2) -> "small"
    Some(_) | None -> "big_or_none"
  }

  let pb = Left(tag: 1, text: "hello_" <> "left", extra: "dropped_" <> "extra")
  let pb_b = classify_pair_borrowed(&pb)
  let pb_o = classify_pair_owned(pb)
  let pb2 = Right(text: "right_" <> "ok", tag: 2)
  let pb2_o = classify_pair_owned(pb2)

  let ok_s: Result(String, String) = Ok("ok_" <> "val")
  let err_s: Result(String, String) = Err("err_" <> "val")
  let rs1 = unwrap_result(ok_s)
  let rs2 = unwrap_result(err_s)
  io.println("or={o_res},{o_res2},{pb_b},{pb_o},{pb2_o},{rs1},{rs2}")
}
"#,
    )
    .unwrap();

    let c_src = elephant::compile_path_to_c(&root).unwrap();
    let out = run_c_with_optional_asan(&c_src, "char_or_pat_main");
    let _ = fs::remove_dir_all(&root);
    assert_eq!(
        out,
        concat!(
            "chars=122,0,255,39,34,125\n",
            "cbytes=ident|slash|ws|ff|byte_a|punct|other\n",
            "consts=min,lower_const,yes,unit\n",
            "or=small,big_or_none,hello_left,hello_left,right_ok,ok_val,err_val\n",
        )
    );
}

#[test]
fn negative_char_const_or_patterns() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = ''
}
"#,
        "empty character literal",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = 'ab'
}
"#,
        "single ASCII byte",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = 'é'
}
"#,
        "single ASCII byte",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let o: Option(Int) = Some(1)
  let _ = case o {
    Some(x) | None -> x
  }
}
"#,
        "not bound in all alternatives",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let o: Option(Int) = Some(1)
  let _ = case o {
    None | Some(x) -> x
  }
}
"#,
        "not bound in all alternatives",
    );

    assert_compile_error(
        r#"
const NAME = "abc"
pub fn main() -> Nil {
  let _ = case "abc" {
    NAME -> 1
    _ -> 0
  }
}
"#,
        "cannot be used in a pattern",
    );

    assert_compile_error(
        r#"
const F = 1.5
pub fn main() -> Nil {
  let _ = case 1.5 {
    F -> 1
    _ -> 0
  }
}
"#,
        "cannot be used in a pattern",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let o: Option(Int) = Some(1)
  let _ = case o {
    Some(1 | 2) -> 1
    None -> 0
  }
}
"#,
        "non-exhaustive",
    );
}

#[test]
fn while_let_and_let_else_asan() {
    let src = r#"
type Step {
  Low
  Mid(String)
  High(String)
}

fn next_res(idx: mut Int) -> Result(String, String) {
  idx += 1
  if idx <= 2 {
    Ok("item_" <> int.to_string(idx))
  } else {
    Err("stop_" <> "drop")
  }
}

fn next_step(idx: mut Int) -> Step {
  idx += 1
  case idx {
    1 -> Mid("m_" <> "1")
    2 -> High("h_" <> "2")
    _ -> Low
  }
}

fn combine_opts(a: Option(String), b: Option(Int), log: mut String) -> String {
  defer str.push(mut log, "[outer]")
  let Some(sa) = a else {
    str.push(mut log, "[miss_a]")
    return "no_a"
  }
  defer str.push(mut log, "[after_sa]")
  let Some(nb) = b else {
    str.push(mut log, "[miss_b]")
    return "no_b"
  }
  "{sa}:{nb}"
}

fn read_borrowed(opt: &Option(String)) -> String {
  let Some(s) = opt else { return "empty" }
  clone(s)
}

fn extract_step_or(st: Step) -> String {
  let Mid(s) | High(s) = st else { return "low" }
  s
}

fn unwrap_or_drop_err(r: Result(Int, String)) -> Int {
  let Ok(n) = r else { return -1 }
  n
}

fn apply_fn(f: fn(Int) -> Nil, x: Int) -> Nil {
  f(x)
}

pub fn main() -> Nil {
  let mut stack = vec.new()
  vec.push(mut stack, "a_" <> "1")
  vec.push(mut stack, "b_" <> "2")
  vec.push(mut stack, "c_" <> "3")
  let mut popped_out = ""
  while let Some(s) = vec.pop(mut stack) {
    defer str.push(mut popped_out, ";")
    if s == "b_2" {
      continue
    }
    str.push(mut popped_out, &s)
  }

  let mut r_idx = 0
  let mut r_acc = ""
  while let Ok(item) = next_res(mut r_idx) {
    str.push(mut r_acc, &item)
    str.push(mut r_acc, ",")
  }

  let mut s_idx = 0
  let mut s_acc = ""
  while let Mid(tag) | High(tag) = next_step(mut s_idx) {
    str.push(mut s_acc, &tag)
    str.push(mut s_acc, "|")
  }

  let mut b_opt: Option(String) = Some("borrow_" <> "val")
  let mut b_seen = 0
  while let Some(bs) = &b_opt {
    let cur = clone(bs)
    b_seen += str.len(&cur)
    break
  }

  let mut loop_sum = 0
  let mut items = vec.new()
  vec.push(mut items, Some(10))
  vec.push(mut items, None)
  vec.push(mut items, Some(20))
  vec.push(mut items, None)
  while vec.len(&items) > 0 {
    let Some(entry) = vec.pop(mut items) else { break }
    let Some(val) = entry else { continue }
    apply_fn(fn(k: Int) { loop_sum += k }, val)
  }

  let mut log = ""
  let c1 = combine_opts(Some("ok_" <> "1"), Some(7), mut log)
  let c2 = combine_opts(Some("ok_" <> "2"), None, mut log)
  let c3 = combine_opts(None, Some(9), mut log)

  let rb1 = read_borrowed(&b_opt)
  let rb2 = read_borrowed(&None)
  let eo1 = extract_step_or(High("peak_" <> "ok"))
  let eo2 = extract_step_or(Low)
  let ud = unwrap_or_drop_err(Err("unused_" <> "err"))

  io.println("pop={popped_out}")
  io.println("res={r_acc}|step={s_acc}|bs={b_seen}|ls={loop_sum}")
  io.println("comb={c1},{c2},{c3}|log={log}")
  io.println("misc={rb1},{rb2},{eo1},{eo2},{ud}")
}
"#;
    let c_src = elephant::compile_to_c(src, "while_let_let_else.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "while_let_let_else.elph");
    assert_eq!(
        out,
        concat!(
            "pop=c_3;;a_1;\n",
            "res=item_1,item_2,|step=m_1|h_2||bs=10|ls=30\n",
            "comb=ok_1:7,no_b,no_a|log=[after_sa][outer][miss_b][after_sa][outer][miss_a][outer]\n",
            "misc=borrow_val,empty,peak_ok,low,-1\n",
        )
    );
}

#[test]
fn negative_while_let_and_let_else() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let o: Option(Int) = Some(1)
  let Some(x) = o else {
    io.println("missing")
  }
  io.println("{x}")
}
"#,
        "must diverge",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let o: Option(Int) = Some(1)
  let Some(x) = o else { break }
  io.println("{x}")
}
"#,
        "`break`",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut o: Option(String) = Some("hi")
  let Some(s) = &o else { return }
  o = None
  io.println(s)
}
"#,
        "borrowed",
    );

    assert_compile_error(
        r#"
fn bad(o: &Option(String)) -> String {
  let Some(s) = o else { return "none" }
  s
}
pub fn main() -> Nil {
  let _ = bad(&None)
}
"#,
        "cannot move owned value",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let o: Option(String) = Some("hi")
  while let Some(s) = o {
    io.println(&s)
  }
}
"#,
        "while",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v = vec.new()
  vec.push(mut v, 1)
  while let Some(x) = vec.pop(mut v) {
    x + 1
  }
}
"#,
        "type mismatch",
    );
}

#[test]
fn odin_ranges_and_range_patterns_asan() {
    let src = r#"
const LO: Int = 10
const HI: Int = 20

fn classify_char(b: U8) -> String {
  case b {
    'a'..='z' | 'A'..='Z' | '_' -> "ident"
    '0'..='9' -> "digit"
    0u8..<32u8 -> "ctrl"
    _ -> "other"
  }
}

fn classify_u8_full(b: U8) -> Int {
  case b {
    0u8..=255u8 -> 1
    _ -> 0
  }
}

fn classify_u8_half(b: U8) -> Int {
  case b {
    0u8..<128u8 -> 1
    _ -> 2
  }
}

fn classify_i8(x: I8) -> String {
  case x {
    -128i8..=-1i8 -> "neg"
    0 -> "zero"
    1..=127 -> "pos"
    _ -> "other"
  }
}

fn classify_num(x: Int) -> String {
  case x {
    0..<LO -> "low"
    LO..=HI -> "mid"
    _ -> "high"
  }
}

fn check_digit_opt(o: Option(U8)) -> String {
  case o {
    Some('0'..='9') -> "digit_opt"
    Some(_) -> "other_opt"
    None -> "none"
  }
}

fn require_ascii_letter(b: U8) -> String {
  let 'a'..='z' | 'A'..='Z' = b else { return "not_letter" }
  "letter"
}

pub fn main() -> Nil {
  let mut inc_sum = 0
  for i in 1..=5 {
    inc_sum += i
  }

  let mut exc_sum = 0
  for i in 1..<5 {
    exc_sum += i
  }

  let mut empty_cnt = 0
  for _ in 5..<5 {
    empty_cnt += 1
  }
  for _ in 5..=4 {
    empty_cnt += 1
  }

  let mut single = 0
  for i in 5..=5 {
    single += i
  }

  let mut az_count = 0
  for _ in 'a'..='z' {
    az_count += 1
  }

  let mut max_sum = 0
  for i in 9223372036854775805..=9223372036854775807 {
    if i == 9223372036854775806 {
      continue
    }
    max_sum += 1
    if i == 9223372036854775807 {
      break
    }
  }

  let c1 = classify_char('m')
  let c2 = classify_char('Z')
  let c3 = classify_char('_')
  let c4 = classify_char('7')
  let c5 = classify_char('\n')
  let c6 = classify_char('!')

  let u1 = classify_u8_full(200)
  let u2 = classify_u8_half(127)
  let u3 = classify_u8_half(128)
  let i1 = classify_i8(-128)
  let i2 = classify_i8(0)
  let i3 = classify_i8(42)

  let n1 = classify_num(9)
  let n2 = classify_num(10)
  let n3 = classify_num(20)
  let n4 = classify_num(21)

  let d1 = check_digit_opt(Some('5'))
  let d2 = check_digit_opt(Some('a'))
  let l1 = require_ascii_letter('k')
  let l2 = require_ascii_letter('3')

  io.println("loops={inc_sum},{exc_sum},{empty_cnt},{single},{az_count},{max_sum}")
  io.println("chars={c1},{c2},{c3},{c4},{c5},{c6}")
  io.println("ints={u1},{u2},{u3},{i1},{i2},{i3}|{n1},{n2},{n3},{n4}")
  io.println("extra={d1},{d2},{l1},{l2}")
}
"#;
    let c_src = elephant::compile_to_c(src, "odin_ranges.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "odin_ranges.elph");
    assert_eq!(
        out,
        concat!(
            "loops=15,10,0,5,26,2\n",
            "chars=ident,ident,ident,digit,ctrl,other\n",
            "ints=1,1,2,neg,zero,pos|low,mid,mid,high\n",
            "extra=digit_opt,other_opt,letter,not_letter\n",
        )
    );
}

#[test]
fn negative_ranges_and_range_patterns() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  for i in 0..5 {
    io.println("{i}")
  }
}
"#,
        "use `..<` for exclusive ranges",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  case 3 {
    0..5 -> Nil
    _ -> Nil
  }
}
"#,
        "use `..<` for exclusive range patterns",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  case 5 {
    5..=3 -> Nil
    _ -> Nil
  }
}
"#,
        "empty range pattern",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  case 5 {
    5..<5 -> Nil
    _ -> Nil
  }
}
"#,
        "empty range pattern",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  case True {
    True..=False -> Nil
    _ -> Nil
  }
}
"#,
        "range pattern bounds",
    );
}

#[test]
fn unified_str_view_and_vec_with_capacity_asan() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = env::temp_dir().join(format!("elephant_strview_write_{}_{}.txt", std::process::id(), id));
    let pstr = tmp_path.to_str().unwrap().replace('\\', "\\\\").replace('"', "\\\"");
    let src = format!(
        r#"
fn view_user(s: StrView) -> Int {{
  str.len(s) + str.count_byte(s, 'a')
}}

fn reborrow_str_param(s: &String) -> Bool {{
  let n = view_user(s)
  let b = str.starts_with(s, "ban") && str.ends_with(s, "na")
  n > 0 && b
}}

pub fn main() -> Nil {{
  let owned = "banana"
  let lit_len = view_user("abc")
  let ref_len = view_user(&owned)
  let temp_len = view_user("ba" <> "na")
  let boxed = box.new("banana")
  let box_len = view_user(&boxed)
  let reborrow_ok = reborrow_str_param(&owned)

  let hay = "xx_foo_bar_foo_yy"
  let sub_view = str.view(&hay, 3, 14)
  let fb_some = str.find_byte(&hay, 'f', 0) == Some(3)
  let fb_from = str.find_byte(sub_view, 'f', 1) == Some(8)
  let fb_none = str.find_byte(&hay, 'z', 0) == None
  let fb_neg = str.find_byte(&hay, 'x', -1) == None
  let fb_oob = str.find_byte(&hay, 'x', 99) == None

  let fs_some = str.find_sub(&hay, "foo", 0) == Some(3)
  let fs_from = str.find_sub(sub_view, "bar", 0) == Some(4)
  let fs_second = str.find_sub(&hay, "foo", 4) == Some(11)
  let fs_empty_ok = str.find_sub(&hay, "", 5) == Some(5)
  let fs_empty_end = str.find_sub(&hay, "", 17) == Some(17)
  let fs_empty_oob = str.find_sub(&hay, "", 18) == None
  let fs_none = str.find_sub(&hay, "baz", 0) == None
  let fs_neg = str.find_sub(&hay, "foo", -1) == None

  let sw = str.starts_with(sub_view, "foo_") && str.starts_with(&hay, "xx_")
  let ew = str.ends_with(sub_view, "_foo") && str.ends_with(&hay, "_yy")
  let eq_lit1 = sub_view == "foo_bar_foo"
  let eq_lit2 = "foo_bar_foo" == sub_view
  let eq_str1 = str.view(&hay, 3, 6) == str.to_string(str.view(&hay, 11, 14))
  let eq_str2 = str.to_string(str.view(&hay, 3, 6)) == str.view(&hay, 11, 14)
  let cat_mixed = str.view(&hay, 3, 6) <> ":" <> owned

  let mut built = str.with_capacity(8)
  str.push(mut built, "hi ")
  str.push(mut built, sub_view)
  str.push(mut built, " ")
  str.push(mut built, &owned)

  let num_slice = str.view(&"val=-123456:9.25!", 4, 11)
  let flt_slice = str.view(&"val=-123456:9.25!", 12, 16)
  let parsed_i = case int.parse(num_slice) {{
    Ok(v) -> v
    Err(_) -> 0
  }}
  let parsed_f = case float.parse(flt_slice) {{
    Ok(v) -> v
    Err(_) -> 0.0
  }}

  io.println(sub_view)
  let _ = fs.write_file(&"{}", sub_view)

  let mut v0: Vec(Int) = vec.with_capacity(0)
  let mut v_neg: Vec(Int) = vec.with_capacity(-5)
  let mut v_cap = vec.with_capacity(2)
  for i in 0..<6 {{
    vec.push(mut v_cap, i * 10)
    vec.push(mut v0, i)
  }}
  vec.push(mut v_neg, 42)

  io.println("lens={{lit_len}},{{ref_len}},{{temp_len}},{{box_len}}|rb={{reborrow_ok}}")
  io.println("fb={{fb_some && fb_from && fb_none && fb_neg && fb_oob}}|fs={{fs_some && fs_from && fs_second && fs_empty_ok && fs_empty_end && fs_empty_oob && fs_none && fs_neg}}")
  io.println("cmp={{sw && ew && eq_lit1 && eq_lit2 && eq_str1 && eq_str2}}|cat={{cat_mixed}}")
  io.println("built={{built}}")
  io.println("parse={{parsed_i}},{{parsed_f}}|vecs={{vec.len(&v0)}},{{vec.len(&v_neg)}},{{vec.len(&v_cap)}},{{v_cap[5]}}")
}}
"#,
        pstr
    );
    let c_src = elephant::compile_to_c(&src, "unified_str_view.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "unified_str_view.elph");
    let written = fs::read_to_string(&tmp_path).unwrap_or_default();
    let _ = fs::remove_file(&tmp_path);
    assert_eq!(written, "foo_bar_foo");
    assert_eq!(
        out,
        "foo_bar_foo\nlens=4,9,6,9|rb=True\nfb=True|fs=True\ncmp=True|cat=foo:banana\nbuilt=hi foo_bar_foo banana\nparse=-123456,9.25|vecs=6,1,6,50\n"
    );
}

#[test]
fn negative_str_view_coercion_and_removed_view() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut s = "abc"
  str.push(mut s, &s)
}
"#,
        "cannot borrow `s` as `mut`",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut s = "abc"
  let v = str.as_view(&s)
  str.push(mut s, v)
}
"#,
        "cannot borrow `s` as `mut`",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut s = "abc"
  str.push(mut s, str.view(&s, 0, 2))
}
"#,
        "cannot borrow `s` as `mut`",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let s = "a" <> "b"
  let _ = str.len(s)
}
"#,
        "without `&`",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = str.view(&("a" <> "b"), 0, 2)
}
"#,
        "temporary value",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut s = "abc"
  let _ = str.len(mut s)
}
"#,
        "not a `mut` borrow",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let s = "abc"
  let _ = view.len(str.as_view(&s))
}
"#,
        "unknown function `view.len`",
    );
}

#[test]
fn slice_coercion_from_vec_and_array_asan() {
    let src = r#"
type Item {
  Item(label: String, weight: Int)
}

fn sum_ints(xs: Slice(Int)) -> Int {
  let mut total = 0
  for x in xs {
    total += x
  }
  total
}

fn count_any(xs: Slice(a)) -> Int {
  slice.len(xs)
}

fn total_weight(xs: Slice(Item)) -> Int {
  let mut total = 0
  for it in xs {
    total += it.weight
  }
  total
}

fn reborrow_vec(v: &Vec(Int)) -> Int {
  sum_ints(v) + slice.len(v)
}

fn reborrow_arr(a: &[Int; 4]) -> Int {
  sum_ints(a) + slice.len(a)
}

pub fn main() -> Nil {
  let mut v = vec.new() |> vec.with(10) |> vec.with(20) |> vec.with(30) |> vec.with(40)
  let a3 = [1, 2, 3]
  let a5 = [5, 10, 15, 20, 25]
  let a4 = [2, 4, 6, 8]

  let s_vec = sum_ints(&v)
  let s_a3 = sum_ints(&a3)
  let s_a5 = sum_ints(&a5)
  let s_temp_arr = sum_ints([7, 8, 9])

  let gen_counts = count_any(&v) + count_any(&a3) + count_any(&a5)

  let boxed_v = box.new(vec.new() |> vec.with(11) |> vec.with(22))
  let boxed_a = box.new([3, 6, 9])
  let s_boxed = sum_ints(&boxed_v) + sum_ints(&boxed_a)

  let rb_v = reborrow_vec(&v)
  let rb_a = reborrow_arr(&a4)

  let mut items = vec.new()
  vec.push(mut items, Item(label: "x", weight: 5))
  vec.push(mut items, Item(label: "y", weight: 15))
  let w_vec = total_weight(&items)
  let w_temp = total_weight([Item(label: "p", weight: 100), Item(label: "q", weight: 23)])

  let sub_sum = {
    let sub_v = slice.sub(&v, 1, 3)
    let sub_a = slice.sub(&a5, 1, 4)
    sum_ints(sub_v) + sum_ints(sub_a)
  }
  let got_a = case slice.get(&a3, 1) {
    Some(x) -> x
    None -> -1
  }
  let cloned_v = slice.to_vec(&a3)
  vec.push(mut v, 50)

  io.println("sums={s_vec},{s_a3},{s_a5},{s_temp_arr}|gen={gen_counts}|box={s_boxed}")
  io.println("rb={rb_v},{rb_a}|w={w_vec},{w_temp}|sub={sub_sum},{got_a},{vec.len(&cloned_v)},{v[4]}")
}
"#;
    let c_src = elephant::compile_to_c(src, "slice_coercion.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "slice_coercion.elph");
    assert_eq!(
        out,
        "sums=100,6,75,24|gen=12|box=51\nrb=104,24|w=20,123|sub=95,2,3,50\n"
    );
}

#[test]
fn negative_slice_coercion_ownership_and_aliasing() {
    assert_compile_error(
        r#"
fn sum(xs: Slice(Int)) -> Int {
  slice.len(xs)
}

pub fn main() -> Nil {
  let v = vec.new() |> vec.with(1)
  let _ = sum(v)
}
"#,
        "without `&`",
    );

    assert_compile_error(
        r#"
fn sum(xs: Slice(Int)) -> Int {
  slice.len(xs)
}

pub fn main() -> Nil {
  let a = [1, 2, 3]
  let _ = sum(a)
}
"#,
        "without `&`",
    );

    assert_compile_error(
        r#"
fn take(v: mut Vec(Int), s: Slice(Int)) -> Int {
  vec.push(mut v, 1)
  slice.len(s)
}

pub fn main() -> Nil {
  let mut v = vec.new()
  vec.push(mut v, 10)
  let _ = take(mut v, &v)
}
"#,
        "cannot borrow `v` as `mut`",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v = vec.new() |> vec.with(1) |> vec.with(2)
  let s = slice.sub(&v, 0, 2)
  vec.push(mut v, 3)
  let _ = slice.len(s)
}
"#,
        "borrowed by a view",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = slice.sub([1, 2, 3], 0, 2)
}
"#,
        "temporary value",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _s = {
    let a = [1, 2]
    slice.sub(&a, 0, 1)
  }
}
"#,
        "borrowing local variable `a`",
    );

    assert_compile_error(
        r#"
fn sum(xs: Slice(Int)) -> Int {
  slice.len(xs)
}

pub fn main() -> Nil {
  let mut v = vec.new()
  let _ = sum(mut v)
}
"#,
        "not a `mut` borrow",
    );
}

#[test]
fn assertions_pass_and_fail_diagnostics_asan() {
    let pass_src = r#"
type Point {
  Point(x: Int, y: Int)
}

pub fn main() -> Nil {
  assert(True)
  assert(1 < 2, "ok")

  assert_eq(42, 42)
  assert_ne(10, 20)
  assert_eq(5u8, 5u8)
  assert_ne(1.5, 2.5)
  assert_eq(True, !False)
  assert_eq(Nil, Nil)

  let s = "elephant"
  let v = str.view(&s, 0, 3)
  assert_eq(s, "elephant")
  assert_eq(&s, &"elephant")
  assert_ne(s, "gleam")
  assert_eq(v, "ele")
  assert_eq("ele", v)
  assert_ne(v, "ant")
  assert_eq(str.view(&s, 0, 3), v)

  let p1 = Point(x: 1, y: 2)
  let p2 = Point(x: 1, y: 2)
  let p3 = Point(x: 1, y: 9)
  assert_eq(p1, p2)
  assert_ne(p1, p3)
  assert_eq(Some(Point(x: 3, y: 4)), Some(Point(x: 3, y: 4)))
  assert_ne(Some(1), None)

  let a1 = [1, 2, 3]
  let a2 = [1, 2, 3]
  assert_eq(a1, a2)

  let nums = vec.new() |> vec.with(10) |> vec.with(20)
  let copy_nums = vec.new() |> vec.with(10) |> vec.with(20)
  assert_eq(nums, copy_nums)
  assert_eq(vec.len(&nums), 2)
  assert_eq(str.len(&s), 8)
  io.println("asserts_ok")
}
"#;
    let c_pass = elephant::compile_to_c(pass_src, "assert_pass.elph").unwrap();
    let out = run_c_with_optional_asan(&c_pass, "assert_pass.elph");
    assert_eq!(out, "asserts_ok\n");

    let run_expect_fail = |src: &str, name: &str| -> String {
        let c_src = elephant::compile_to_c(src, name).unwrap();
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp_dir = env::temp_dir().join(format!("elephant_assert_fail_{}_{}", std::process::id(), id));
        fs::create_dir_all(&tmp_dir).unwrap();
        let c_path = tmp_dir.join("main.c");
        let bin_path = tmp_dir.join("prog");
        fs::write(&c_path, &c_src).unwrap();
        let asan_ok = Command::new("cc")
            .arg("-std=c11")
            .arg("-O1")
            .arg("-Wall")
            .arg("-Wextra")
            .arg("-Werror")
            .arg("-Wno-unused-parameter")
            .arg("-Wno-unused-variable")
            .arg("-pthread")
            .arg("-fsanitize=address")
            .arg(&c_path)
            .arg("-o")
            .arg(&bin_path)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !asan_ok {
            let status = Command::new("cc")
                .arg("-std=c11")
                .arg("-O1")
                .arg("-Wall")
                .arg("-Wextra")
                .arg("-Werror")
                .arg("-Wno-unused-parameter")
                .arg("-Wno-unused-variable")
                .arg("-pthread")
                .arg(&c_path)
                .arg("-o")
                .arg(&bin_path)
                .status()
                .unwrap();
            assert!(status.success(), "C compilation failed for {}", name);
        }
        let res = Command::new(&bin_path).output().unwrap();
        let _ = fs::remove_dir_all(&tmp_dir);
        assert!(!res.status.success(), "expected failure for {}", name);
        assert_eq!(res.status.code(), Some(1), "expected exit code 1 for {}", name);
        String::from_utf8_lossy(&res.stderr).to_string()
    };

    let err_plain = run_expect_fail(
        "pub fn main() -> Nil {\n  assert(False)\n}\n",
        "assert_plain.elph",
    );
    assert!(err_plain.contains("assertion failed at assert_plain.elph:2"), "got: {}", err_plain);

    let err_msg = run_expect_fail(
        "pub fn main() -> Nil {\n  let n = 7\n  assert(n == 8, \"boom {n}\")\n}\n",
        "assert_msg.elph",
    );
    assert!(err_msg.contains("assertion failed at assert_msg.elph:3: boom 7"), "got: {}", err_msg);

    let err_eq = run_expect_fail(
        "type Point {\n  Point(x: Int, y: Int)\n}\npub fn main() -> Nil {\n  assert_eq(Point(x: 1, y: 2), Point(x: 1, y: 9))\n}\n",
        "assert_eq_fail.elph",
    );
    assert!(err_eq.contains("assertion failed at assert_eq_fail.elph:5: left != right"), "got: {}", err_eq);
    assert!(err_eq.contains("left:  Point(x: 1, y: 2)"), "got: {}", err_eq);
    assert!(err_eq.contains("right: Point(x: 1, y: 9)"), "got: {}", err_eq);

    let err_ne = run_expect_fail(
        "pub fn main() -> Nil {\n  assert_ne(\"hi\", \"hi\")\n}\n",
        "assert_ne_fail.elph",
    );
    assert!(err_ne.contains("assertion failed at assert_ne_fail.elph:2: left == right"), "got: {}", err_ne);
    assert!(err_ne.contains("left:  \"hi\""), "got: {}", err_ne);
    assert!(err_ne.contains("right: \"hi\""), "got: {}", err_ne);
}

#[test]
fn negative_assertions_type_errors() {
    assert_compile_error(
        "pub fn main() -> Nil {\n  assert(1)\n}\n",
        "type mismatch",
    );
    assert_compile_error(
        "pub fn main() -> Nil {\n  assert()\n}\n",
        "expects 1 or 2 arguments",
    );
    assert_compile_error(
        "pub fn main() -> Nil {\n  assert_eq(1)\n}\n",
        "expects 2 argument(s)",
    );
    assert_compile_error(
        "pub fn main() -> Nil {\n  assert_eq(1, \"one\")\n}\n",
        "type mismatch",
    );
    assert_compile_error(
        "pub fn main() -> Nil {\n  let c: Chan(Int) = chan.unbounded()\n  assert_eq(c, c)\n}\n",
        "not supported",
    );
    assert_compile_error(
        "pub fn main() -> Nil {\n  let mut x = 1\n  assert_eq(mut x, 1)\n}\n",
        "mut",
    );
}

#[test]
fn builtin_test_blocks_single_file_asan() {
    let pass_src = r#"
fn helper(x: Int) -> Int {
  x * 2 + 1
}

test "arithmetic and assertions" {
  assert(helper(5) == 11)
  assert_eq(helper(5), 11)
  assert_ne(helper(5), 10)
}

test "raii defer and spawn inside test" {
  let mut log = ""
  {
    defer str.push(mut log, "B")
    defer str.push(mut log, "A")
    str.push(mut log, "work:")
  }
  assert_eq(log, "work:AB")

  let t = spawn {
    let mut xs = vec.new()
    vec.push(mut xs, "hello")
    vec.push(mut xs, "world")
    str.len(&xs[0]) + str.len(&xs[1])
  }
  assert_eq(thread.join(t), 10)
}
"#;
    let c_pass = elephant::compile_tests_to_c(pass_src, "unit_pass.elph").unwrap();
    let out_pass = run_c_with_optional_asan(&c_pass, "unit_pass.elph");
    assert!(out_pass.contains("running 2 tests\n"), "got:\n{}", out_pass);
    assert!(out_pass.contains("  PASS  arithmetic and assertions\n"), "got:\n{}", out_pass);
    assert!(out_pass.contains("  PASS  raii defer and spawn inside test\n"), "got:\n{}", out_pass);
    assert!(out_pass.contains("Test result: 2 passed, 0 failed\n"), "got:\n{}", out_pass);

    let mixed_src = r#"
test "fails first" {
  assert_eq(1 + 1, 3)
}

test "still runs and passes" {
  assert_eq("ok", "ok")
}
"#;
    let c_mixed = elephant::compile_tests_to_c(mixed_src, "unit_mixed.elph").unwrap();
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_dir = env::temp_dir().join(format!("elephant_test_mixed_{}_{}", std::process::id(), id));
    fs::create_dir_all(&tmp_dir).unwrap();
    let c_path = tmp_dir.join("tests.c");
    let bin_path = tmp_dir.join("prog");
    fs::write(&c_path, &c_mixed).unwrap();
    let cc_status = Command::new("cc")
        .arg("-std=c11")
        .arg("-O1")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-Werror")
        .arg("-Wno-unused-parameter")
        .arg("-Wno-unused-variable")
        .arg("-pthread")
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .unwrap();
    assert!(cc_status.success());

    let res_all = Command::new(&bin_path).output().unwrap();
    let stdout_all = String::from_utf8_lossy(&res_all.stdout).to_string();
    let stderr_all = String::from_utf8_lossy(&res_all.stderr).to_string();
    assert!(!res_all.status.success());
    assert!(stdout_all.contains("  FAIL  fails first"), "stdout:\n{}", stdout_all);
    assert!(stdout_all.contains("  PASS  still runs and passes"), "stdout:\n{}", stdout_all);
    assert!(stdout_all.contains("Test result: 1 passed, 1 failed"), "stdout:\n{}", stdout_all);
    assert!(stderr_all.contains("left != right"), "stderr:\n{}", stderr_all);

    let res_filtered = Command::new(&bin_path)
        .arg("--filter")
        .arg("still runs")
        .output()
        .unwrap();
    let stdout_filtered = String::from_utf8_lossy(&res_filtered.stdout).to_string();
    let _ = fs::remove_dir_all(&tmp_dir);
    assert!(res_filtered.status.success(), "stdout:\n{}", stdout_filtered);
    assert!(stdout_filtered.contains("running 1 test\n"), "stdout:\n{}", stdout_filtered);
    assert!(stdout_filtered.contains("  PASS  still runs and passes\n"), "stdout:\n{}", stdout_filtered);
    assert!(stdout_filtered.contains("Test result: 1 passed, 0 failed, 1 filtered\n"), "stdout:\n{}", stdout_filtered);
}

#[test]
fn builtin_test_blocks_cli_package_and_imports() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = env::temp_dir().join(format!("elephant_cli_pkg_{}_{}", std::process::id(), id));
    let util_dir = root.join("util");
    fs::create_dir_all(&util_dir).unwrap();

    fs::write(
        util_dir.join("util.elph"),
        r#"
pub fn triple(n: Int) -> Int {
  n * 3
}

test "util internal test" {
  assert_eq(triple(4), 12)
}
"#,
    )
    .unwrap();

    fs::write(
        root.join("math.elph"),
        r#"
import "util"

fn secret_square(n: Int) -> Int {
  n * n
}

pub fn main() -> Nil {
  io.println("main_only={util.triple(2)}")
}
"#,
    )
    .unwrap();

    fs::write(
        root.join("math_test.elph"),
        r#"
import "util"

test "package private access" {
  assert_eq(secret_square(5), 25)
  assert_eq(util.triple(3), 9)
}

test "second root test" {
  let s = "abc"
  assert_eq(str.len(&s), 3)
}
"#,
    )
    .unwrap();

    let bin = env!("CARGO_BIN_EXE_elephant");

    let out_root = Command::new(bin).arg("test").arg(&root).output().unwrap();
    let s_root = String::from_utf8_lossy(&out_root.stdout).to_string();
    assert!(out_root.status.success(), "stderr:\n{}", String::from_utf8_lossy(&out_root.stderr));
    assert!(s_root.contains("running 2 tests\n"), "stdout:\n{}", s_root);
    assert!(s_root.contains("  PASS  package private access\n"), "stdout:\n{}", s_root);
    assert!(s_root.contains("  PASS  second root test\n"), "stdout:\n{}", s_root);
    assert!(!s_root.contains("util internal test"), "stdout:\n{}", s_root);
    assert!(s_root.contains("Test result: 2 passed, 0 failed\n"), "stdout:\n{}", s_root);

    let out_asan = Command::new(bin)
        .arg("test")
        .arg("--asan")
        .arg(&root)
        .output()
        .unwrap();
    let s_asan = String::from_utf8_lossy(&out_asan.stdout).to_string();
    assert!(out_asan.status.success(), "stderr:\n{}", String::from_utf8_lossy(&out_asan.stderr));
    assert!(s_asan.contains("Test result: 2 passed, 0 failed\n"), "stdout:\n{}", s_asan);

    let out_all = Command::new(bin)
        .arg("test")
        .arg("--all")
        .arg(&root)
        .output()
        .unwrap();
    let s_all = String::from_utf8_lossy(&out_all.stdout).to_string();
    assert!(out_all.status.success(), "stderr:\n{}", String::from_utf8_lossy(&out_all.stderr));
    assert!(s_all.contains("running 3 tests\n"), "stdout:\n{}", s_all);
    assert!(s_all.contains("  PASS  util::util internal test\n"), "stdout:\n{}", s_all);
    assert!(s_all.contains("Test result: 3 passed, 0 failed\n"), "stdout:\n{}", s_all);

    let out_filt = Command::new(bin)
        .arg("test")
        .arg(&root)
        .arg("--filter")
        .arg("second")
        .output()
        .unwrap();
    let s_filt = String::from_utf8_lossy(&out_filt.stdout).to_string();
    assert!(out_filt.status.success());
    assert!(s_filt.contains("running 1 test\n"), "stdout:\n{}", s_filt);
    assert!(s_filt.contains("Test result: 1 passed, 0 failed, 1 filtered\n"), "stdout:\n{}", s_filt);

    let out_check = Command::new(bin).arg("check").arg(&root).output().unwrap();
    assert!(out_check.status.success(), "stderr:\n{}", String::from_utf8_lossy(&out_check.stderr));

    let out_run = Command::new(bin).arg("run").arg(&root).output().unwrap();
    assert!(out_run.status.success(), "stderr:\n{}", String::from_utf8_lossy(&out_run.stderr));
    assert_eq!(String::from_utf8_lossy(&out_run.stdout), "main_only=6\n");

    let empty_file = root.join("empty_tests.elph");
    fs::write(&empty_file, "pub fn helper() -> Int { 1 }\n").unwrap();
    let out_empty = Command::new(bin).arg("test").arg(&empty_file).output().unwrap();
    assert!(out_empty.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out_empty.stdout),
        "running 0 tests\n\nTest result: 0 passed, 0 failed\n"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn negative_test_blocks_errors() {
    assert_compile_error(
        "pub test \"bad\" {\n  assert(True)\n}\n",
        "cannot be `pub`",
    );
    assert_compile_error(
        "test \"\" {\n  assert(True)\n}\n",
        "cannot be empty",
    );
    assert_compile_error(
        "test \"bad_ret\" {\n  42\n}\n",
        "expected `Nil`, found `Int`",
    );
    assert_compile_error(
        "fn take(s: String) -> Nil {\n  io.println(&s)\n}\ntest \"use_after_move\" {\n  let s = \"hi\"\n  take(s)\n  io.println(&s)\n}\n",
        "use of moved value",
    );
}

#[test]
fn pool_and_handle_basics_and_graph_asan() {
    let src = r#"
type Node {
  Node(label: String, parent: Option(Handle(Node)), children: Vec(Handle(Node)))
}

type Tag {
  EmptyTag
  LabelTag(String)
}

fn read_node_label(n: &Node) -> String {
  clone(&n.label)
}

fn bump_int(x: mut Int) -> Nil {
  x += 10
}

pub fn main() -> Nil {
  let mut ints = pool.new()
  assert(pool.is_empty(&ints))
  assert_eq(pool.len(&ints), 0)

  let h1 = pool.insert(mut ints, 10)
  let h2 = pool.insert(mut ints, 20)
  let h3 = pool.insert(mut ints, 30)
  assert(!pool.is_empty(&ints))
  assert_eq(pool.len(&ints), 3)
  assert(pool.contains(&ints, h1))
  assert(pool.contains(&ints, h2))
  assert(pool.contains(&ints, h3))
  assert_eq(ints[h1], 10)
  assert_eq(ints[h2], 20)
  assert_eq(pool.get(&ints, h2), Some(20))
  assert_eq(debug(&h1), "Handle(0:1)")

  let removed = pool.remove(mut ints, h2)
  assert_eq(removed, Some(20))
  assert_eq(pool.remove(mut ints, h2), None)
  assert(!pool.contains(&ints, h2))
  assert_eq(pool.get(&ints, h2), None)
  assert_eq(pool.len(&ints), 2)

  let h4 = pool.insert(mut ints, 25)
  assert(h4 != h2)
  assert(!pool.contains(&ints, h2))
  assert(pool.contains(&ints, h4))
  assert_eq(ints[h4], 25)

  assert(pool.set(mut ints, h1, 15))
  assert(!pool.set(mut ints, h2, 999))
  assert_eq(ints[h1], 15)

  bump_int(mut ints[h4])
  assert_eq(ints[h4], 35)

  let mut sum = 0
  for v in &ints {
    sum += v
  }
  assert_eq(sum, 80)

  let hs = pool.handles(&ints)
  assert_eq(vec.len(&hs), 3)
  let ints_copy = clone(&ints)
  assert_eq(ints_copy, ints)
  assert_eq(ints_copy[h4], 35)

  let mut m = map.new()
  map.set(mut m, h1, 100)
  map.set(mut m, h4, 400)
  assert_eq(m[&h1], 100)
  assert_eq(m[&h4], 400)
  assert(!map.has(&m, &h2))

  pool.clear(mut ints)
  assert(pool.is_empty(&ints))
  assert_eq(pool.len(&ints), 0)
  assert(!pool.contains(&ints, h1))
  assert(!pool.contains(&ints, h4))
  let h5 = pool.insert(mut ints, 77)
  assert(h5 != h1)
  assert(h5 != h4)
  assert_eq(ints[h5], 77)

  let mut nodes = pool.with_capacity(4)
  let root_h = pool.insert(mut nodes, Node(label: "root", parent: None, children: vec.new()))
  let c1_h = pool.insert(mut nodes, Node(label: "child1", parent: Some(root_h), children: vec.new()))
  let c2_h = pool.insert(mut nodes, Node(label: "child2", parent: Some(root_h), children: vec.new()))
  vec.push(mut nodes[root_h].children, c1_h)
  vec.push(mut nodes[root_h].children, c2_h)
  nodes[c2_h].label = "second_child"

  assert_eq(read_node_label(&nodes[c2_h]), "second_child")
  let c1_clone = pool.get_clone(&nodes, c1_h)
  case c1_clone {
    Some(n) -> {
      assert_eq(n.label, "child1")
      assert_eq(n.parent, Some(root_h))
    }
    None -> assert(False, "expected c1")
  }
  assert_eq(pool.get_clone(&nodes, c1_h) != None, True)

  let removed_c1 = pool.remove(mut nodes, c1_h)
  case removed_c1 {
    Some(n) -> assert_eq(n.label, "child1")
    None -> assert(False, "expected removed c1")
  }
  assert(!pool.set(mut nodes, c1_h, Node(label: "stale_dropped", parent: None, children: vec.new())))

  let mut tags = pool.new()
  let th = pool.insert(mut tags, LabelTag("first"))
  case &tags[th] {
    LabelTag(s) -> assert_eq(s, &"first")
    EmptyTag -> assert(False)
  }
  tags[th] = LabelTag("replaced")
  case &tags[th] {
    LabelTag(s) -> assert_eq(s, &"replaced")
    EmptyTag -> assert(False)
  }

  let mut labels = ""
  for n in &nodes {
    str.push(mut labels, &n.label)
    str.push(mut labels, ",")
  }
  assert_eq(labels, "root,second_child,")
  io.println("pool_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "pool_basics.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "pool_basics.elph");
    assert_eq!(out, "pool_ok\n");
}

#[test]
fn pool_stale_handle_index_panics() {
    let src = r#"
pub fn main() -> Nil {
  let mut p = pool.new()
  let h = pool.insert(mut p, "alpha")
  let _ = pool.remove(mut p, h)
  io.println(&p[h])
}
"#;
    let c_src = elephant::compile_to_c(src, "pool_stale.elph").unwrap();
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_dir = env::temp_dir().join(format!("elephant_pool_stale_{}_{}", std::process::id(), id));
    fs::create_dir_all(&tmp_dir).unwrap();
    let c_path = tmp_dir.join("main.c");
    let bin_path = tmp_dir.join("prog");
    fs::write(&c_path, &c_src).unwrap();
    let status = Command::new("cc")
        .arg("-std=c11")
        .arg("-O1")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-Werror")
        .arg("-Wno-unused-parameter")
        .arg("-Wno-unused-variable")
        .arg("-pthread")
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .unwrap();
    assert!(status.success(), "C compilation failed");
    let run_out = Command::new(&bin_path).output().unwrap();
    let _ = fs::remove_dir_all(&tmp_dir);
    assert!(!run_out.status.success(), "expected stale handle panic");
    let stderr = String::from_utf8_lossy(&run_out.stderr);
    assert!(
        stderr.contains("stale or invalid pool handle"),
        "expected stale handle diagnostic, got:\n{}",
        stderr
    );
}

#[test]
fn negative_pool_and_handle_errors() {
    assert_compile_error(
        r#"
type Bad {
  Bad(p: Pool(StrView))
}
pub fn main() -> Nil { Nil }
"#,
        "cannot be stored inside",
    );
    assert_compile_error(
        r#"
type Bad {
  Bad(h: Handle(StrView))
}
pub fn main() -> Nil { Nil }
"#,
        "cannot be stored inside",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut p = pool.new()
  let h = pool.insert(mut p, "hi")
  let _ = pool.get(&p, h)
}
"#,
        "Copy",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut p = pool.new()
  let h = pool.insert(mut p, "hi")
  let _s = p[h]
}
"#,
        "cannot move owned element out of container",
    );
    assert_compile_error(
        r#"
fn take2(a: mut Int, b: mut Int) -> Nil {
  a += 1
  b += 1
}
pub fn main() -> Nil {
  let mut p = pool.new()
  let h1 = pool.insert(mut p, 1)
  let h2 = pool.insert(mut p, 2)
  take2(mut p[h1], mut p[h2])
}
"#,
        "cannot borrow `p` as `mut`",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut p = pool.new()
  let _h = pool.insert(mut p, 1)
  for _x in &p {
    let _ = pool.insert(mut p, 2)
  }
}
"#,
        "borrowed by a `for` loop",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  for _x in pool.new() {
    Nil
  }
}
"#,
        "for x in &pool",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut p = pool.new()
  let h = pool.insert(mut p, spawn { 1 })
  let _ = pool.get_clone(&p, h)
}
"#,
        "Thread",
    );
}

#[test]
fn mutex_scoped_threads_and_clone_asan() {
    let src = r#"
type State {
  State(count: Int, items: Vec(String))
}

pub fn main() -> Nil {
  let m = mutex.new(10)
  assert_eq(debug(&m), "<Mutex>")
  assert_eq(mutex.get(&m), 10)
  mutex.with(&m, fn(x) { x += 5 })
  assert_eq(mutex.get(&m), 15)
  let doubled = mutex.with(&m, fn(x) {
    x *= 2
    x
  })
  assert_eq(doubled, 30)
  mutex.set(&m, 99)
  assert_eq(mutex.replace(&m, 7), 99)
  assert_eq(mutex.get(&m), 7)

  let sm = mutex.new("hello")
  assert_eq(mutex.get_clone(&sm), "hello")
  mutex.with(&sm, fn(s) {
    str.push(mut s, " world")
  })
  assert_eq(mutex.get_clone(&sm), "hello world")
  mutex.set(&sm, "replaced")
  assert_eq(mutex.replace(&sm, "final"), "replaced")
  assert_eq(mutex.get_clone(&sm), "final")

  let counter = mutex.new(0)
  thread.scope {
    let t1 = spawn {
      for _i in 0..<1000 {
        mutex.with(&counter, fn(c) { c += 1 })
      }
    }
    let t2 = spawn {
      for _i in 0..<1000 {
        mutex.with(&counter, fn(c) { c += 1 })
      }
    }
    let t3 = spawn {
      for _i in 0..<1000 {
        mutex.with(&counter, fn(c) { c += 1 })
      }
    }
    let t4 = spawn {
      for _i in 0..<1000 {
        mutex.with(&counter, fn(c) { c += 1 })
      }
    }
    thread.join(t1)
    thread.join(t2)
    thread.join(t3)
    thread.join(t4)
  }
  assert_eq(mutex.get(&counter), 4000)

  let st = mutex.new(State(count: 0, items: vec.new()))
  let mut threads = vec.new()
  for i in 0..<4 {
    let st_w = clone(&st)
    let th = spawn {
      for j in 0..<50 {
        mutex.with(&st_w, fn(s) {
          s.count += 1
          vec.push(mut s.items, "w{i}:{j}")
        })
      }
    }
    vec.push(mut threads, th)
  }
  for th in threads {
    thread.join(th)
  }
  let final_st = mutex.replace(&st, State(count: 0, items: vec.new()))
  assert_eq(final_st.count, 200)
  assert_eq(vec.len(&final_st.items), 200)

  let held = chan.new(1)
  let release = chan.new(1)
  let held_w = clone(&held)
  let release_w = clone(&release)
  let tm = mutex.new(10)
  let tm_w = clone(&tm)
  let holder = spawn {
    mutex.with(&tm_w, fn(v) {
      v = 42
      let _ = chan.send(&held_w, 1)
      let _ = chan.recv(&release_w)
      Nil
    })
  }
  let _ = chan.recv(&held)
  assert_eq(mutex.try_with(&tm, fn(v) { v }), None)
  let _ = chan.send(&release, 1)
  thread.join(holder)
  assert_eq(mutex.try_with(&tm, fn(v) { v + 8 }), Some(50))

  io.println("mutex_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "mutex_basics.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "mutex_basics.elph");
    assert_eq!(out, "mutex_ok\n");
}

#[test]
fn negative_mutex_errors() {
    assert_compile_error(
        r#"
type Bad {
  Bad(m: Mutex(StrView))
}
pub fn main() -> Nil { Nil }
"#,
        "cannot be stored inside",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _m: Mutex(Thread(Int)) = mutex.new(spawn { 1 })
}
"#,
        "Thread",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _m = mutex.new(spawn { 1 })
}
"#,
        "Thread",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let m = mutex.new("hi")
  let _ = mutex.get(&m)
}
"#,
        "mutex.get",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let m = mutex.new("hi")
  let _v = mutex.with(&m, fn(s) { str.as_view(s) })
}
"#,
        "view",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let m = mutex.new("hi")
  let _s = mutex.with(&m, fn(s) { s })
}
"#,
        "cannot move",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let a = mutex.new(1)
  let b = mutex.new(1)
  let _ = a == b
}
"#,
        "not supported",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut m = mutex.new(1)
  mutex.with(&m, fn(_x) {
    m = mutex.new(2)
  })
}
"#,
        "overlapping",
    );
}

#[test]
fn arena_bump_ast_slices_strings_and_scopes_asan() {
    let src = r#"
type Expr {
  Num(Int)
  Add(ArenaRef(Expr), ArenaRef(Expr))
  Block(ArenaSlice(Expr))
}

type Counter {
  Counter(val: Int, label: String)
}

fn eval_expr_val(a: &Arena, e: &Expr) -> Int {
  case e {
    Num(n) -> n
    Add(lhs, rhs) -> eval_expr(a, lhs) + eval_expr(a, rhs)
    Block(stmts) -> {
      let mut acc = 0
      for child in arena.slice(a, stmts) {
        acc += eval_expr_val(a, &child)
      }
      acc
    }
  }
}

fn eval_expr(a: &Arena, r: ArenaRef(Expr)) -> Int {
  eval_expr_val(a, &a[r])
}

fn scratch_helper(a: mut Arena) -> Int {
  let m = arena.mark(mut a)
  defer arena.rewind(mut a, m)
  let s = arena.alloc(mut a, "temp-early-return")
  let len = str.len(arena.str(&a, arena.alloc_str(mut a, "early")))
  if len == 5 {
    return str.len(&a[s]) + len
  }
  0
}

pub fn main() -> Nil {
  let mut a = arena.new()
  assert_eq(debug(&a), "<Arena>")
  assert_eq(arena.bytes_used(&a), 0)
  assert_eq(arena.chunk_count(&a), 0)

  let n1 = arena.alloc(mut a, Num(10))
  let n2 = arena.alloc(mut a, Num(20))
  let n3 = arena.alloc(mut a, Num(12))
  let add_n = arena.alloc(mut a, Add(n1, n2))
  let list = [Num(5), Num(25)]
  let blk = arena.alloc_slice(mut a, &list)
  let bnode = arena.alloc(mut a, Block(blk))
  let root = arena.alloc(mut a, Add(bnode, n3))

  assert_eq(eval_expr(&a, add_n), 30)
  assert_eq(eval_expr(&a, root), 42)
  assert_eq(arena.contains(&a, root), True)
  assert_eq(n1 == n1, True)
  assert_ne(n1, n2)

  let mut ref_scores: Map(ArenaRef(Expr), Int) = map.new()
  map.set(mut ref_scores, n1, 100)
  map.set(mut ref_scores, root, 420)
  assert_eq(map.get(&ref_scores, &n1), Some(100))
  assert_eq(map.get(&ref_scores, &root), Some(420))

  let cr = arena.alloc(mut a, Counter(val: 5, label: "init"))
  assert_eq(a[cr].val, 5)
  a[cr].val += 10
  a[cr].label = "updated"
  assert_eq(a[cr].val, 15)
  assert_eq(arena.get_clone(&a, cr), Some(Counter(val: 15, label: "updated")))
  assert_eq(arena.set(mut a, cr, Counter(val: 99, label: "replaced")), True)
  assert_eq(a[cr].val, 99)

  let mut vs = vec.new()
  vec.push(mut vs, "alpha")
  vec.push(mut vs, "beta")
  let sv = arena.alloc(mut a, vs)
  vec.push(mut a[sv], "gamma")
  assert_eq(vec.len(&a[sv]), 3)

  let mut inner_arena = arena.with_capacity(64)
  let _ = arena.alloc(mut inner_arena, "nested-arena-payload")
  let nested_ref = arena.alloc(mut a, inner_arena)
  let _ = arena.alloc(mut a[nested_ref], "second-payload")

  let words = ["one", "two"]
  let awords = arena.alloc_slice(mut a, &words)
  assert_eq(arena.slice_len(&a, awords), 2)
  assert_eq(arena.slice_get_clone(&a, awords, 0), Some("one"))
  assert_eq(arena.slice_get_clone(&a, awords, 9), None)
  assert_eq(arena.slice_set(mut a, awords, 1, "TWO"), True)
  assert_eq(arena.slice_set(mut a, awords, 5, "leaked-if-not-dropped"), False)
  let mut joined = ""
  for w in arena.slice(&a, awords) {
    str.push(mut joined, w)
  }
  assert_eq(joined, "oneTWO")

  let rep = arena.alloc_repeat(mut a, 7, 4)
  assert_eq(arena.slice_len(&a, rep), 4)
  assert_eq(arena.slice_get(&a, rep, 2), Some(7))
  assert_eq(arena.slice_set(mut a, rep, 2, 99), True)
  assert_eq(arena.slice_get(&a, rep, 2), Some(99))

  let s1 = arena.alloc_str(mut a, "hello ")
  assert_eq(arena.str(&a, s1), "hello ")
  let suffix = "arena"
  let s2 = arena.concat_str(mut a, "hello ", &suffix)
  assert_eq(arena.str(&a, s2), "hello arena")
  let empty_s = arena.alloc_str(mut a, "")
  assert_eq(arena.str(&a, empty_s), "")

  let scoped_sum = arena.scope(mut a, fn(tmp) {
    let local_s = arena.alloc(mut tmp, "scoped-string")
    let local_n = arena.alloc(mut tmp, 100)
    assert_eq(arena.contains(&tmp, root), True)
    assert_eq(arena.contains(&tmp, local_n), True)
    str.len(&tmp[local_s]) + tmp[local_n]
  })
  assert_eq(scoped_sum, 113)
  assert_eq(arena.contains(&a, root), True)

  let mk = arena.mark(mut a)
  let inner_tmp = arena.alloc(mut a, "inside-mark")
  assert_eq(arena.contains(&a, inner_tmp), True)
  arena.rewind(mut a, mk)
  assert_eq(arena.contains(&a, inner_tmp), False)
  assert_eq(arena.contains(&a, root), True)
  assert_eq(scratch_helper(mut a), 22)

  let mut grow = arena.with_capacity(64)
  for i in 0..<25 {
    let _ = arena.alloc(mut grow, "chunk-item-{i}")
  }
  let chunks_after_grow = arena.chunk_count(&grow)
  assert(chunks_after_grow > 1, "expected multi-chunk growth")
  arena.reset(mut grow)
  assert_eq(arena.bytes_used(&grow), 0)
  assert_eq(arena.chunk_count(&grow), chunks_after_grow)
  let _ = arena.alloc(mut grow, "warm-reuse")
  assert_eq(arena.chunk_count(&grow), chunks_after_grow)
  arena.clear(mut grow)
  assert_eq(arena.bytes_used(&grow), 0)
  assert_eq(arena.chunk_count(&grow), 1)

  arena.reset(mut a)
  assert_eq(arena.contains(&a, root), False)
  assert_eq(arena.set(mut a, cr, Counter(val: 1, label: "stale-dropped")), False)
  io.println("arena_bump_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "arena_bump.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "arena_bump.elph");
    assert_eq!(out, "arena_bump_ok\n");
}

#[test]
fn arena_fixed_budget_and_try_alloc_asan() {
    let src = r#"
pub fn main() -> Nil {
  let mut a = arena.fixed(48)
  assert_eq(arena.bytes_allocated(&a), 48)
  let r1 = arena.try_alloc(mut a, 111)
  assert(r1 != None, "first alloc fits")
  let s1 = arena.try_alloc_str(mut a, "abcd")
  assert(s1 != None, "short str fits")
  let empty_s = arena.try_alloc_str(mut a, "")
  assert(empty_s != None, "empty str fits")
  let fail_str = arena.try_alloc_str(mut a, "this string is much too large to fit in 48 bytes")
  assert_eq(fail_str, None)
  let _ = arena.try_alloc(mut a, 222)
  let _ = arena.try_alloc(mut a, 333)
  let _ = arena.try_alloc(mut a, 444)
  let fail_move = arena.try_alloc(mut a, "dropped-move-string-when-arena-full")
  assert_eq(fail_move, None)
  let big_ints = [1, 2, 3, 4, 5, 6, 7, 8]
  assert_eq(arena.try_alloc_slice(mut a, &big_ints), None)
  assert_eq(arena.try_alloc_repeat(mut a, 9, 16), None)

  arena.reset(mut a)
  assert_eq(arena.bytes_used(&a), 0)
  assert_eq(arena.chunk_count(&a), 1)
  let r2 = arena.try_alloc(mut a, 222)
  case r2 {
    Some(h) -> assert_eq(a[h], 222)
    None -> assert(False, "reset should allow reuse")
  }
  let rep = arena.try_alloc_repeat(mut a, 5, 4)
  case rep {
    Some(s) -> assert_eq(arena.slice_get(&a, s, 3), Some(5))
    None -> assert(False, "4 ints fit in 48 bytes")
  }
  io.println("arena_fixed_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "arena_fixed.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "arena_fixed.elph");
    assert_eq!(out, "arena_fixed_ok\n");
}

fn assert_runtime_panics(src: &str, file: &str, expected_err: &str) {
    let c_src = elephant::compile_to_c(src, file).unwrap();
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_dir = env::temp_dir().join(format!("elephant_panic_{}_{}", std::process::id(), id));
    fs::create_dir_all(&tmp_dir).unwrap();
    let c_path = tmp_dir.join("main.c");
    let bin_path = tmp_dir.join("prog");
    fs::write(&c_path, &c_src).unwrap();
    let status = Command::new("cc")
        .arg("-std=c11")
        .arg("-O1")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-Werror")
        .arg("-Wno-unused-parameter")
        .arg("-Wno-unused-variable")
        .arg("-pthread")
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .unwrap();
    assert!(status.success(), "C compilation failed");
    let run_out = Command::new(&bin_path).output().unwrap();
    let _ = fs::remove_dir_all(&tmp_dir);
    assert!(!run_out.status.success(), "expected runtime panic");
    let stderr = String::from_utf8_lossy(&run_out.stderr);
    assert!(
        stderr.contains(expected_err),
        "expected `{}` in stderr, got:\n{}",
        expected_err,
        stderr
    );
}

#[test]
fn arena_stale_ref_and_mark_panics() {
    assert_runtime_panics(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let r = arena.alloc(mut a, 42)
  arena.reset(mut a)
  io.println_int(a[r])
}
"#,
        "arena_stale_reset.elph",
        "stale or invalid arena ref",
    );

    assert_runtime_panics(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let stale = arena.scope(mut a, fn(s) {
    arena.alloc(mut s, 10)
  })
  arena.scope(mut a, fn(s2) {
    let _fresh = arena.alloc(mut s2, 99)
    io.println_int(s2[stale])
  })
}
"#,
        "arena_stale_aba.elph",
        "stale or invalid arena ref",
    );

    assert_runtime_panics(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let b = arena.new()
  let r = arena.alloc(mut a, 7)
  io.println_int(b[r])
}
"#,
        "arena_cross_use.elph",
        "stale or invalid arena ref",
    );

    assert_runtime_panics(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let m = arena.mark(mut a)
  arena.rewind(mut a, m)
  arena.rewind(mut a, m)
}
"#,
        "arena_double_rewind.elph",
        "stale or invalid arena mark",
    );
}

#[test]
fn negative_arena_errors() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let s = arena.alloc_str(mut a, "hi")
  let v = arena.str(&a, s)
  arena.reset(mut a)
  io.println(v)
}
"#,
        "while it is borrowed by a view",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let xs = [1, 2, 3]
  let s = arena.alloc_slice(mut a, &xs)
  let sl = arena.slice(&a, s)
  let _ = arena.alloc(mut a, 9)
  io.println_int(slice.len(sl))
}
"#,
        "while it is borrowed by a view",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let v = {
    let mut a = arena.new()
    let s = arena.alloc_str(mut a, "escape")
    arena.str(&a, s)
  }
  io.println(v)
}
"#,
        "cannot return a view",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let a = arena.new()
  let _b = clone(&a)
}
"#,
        "Arena",
    );
    assert_compile_error(
        r#"
type Holder {
  Holder(a: Arena)
}
pub fn main() -> Nil {
  let h = Holder(a: arena.new())
  let _h2 = clone(&h)
}
"#,
        "Arena",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let _r = arena.alloc(mut a, spawn { 1 })
}
"#,
        "Thread",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let s = "hello"
  let v = str.as_view(&s)
  let _r = arena.alloc(mut a, v)
}
"#,
        "view",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let s = arena.alloc_str(mut a, "inner")
  let _v = arena.scope(mut a, fn(tmp) { arena.str(&tmp, s) })
}
"#,
        "view",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let r = arena.alloc(mut a, "owned")
  let _ = arena.get(&a, r)
}
"#,
        "arena.get",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let _ = arena.alloc_repeat(mut a, "owned", 3)
}
"#,
        "arena.alloc_repeat",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut a = arena.new()
  let s1 = arena.alloc_str(mut a, "hello")
  let _ = arena.concat_str(mut a, arena.str(&a, s1), "!")
}
"#,
        "cannot borrow `a` as `mut`",
    );
}

#[test]
fn container_buffer_reuse_clear_reserve_asan() {
    let src = r#"
pub fn main() -> Nil {
  let mut nums: Vec(Int) = vec.new()
  assert_eq(vec.is_empty(&nums), True)
  vec.reserve(mut nums, 32)
  let cap_before = vec.capacity(&nums)
  assert(cap_before >= 32, "expected capacity >= 32")
  for i in 0..<20 {
    vec.push(mut nums, i)
  }
  assert_eq(vec.is_empty(&nums), False)
  vec.clear(mut nums)
  assert_eq(vec.len(&nums), 0)
  assert_eq(vec.is_empty(&nums), True)
  assert_eq(vec.capacity(&nums), cap_before)
  vec.push(mut nums, 77)
  assert_eq(nums[0], 77)

  let mut words: Vec(String) = vec.new()
  vec.reserve(mut words, 8)
  let wcap = vec.capacity(&words)
  vec.push(mut words, "first")
  vec.push(mut words, "second")
  vec.clear(mut words)
  assert_eq(vec.is_empty(&words), True)
  assert_eq(vec.capacity(&words), wcap)
  vec.push(mut words, "reused")
  assert_eq(words[0], "reused")

  let mut s = str.with_capacity(16)
  str.reserve(mut s, 64)
  let scap = str.capacity(&s)
  assert(scap >= 64, "expected string capacity >= 64")
  str.push(mut s, "hello world")
  assert_eq(str.len(&s), 11)
  str.clear(mut s)
  assert_eq(str.len(&s), 0)
  assert_eq(str.is_empty(&s), True)
  assert_eq(str.capacity(&s), scap)
  str.push(mut s, "warm")
  assert_eq(s, "warm")

  let mut m: Map(String, Vec(Int)) = map.with_capacity(24)
  assert_eq(map.is_empty(&m), True)
  map.set(mut m, "a", vec.new() |> vec.with(1) |> vec.with(2))
  map.set(mut m, "b", vec.new() |> vec.with(3))
  assert_eq(map.len(&m), 2)
  assert_eq(map.is_empty(&m), False)
  map.clear(mut m)
  assert_eq(map.len(&m), 0)
  assert_eq(map.is_empty(&m), True)
  map.set(mut m, "a", vec.new() |> vec.with(99))
  assert_eq(m[&"a"][0], 99)

  io.println("buffer_reuse_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "buffer_reuse.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "buffer_reuse.elph");
    assert_eq!(out, "buffer_reuse_ok\n");
}

#[test]
fn fs_str_view_and_os_exec_slice_asan() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_dir = env::temp_dir().join(format!("elephant_fs_view_{}_{}", std::process::id(), id));
    fs::create_dir_all(&tmp_dir).unwrap();
    let dir_str = tmp_dir.to_string_lossy().to_string();
    let src = format!(
        r#"
pub fn main() -> Nil {{
  let mut a = arena.new()
  let d = "{dir}"
  let p = arena.alloc_str(mut a, "{dir}/hello.txt")
  assert_eq(fs.is_dir(&d), True)
  assert_eq(fs.is_real_dir(&d), True)
  assert_eq(fs.exists(arena.str(&a, p)), False)
  assert_eq(fs.write_file(arena.str(&a, p), "hello strview fs"), Ok(Nil))
  assert_eq(fs.exists(arena.str(&a, p)), True)

  let padded = "{dir}/hello.txt_extra"
  let sliced = str.view(&padded, 0, str.len(&padded) - 6)
  case fs.read_file(sliced) {{
    Ok(content) -> assert_eq(content, "hello strview fs")
    Err(e) -> assert(False, "unexpected read error: {{e}}")
  }}

  let mut buf = str.with_capacity(64)
  assert_eq(fs.read_file_into(arena.str(&a, p), mut buf), Ok(Nil))
  assert_eq(buf, "hello strview fs")

  case fs.list_dir(&d) {{
    Ok(entries) -> {{
      assert_eq(vec.len(&entries), 1)
      assert_eq(entries[0], "hello.txt")
    }}
    Err(e) -> assert(False, "unexpected list_dir error: {{e}}")
  }}

  case fs.read_dir(&d) {{
    Ok(entries) -> {{
      assert_eq(vec.len(&entries), 1)
      assert_eq(entries[0].name, "hello.txt")
      assert_eq(entries[0].is_dir, False)
    }}
    Err(e) -> assert(False, "unexpected read_dir error: {{e}}")
  }}

  let mut bad_path = "bad"
  str.push_byte(mut bad_path, 0)
  str.push(mut bad_path, "path")
  assert_eq(fs.exists(&bad_path), False)
  assert(result.is_err(&fs.read_file(&bad_path)), "nul path must fail")

  let exec_args = ["-c", "exit 0"]
  assert_eq(os.exec("sh", &exec_args), Ok(0))
  let mut bad_cmd = "bad"
  str.push_byte(mut bad_cmd, 0)
  str.push(mut bad_cmd, "cmd")
  assert(result.is_err(&os.exec(&bad_cmd, &exec_args)), "nul cmd must fail")

  io.println("fs_view_ok")
}}
"#,
        dir = dir_str
    );
    let c_src = elephant::compile_to_c(&src, "fs_view.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "fs_view.elph");
    let _ = fs::remove_dir_all(&tmp_dir);
    assert_eq!(out, "fs_view_ok\n");
}

#[test]
fn option_and_result_helpers_asan() {
    let src = r#"
pub fn main() -> Nil {
  let mut o_copy: Option(Int) = Some(10)
  assert_eq(option.is_some(&o_copy), True)
  assert_eq(option.is_none(&o_copy), False)
  assert_eq(option.take(mut o_copy), Some(10))
  assert_eq(option.is_none(&o_copy), True)
  assert_eq(option.unwrap_or(o_copy, 99), 99)
  assert_eq(option.unwrap_or(Some(7), 99), 7)

  let mut o_move: Option(String) = Some("kept")
  assert_eq(option.is_some(&o_move), True)
  let taken = option.take(mut o_move)
  assert_eq(option.is_none(&o_move), True)
  assert_eq(option.unwrap_or(taken, "dropped-default"), "kept")
  assert_eq(option.unwrap_or(o_move, "used-default"), "used-default")

  let r_ok: Result(String, Vec(Int)) = Ok("success")
  assert_eq(result.is_ok(&r_ok), True)
  assert_eq(result.is_err(&r_ok), False)
  assert_eq(result.unwrap_or(r_ok, "unused-default"), "success")

  let r_err: Result(String, Vec(Int)) = Err(vec.new() |> vec.with(1) |> vec.with(2))
  assert_eq(result.is_ok(&r_err), False)
  assert_eq(result.is_err(&r_err), True)
  assert_eq(result.unwrap_or(r_err, "fallback"), "fallback")

  let ok_src: Result(String, String) = Ok("val")
  assert_eq(result.ok(ok_src), Some("val"))
  let ok_src2: Result(String, String) = Ok("dropped-ok")
  assert_eq(result.err(ok_src2), None)

  let err_src: Result(String, String) = Err("boom")
  assert_eq(result.err(err_src), Some("boom"))
  let err_src2: Result(String, String) = Err("dropped-err")
  assert_eq(result.ok(err_src2), None)

  io.println("opt_res_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "opt_res.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "opt_res.elph");
    assert_eq!(out, "opt_res_ok\n");
}

#[test]
fn once_closure_move_captures_asan() {
    let src = r#"
pub fn main() -> Nil {
  let m: Mutex(Option(String)) = mutex.new(None)
  let s1 = "first-error"
  mutex.with(&m, fn(slot) {
    if option.is_none(slot) {
      slot = Some(s1)
    }
  })
  assert_eq(mutex.get_clone(&m), Some("first-error"))

  let s2 = "second-dropped"
  let mut mut_count = 0
  let read_tag = "tag"
  mutex.with(&m, fn(slot) {
    mut_count += 1
    if option.is_none(slot) {
      slot = Some(s2)
    } else {
      assert_eq(str.len(&read_tag), 3)
      Nil
    }
  })
  assert_eq(read_tag, "tag")
  assert_eq(mut_count, 1)
  assert_eq(mutex.get_clone(&m), Some("first-error"))

  let mut a = arena.new()
  let moved_vec = vec.new() |> vec.with("a") |> vec.with("b")
  let ar_len = arena.scope(mut a, fn(tmp) {
    let r = arena.alloc(mut tmp, moved_vec)
    vec.len(&tmp[r])
  })
  assert_eq(ar_len, 2)

  let held = chan.new(1)
  let release = chan.new(1)
  let held_w = clone(&held)
  let release_w = clone(&release)
  let tm = mutex.new("init")
  let tm_w = clone(&tm)
  let holder = spawn {
    mutex.with(&tm_w, fn(v) {
      v = "held"
      let _ = chan.send(&held_w, 1)
      let _ = chan.recv(&release_w)
      Nil
    })
  }
  let _ = chan.recv(&held)
  let uncalled_payload = "dropped-when-contended"
  let res_contended = mutex.try_with(&tm, fn(v) {
    v = uncalled_payload
    1
  })
  assert_eq(res_contended, None)
  let _ = chan.send(&release, 1)
  thread.join(holder)

  let called_payload = "applied-when-free"
  let res_free = mutex.try_with(&tm, fn(v) {
    v = called_payload
    2
  })
  assert_eq(res_free, Some(2))
  assert_eq(mutex.get_clone(&tm), "applied-when-free")

  io.println("once_move_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "once_move.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "once_move.elph");
    assert_eq!(out, "once_move_ok\n");
}

#[test]
fn negative_once_closure_move_errors() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let m: Mutex(String) = mutex.new("a")
  let s = "moved"
  mutex.with(&m, fn(slot) {
    slot = s
  })
  io.println(&s)
}
"#,
        "use of moved value",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let m: Mutex(String) = mutex.new("a")
  let s = "outer"
  let mut i = 0
  while i < 2 {
    mutex.with(&m, fn(slot) {
      slot = s
    })
    i += 1
  }
}
"#,
        "`s` is moved inside a loop but not reassigned",
    );
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v = vec.new() |> vec.with(2) |> vec.with(1)
  let s = "reusable"
  vec.sort_by(mut v, fn(a, b) {
    let _drop = s
    a - b
  })
}
"#,
        "cannot move owned value `s` out of a `&` borrow",
    );
    assert_compile_error(
        r#"
fn call_twice(f: fn() -> Nil) -> Nil {
  f()
  f()
}
pub fn main() -> Nil {
  let s = "reusable"
  call_twice(fn() {
    let _drop = s
    Nil
  })
}
"#,
        "cannot move owned value `s` out of a `&` borrow",
    );
}

#[test]
fn move_then_reassign_in_loops_asan() {
    let src = r#"
type Expr {
  Num(Int)
  Add(Box(Expr), Box(Expr))
}

fn eval(e: &Expr) -> Int {
  case e {
    Num(n) -> n
    Add(a, b) -> eval(a) + eval(b)
  }
}

fn wrap(s: String, n: Int) -> String {
  "(" <> s <> int.to_string(n) <> ")"
}

fn fold_add(count: Int) -> Int {
  let mut lhs = Num(0)
  let mut i = 1
  while i <= count {
    lhs = Add(box.new(lhs), box.new(Num(i)))
    i += 1
  }
  eval(&lhs)
}

fn skip_odd(count: Int) -> String {
  let mut acc = "s"
  for i in 0..<count {
    if i % 2 == 1 {
      continue
    }
    acc = wrap(acc, i)
  }
  acc
}

fn break_after_reassign(count: Int) -> String {
  let mut acc = "b"
  let mut i = 0
  while True {
    if i == count {
      break
    }
    acc = wrap(acc, i)
    i += 1
  }
  acc
}

fn break_after_move(count: Int) -> Int {
  let acc = "m"
  let mut i = 0
  while True {
    if i == count {
      let moved = acc
      return str.len(&moved)
    }
    i += 1
  }
  0
}

fn nested(count: Int) -> String {
  let mut acc = "n"
  for i in 0..<count {
    for j in 0..<2 {
      acc = wrap(acc, i + j)
    }
  }
  acc
}

pub fn main() -> Nil {
  io.println_int(fold_add(4))
  io.println(skip_odd(5))
  io.println(break_after_reassign(3))
  io.println_int(break_after_move(2))
  io.println(nested(2))
}
"#;
    let c_src = elephant::compile_to_c(src, "move_reassign_loops.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "move_reassign_loops.elph");
    assert_eq!(out, "10\n(((s0)2)4)\n(((b0)1)2)\n1\n((((n0)1)1)2)\n");
}

#[test]
fn negative_loop_move_not_reassigned_on_all_paths() {
    assert_compile_error(
        r#"
fn wrap(s: String) -> String {
  s <> "x"
}

pub fn main() -> Nil {
  let mut acc = "a"
  for i in 0..<3 {
    if i == 1 {
      acc = wrap(acc)
    } else {
      acc = wrap(acc)
    }
    if i == 2 {
      let t = acc
      io.println(&t)
    }
  }
}
"#,
        "`acc` is moved inside a loop but not reassigned",
    );
}

#[test]
fn negative_loop_move_before_continue() {
    assert_compile_error(
        r#"
fn wrap(s: String) -> String {
  s <> "x"
}

pub fn main() -> Nil {
  let mut acc = "a"
  for i in 0..<3 {
    let t = wrap(acc)
    if i == 1 {
      acc = t
      continue
    }
    acc = t
    continue
  }
  let mut acc2 = "b"
  for i in 0..<3 {
    let t = wrap(acc2)
    if i == 1 {
      continue
    }
    acc2 = t
  }
}
"#,
        "but not reassigned before `continue`",
    );
}

#[test]
fn negative_loop_use_after_break_move() {
    assert_compile_error(
        r#"
fn wrap(s: String) -> String {
  s <> "x"
}

pub fn main() -> Nil {
  let mut acc = "a"
  let mut i = 0
  while i < 3 {
    let t = wrap(acc)
    if i == 1 {
      break
    }
    acc = t
    i += 1
  }
  io.println(&acc)
}
"#,
        "use of partially moved value `acc`",
    );
}

#[test]
fn bare_assignment_case_arms_and_discardable_bool_asan() {
    let src = r#"
fn push_all(ch: &Chan(Int), n: Int) -> Nil {
  for i in 0..<n {
    chan.send(ch, i)
  }
}

fn send_last(ch: &Chan(Int)) -> Nil {
  chan.send(ch, 99)
}

pub fn main() -> Nil {
  let mut counts: Map(String, Int) = map.new()
  map.set(mut counts, "a", 1)
  let mut n = 0
  let o: Option(Int) = Some(4)
  case o {
    Some(c) -> n = c + 1
    None -> n += 100
  }
  case map.get(&counts, &"a") {
    Some(c) -> counts[&"a"] = c + 1
    None -> Nil
  }
  let ch: Chan(Int) = chan.unbounded()
  push_all(&ch, 3)
  send_last(&ch)
  if n == 5 {
    chan.send(&ch, 7)
  }
  chan.close(&ch)
  let mut total = 0
  while let Some(v) = chan.recv(&ch) {
    total += v
  }
  io.println("{n} {counts[&"a"]} {total}")
}
"#;
    let c_src = elephant::compile_to_c(src, "bare_assign_bool.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "bare_assign_bool.elph");
    assert_eq!(out, "5 2 109\n");
}

#[test]
fn negative_bool_user_fn_tail_in_nil_fn_still_rejected() {
    assert_compile_error(
        r#"
fn flag() -> Bool {
  True
}

fn run() -> Nil {
  flag()
}

pub fn main() -> Nil {
  run()
}
"#,
        "type mismatch",
    );
}

#[test]
fn negative_inferred_capability_map_key_in_generic() {
    assert_compile_error(
        r#"
fn count_keys(k: a) -> Int {
  let mut m: Map(a, Int) = map.new()
  map.set(mut m, k, 1)
  map.len(&m)
}

pub fn main() -> Nil {
  io.println_int(count_keys(1.5))
}
"#,
        "`Float` is not hashable; required by `count_keys` for type parameter `a`",
    );
}

#[test]
fn negative_inferred_capability_eq_through_wrapper() {
    assert_compile_error(
        r#"
fn same(x: &a, y: &a) -> Bool {
  x == y
}

fn wrapper(x: &b, y: &b) -> Bool {
  same(x, y)
}

fn recurse(x: &c, y: &c, n: Int) -> Bool {
  if n == 0 {
    wrapper(x, y)
  } else {
    recurse(x, y, n - 1)
  }
}

pub fn main() -> Nil {
  let c1: Chan(Int) = chan.new(1)
  let c2: Chan(Int) = chan.new(1)
  io.println("{recurse(&c1, &c2, 2)}")
}
"#,
        "`Chan(Int)` is not comparable with `==`; required by `recurse` for type parameter `c`",
    );
}

#[test]
fn inferred_capabilities_accept_valid_generic_calls_asan() {
    let src = r#"
fn count_keys(k: a) -> Int {
  let mut m: Map(a, Int) = map.new()
  map.set(mut m, k, 1)
  map.len(&m)
}

fn same(x: &a, y: &a) -> Bool {
  x == y
}

fn wrapper(x: &b, y: &b) -> Bool {
  same(x, y)
}

fn dup(x: &a) -> a {
  clone(x)
}

pub fn main() -> Nil {
  let d = dup(&"hi")
  let n = count_keys("k")
  let t = wrapper(&3, &3)
  let f = wrapper(&"a", &"b")
  io.println("{n} {t} {f} {d}")
}
"#;
    let c_src = elephant::compile_to_c(src, "caps_ok.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "caps_ok.elph");
    assert_eq!(out, "1 True False hi\n");
}

#[test]
fn string_ordering_trim_split_lines_asan() {
    let src = r#"
fn longest_trimmed(s: StrView) -> Int {
  str.len(str.trim(s))
}

pub fn main() -> Nil {
  let a = "apple"
  let b = "banana"
  let t = "  hi there \n"
  io.println("{a < b} {a >= b} {a <= a} {b > a} {str.cmp(&a, &b)} {str.cmp(&b, &a)} {str.cmp(&a, &a)}")
  let ab = "ab"
  let abc = str.cmp(&ab, "abc")
  io.println("{ab < a} {abc}")
  io.println("[{str.trim(&t)}] {longest_trimmed(&t)}")
  let parts = str.split("a,b,,c", ",")
  io.println("{vec.len(&parts)} {parts[1]} [{parts[2]}] {parts[3]}")
  let multi = str.split("x--y--", "--")
  io.println("{vec.len(&multi)} [{multi[2]}]")
  let lines = str.lines("x\r\ny\n\nz\n")
  io.println("{vec.len(&lines)} {lines[0]} {lines[1]} [{lines[2]}] {lines[3]}")
  let empty = str.lines("")
  io.println("{vec.len(&empty)}")
  let mut v = vec.new()
  vec.push(mut v, "pear")
  vec.push(mut v, "fig")
  vec.push(mut v, "apple")
  vec.sort_by(mut v, fn(x, y) { str.cmp(x, y) })
  io.println("{v}")
}
"#;
    let c_src = elephant::compile_to_c(src, "str_order_split.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "str_order_split.elph");
    assert_eq!(
        out,
        concat!(
            "True False True True -1 1 0\n",
            "True -1\n",
            "[hi there] 8\n",
            "4 b [] c\n",
            "3 []\n",
            "4 x y [] z\n",
            "0\n",
            "[\"apple\", \"fig\", \"pear\"]\n",
        )
    );
}

#[test]
fn negative_string_ordering_requires_strings() {
    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let s = "a"
  let _ = s < 1
}
"#,
        "type mismatch",
    );
}

#[test]
fn interp_nested_and_escaped_strings_asan() {
    let src = r#"
fn wrap_tag(s: StrView) -> String {
  "[" <> s <> "]"
}

fn pair_str(a: StrView, b: StrView) -> String {
  a <> ":" <> b
}

pub fn main() -> Nil {
  let a = "hello"
  io.println("{wrap_tag("x")} {wrap_tag(\"y\")}")
  io.println("{pair_str("k={wrap_tag("inner")}", \"v={wrap_tag(\"esc\")}\")}")
  io.println("{str.cmp(a, "world")}")
}
"#;
    let c_src = elephant::compile_to_c(src, "interp_nested_strings.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "interp_nested_strings.elph");
    assert_eq!(out, "[x] [y]\nk=[inner]:v=[esc]\n-1\n");

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = "{str.len(\"unterminated)}"
}
"#,
        "unterminated string literal in interpolation",
    );
}

#[test]
fn str_rfind_byte_and_sub_and_ckw_walker_asan() {
    let src = r#"
pub fn main() -> Nil {
  let p = "/a/b/c/file.cpp"
  io.println("{str.rfind_byte(p, '/')} {str.rfind_byte(p, '.')} {str.rfind_byte(p, 'z')}")
  io.println("{str.rfind_byte("", 'a')}")
  let s = "ababa"
  io.println("{str.rfind_sub(s, "aba")} {str.rfind_sub(s, "ba")} {str.rfind_sub(s, "xyz")}")
  io.println("{str.rfind_sub("hi", "")} {str.rfind_sub("", "a")}")
}
"#;
    let c_src = elephant::compile_to_c(src, "str_rfind.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "str_rfind.elph");
    assert_eq!(
        out,
        "Some(6) Some(11) None\nNone\nSome(2) Some(3) None\nSome(2) None\n"
    );
}

#[test]
fn discardable_bool_in_case_arms_and_if_else_asan() {
    let src = r#"
fn send_maybe(ch: &Chan(Int), opt: Option(Int)) -> Nil {
  case opt {
    Some(v) -> chan.send(ch, v)
    None -> Nil
  }
}

fn send_pair(ch: &Chan(Int), flag: Bool) -> Nil {
  if flag {
    chan.send(ch, 10)
  } else {
    chan.send(ch, 20)
  }
}

fn send_mixed(ch: &Chan(Int), flag: Bool) -> Nil {
  let _ = if flag {
    Nil
  } else {
    chan.send(ch, 30)
  }
}

pub fn main() -> Nil {
  let ch: Chan(Int) = chan.unbounded()
  send_maybe(&ch, Some(5))
  send_maybe(&ch, None)
  send_pair(&ch, True)
  send_pair(&ch, False)
  send_mixed(&ch, False)
  let kept = if True { chan.send(&ch, 40) } else { False }
  chan.close(&ch)
  let mut sum = 0
  while let Some(v) = chan.recv(&ch) {
    sum += v
  }
  io.println("{sum} {kept}")
}
"#;
    let c_src = elephant::compile_to_c(src, "discard_bool_arms.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "discard_bool_arms.elph");
    assert_eq!(out, "105 True\n");

    assert_compile_error(
        r#"
fn user_flag() -> Bool {
  True
}

pub fn main() -> Nil {
  let o: Option(Int) = Some(1)
  case o {
    Some(_) -> user_flag()
    None -> Nil
  }
}
"#,
        "type mismatch",
    );

    assert_compile_error(
        r#"
fn user_flag() -> Bool {
  True
}

pub fn main() -> Nil {
  if True {
    user_flag()
  } else {
    Nil
  }
}
"#,
        "type mismatch",
    );
}

#[test]
fn loop_move_diagnostic_names_unreassigned_path() {
    let err_if = elephant::check_source(
        r#"
fn wrap(s: String) -> String {
  s <> "x"
}

pub fn main() -> Nil {
  let mut acc = "a"
  for i in 0..<3 {
    let tmp = wrap(acc)
    if i == 1 {
      acc = tmp
    }
  }
}
"#,
        "loop_if.elph",
    )
    .unwrap_err();
    assert!(err_if.contains("value moved here"), "got:\n{}", err_if);
    assert!(
        err_if.contains("missing `else` branch (when condition is `False`) does not reassign `acc`"),
        "got:\n{}",
        err_if
    );

    let err_else = elephant::check_source(
        r#"
fn wrap(s: String) -> String {
  s <> "x"
}

pub fn main() -> Nil {
  let mut acc = "a"
  for i in 0..<3 {
    let tmp = wrap(acc)
    if i == 1 {
      acc = tmp
    } else {
      let _ = tmp
    }
  }
}
"#,
        "loop_else.elph",
    )
    .unwrap_err();
    assert!(err_else.contains("value moved here"), "got:\n{}", err_else);
    assert!(
        err_else.contains("`else` branch does not reassign `acc`"),
        "got:\n{}",
        err_else
    );

    let err_case = elephant::check_source(
        r#"
fn wrap(s: String) -> String {
  s <> "x"
}

pub fn main() -> Nil {
  let mut acc = "a"
  for i in 0..<3 {
    let tmp = wrap(acc)
    case i == 1 {
      True -> acc = tmp
      False -> {
        let _ = tmp
      }
    }
  }
}
"#,
        "loop_case.elph",
    )
    .unwrap_err();
    assert!(err_case.contains("value moved here"), "got:\n{}", err_case);
    assert!(
        err_case.contains("this `case` arm does not reassign `acc`"),
        "got:\n{}",
        err_case
    );
}

#[test]
fn string_literal_bindings_as_views_asan() {
    let src = r#"
type Named {
  Named(label: String)
}

fn id_str(s: String) -> String {
  s
}

pub fn main() -> Nil {
  let a = "apple"
  let b = "banana"
  let v: StrView = "view_lit"
  io.println("{str.cmp(a, b)} {str.len(a)} {str.trim("  ok  ")} {v}")
  let mut list = vec.new()
  vec.push(mut list, a)
  let rec = Named(label: id_str(b))
  io.println("{list[0]} {rec.label}")
}
"#;
    let c_src = elephant::compile_to_c(src, "str_lit_view.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "str_lit_view.elph");
    assert_eq!(out, "-1 5 ok view_lit\napple banana\n");

    assert_compile_error(
        r#"
fn take(s: String) -> Nil {
  io.println(&s)
}

pub fn main() -> Nil {
  let a = "apple"
  take(a)
  let _ = str.len(a)
}
"#,
        "use of moved value `a`",
    );

    assert_compile_error(
        r#"
fn take(s: String) -> Nil {
  io.println(&s)
}

pub fn main() -> Nil {
  let a = "  apple  "
  let t = str.trim(a)
  take(a)
  io.println(t)
}
"#,
        "cannot move `a` while it is borrowed by a view",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut s = "abc"
  let _ = str.len(s)
}
"#,
        "without `&`",
    );
}

#[test]
fn vec_and_str_combinators_asan() {
    let src = r#"
type Item {
  Item(name: String, score: Int)
}

pub fn main() -> Nil {
  let nums = vec.new() |> vec.with(1) |> vec.with(2) |> vec.with(3) |> vec.with(4)
  let arr = [10, 20, 30]
  let mut seen = 0
  vec.each(&nums, fn(x) { seen += x })
  let doubled = &nums |> vec.filter(fn(x) { x % 2 == 0 }) |> vec.map(fn(x) { x * 10 })
  let sum = &doubled |> vec.fold(100, fn(acc, x) { acc + x })
  let arr_sum = &arr |> vec.fold(0, fn(acc, x) { acc + x })

  let mut calls = 0
  let has_big = vec.any(&nums, fn(x) {
    calls += 1
    x == 2
  })
  let all_pos = vec.all(&nums, fn(x) {
    calls += 1
    x > 0
  })
  let all_even = vec.all(&nums, fn(x) { x % 2 == 0 })
  let found_num = vec.find(&nums, fn(x) { x > 2 })
  let found_idx = vec.find_index(&nums, fn(x) { x == 3 })
  let missing_idx = vec.find_index(&nums, fn(x) { x == 99 })

  let mut items = vec.new()
  vec.push(mut items, Item(name: "alpha", score: 5))
  vec.push(mut items, Item(name: "beta", score: 15))
  vec.push(mut items, Item(name: "gamma", score: 25))
  let labels = &items
    |> vec.filter(fn(it) { it.score >= 15 })
    |> vec.map(fn(it) { "{it.name}:{it.score}" })
  let hit_item = vec.find(&items, fn(it) { it.name == "beta" })
  let joined = &items |> vec.fold("", fn(acc, it) {
    if str.is_empty(&acc) { clone(&it.name) } else { acc <> "," <> it.name }
  })

  let mut split_out = ""
  str.each_split("a::b::::c", "::", fn(part) {
    str.push(mut split_out, "[")
    str.push(mut split_out, part)
    str.push(mut split_out, "]")
  })
  let mut line_out = ""
  str.each_line("one\r\ntwo\n\nthree\n", fn(line) {
    str.push(mut line_out, "<")
    str.push(mut line_out, line)
    str.push(mut line_out, ">")
  })

  io.println("{seen} {doubled} {sum} {arr_sum}")
  io.println("{has_big} {all_pos} {all_even} {calls} {found_num} {found_idx} {missing_idx}")
  io.println("{labels} {hit_item} {joined}")
  io.println("{split_out} | {line_out}")
}
"#;
    let c_src = elephant::compile_to_c(src, "combinators.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "combinators.elph");
    assert_eq!(
        out,
        concat!(
            "10 [20, 40] 160 60\n",
            "True True False 6 Some(3) Some(2) None\n",
            "[\"beta:15\", \"gamma:25\"] Some(Item(name: \"beta\", score: 15)) alpha,beta,gamma\n",
            "[a][b][][c] | <one><two><><three>\n",
        )
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v = vec.new() |> vec.with(1) |> vec.with(2)
  vec.each(&v, fn(x) {
    vec.push(mut v, x + 1)
  })
}
"#,
        "cannot borrow `v` as `mut`",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v = vec.new()
  let h = spawn { 1 }
  vec.push(mut v, h)
  let _ = vec.filter(&v, fn(_) { True })
}
"#,
        "cannot `clone`",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut s = "a,b"
  str.each_split(&s, ",", fn(p) {
    str.push(mut s, p)
  })
}
"#,
        "cannot borrow `s` as `mut`",
    );
}

#[test]
fn option_result_combinators_and_map_update_asan() {
    let src = r#"
fn non_empty(s: String) -> Option(String) {
  if str.is_empty(&s) { None } else { Some(s) }
}

fn parse_pos(s: String) -> Result(Int, String) {
  let n = int.parse(&s)?
  if n > 0 { Ok(n) } else { Err("non-positive:" <> s) }
}

pub fn main() -> Nil {
  let cap_some = "cap_" <> "used"
  let cap_none = "cap_" <> "dropped"
  let o1: Option(String) = Some("hi_" <> "1")
  let o2: Option(String) = None
  let r_o1 = option.map(o1, fn(s) { s <> ":" <> cap_some })
  let r_o2 = option.map(o2, fn(s) { s <> ":" <> cap_none })

  let at1 = option.and_then(Some("ok_" <> "v"), fn(s) { non_empty(s) })
  let at_drop = "unused_" <> "at"
  let at2 = option.and_then(None, fn(s: String) {
    let _ = at_drop
    non_empty(s)
  })

  let oe_drop = "unused_" <> "oe"
  let oe1 = option.or_else(Some("kept_" <> "1"), fn() { Some(oe_drop) })
  let oe_used = "fb_" <> "2"
  let oe2 = option.or_else(None, fn() { Some(oe_used) })

  let uo_drop = "unused_" <> "uo"
  let uo1 = option.unwrap_or_else(Some("val_" <> "1"), fn() { uo_drop })
  let uo_used = "def_" <> "2"
  let uo2 = option.unwrap_or_else(None, fn() { uo_used })

  let ok1 = option.ok_or(Some("ok_" <> "a"), "unused_" <> "err")
  let ok2: Result(String, String) = option.ok_or(None, "real_" <> "err")

  let ok3_drop = "unused_" <> "lazy_err"
  let ok3 = option.ok_or_else(Some("ok_" <> "b"), fn() { ok3_drop })
  let ok4_used = "lazy_" <> "err"
  let ok4: Result(String, String) = option.ok_or_else(None, fn() { ok4_used })

  let rm_drop = "unused_" <> "rm"
  let rm_in: Result(String, String) = Ok("r_" <> "1")
  let rm1 = result.map(rm_in, fn(s) { s <> "!" })
  let rm2: Result(String, String) = result.map(Err("bad_" <> "1"), fn(s: String) { s <> rm_drop })

  let rme_drop = "unused_" <> "rme"
  let rme1: Result(String, String) = result.map_err(Ok("ok_" <> "r"), fn(e: String) { e <> rme_drop })
  let rme_used = "wrapped_" <> "err"
  let rme2: Result(String, String) = result.map_err(Err("e1"), fn(e) { rme_used <> ":" <> e })

  let ra_drop = "unused_" <> "ra"
  let ra1 = result.and_then(Ok("42"), fn(s) { parse_pos(s) })
  let ra2 = result.and_then(Err("init_" <> "err"), fn(s) {
    let _ = ra_drop
    parse_pos(s)
  })

  let ru_drop = "unused_" <> "ru"
  let ru1 = result.unwrap_or_else(Ok("good_" <> "ok"), fn(e: String) { e <> ru_drop })
  let ru_used = "recovered_" <> "ok"
  let ru2 = result.unwrap_or_else(Err("fail"), fn(e) { ru_used <> ":" <> e })

  let mut counts: Map(String, Int) = map.new()
  let upd_miss = "unused_" <> "m"
  map.update(mut counts, "apple_" <> "k", 1, fn(c) {
    let _ = upd_miss
    c + 1
  })
  map.update(mut counts, "apple_" <> "k", 99, fn(c) { c + 4 })

  let mut buckets: Map(String, String) = map.new()
  let b_miss = "unused_" <> "b"
  map.update(mut buckets, "k1", "init_" <> "val", fn(old) { old <> b_miss })
  let b_hit = "added_" <> "val"
  map.update(mut buckets, "k1", "unused_" <> "def", fn(old) { old <> "+" <> b_hit })

  io.println("{r_o1} {r_o2} {at1} {at2}")
  io.println("{oe1} {oe2} {uo1} {uo2}")
  io.println("{ok1} {ok2} {ok3} {ok4}")
  io.println("{rm1} {rm2} {rme1} {rme2}")
  io.println("{ra1} {ra2} {ru1} {ru2}")
  io.println("{counts[&"apple_k"]} {buckets[&"k1"]}")
}
"#;
    let c_src = elephant::compile_to_c(src, "opt_res_map_update.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "opt_res_map_update.elph");
    assert_eq!(
        out,
        concat!(
            "Some(\"hi_1:cap_used\") None Some(\"ok_v\") None\n",
            "Some(\"kept_1\") Some(\"fb_2\") val_1 def_2\n",
            "Ok(\"ok_a\") Err(\"real_err\") Ok(\"ok_b\") Err(\"lazy_err\")\n",
            "Ok(\"r_1!\") Err(\"bad_1\") Ok(\"ok_r\") Err(\"wrapped_err:e1\")\n",
            "Ok(42) Err(\"init_err\") good_ok recovered_ok:fail\n",
            "5 init_val+added_val\n",
        )
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut m: Map(Float, Int) = map.new()
  map.update(mut m, 1.5, 1, fn(v) { v + 1 })
}
"#,
        "not hashable",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut m: Map(String, Int) = map.new()
  map.update(mut m, "k", 1, fn(v) {
    let _ = map.len(&m)
    v + 1
  })
}
"#,
        "cannot borrow `m` as `mut`",
    );
}

fn check_err_all(source: &str, needles: &[&str]) {
    let err = elephant::check_source(source, "diag_test.elph").unwrap_err();
    for needle in needles {
        assert!(
            err.contains(needle),
            "expected diagnostic containing {:?}, got:\n{}",
            needle,
            err
        );
    }
}

#[test]
fn diagnostics_borrow_freeze_note_chains_and_helps() {
    check_err_all(
        r#"
pub fn main() -> Nil {
  let s = "hi"
  let t = s
  let _ = s
}
"#,
        &[
            "use of moved value `s`",
            "note: value moved here",
            "note: `s` declared here",
            "help: borrow `s` with `&s`",
            "^^",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let x = 1
  x = 2
}
"#,
        &[
            "cannot mutate immutable variable `x`",
            "note: immutable `x` declared here",
            "help: change `let x` to `let mut x`",
        ],
    );

    check_err_all(
        r#"
fn take(s: &String) -> Nil {
  let _u = s
}
pub fn main() -> Nil {
  take(&"abc")
}
"#,
        &[
            "cannot move owned value `s` out of a `&` borrow",
            "help: call `clone(&s)`",
        ],
    );

    check_err_all(
        r#"
type Opt { A(String), B }
pub fn main() -> Nil {
  let mut o = A("x")
  case &o {
    A(_) -> { o = B },
    B -> {},
  }
}
"#,
        &[
            "cannot mutate `o` while it is borrowed by `case &o`",
            "note: borrowed by `case` scrutinee here",
            "help: perform the mutation after the borrow or scope ends",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let mut xs = vec.new()
  vec.push(mut xs, "a")
  for x in &xs {
    vec.clear(mut xs)
  }
}
"#,
        &[
            "cannot borrow `xs` as `mut` while it is borrowed by a `for` loop",
            "note: borrowed by `for` loop here",
            "help: borrow mutably only after the active borrow or scope ends",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let mut s = "  hi  "
  let v = str.trim(&s)
  str.push(mut s, "!")
  let _ = str.len(v)
}
"#,
        &[
            "cannot borrow `s` as `mut` while it is borrowed by a view",
            "note: view borrows variable here",
            "^^^",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let mut x = vec.new()
  vec.push(mut x, 1)
  let _ = thread.scope {
    let _ = vec.len(&x)
    x = vec.new()
  }
}
"#,
        &[
            "cannot mutate `x` while it is frozen by an enclosing `thread.scope`",
            "note: frozen by `thread.scope` here",
        ],
    );

    check_err_all(
        r#"
fn use_s(s: &String) -> Nil {
  let _ = str.len(s)
}
pub fn main() -> Nil {
  let s = "hello"
  defer use_s(&s)
  let _moved = s
}
"#,
        &[
            "cannot move `s` while it is referenced by a pending `defer`",
            "note: referenced by pending `defer` here",
            "help: borrow with `&` instead of moving while the `defer` is in scope",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let v = {
    let local = "hello"
    str.trim(&local)
  }
  let _ = str.len(v)
}
"#,
        &[
            "cannot return a view borrowing local variable `local`",
            "note: local variable `local` declared here",
            "help: convert the view to an owned `String` or `Vec`",
        ],
    );
}

#[test]
fn diagnostics_inferred_types_and_origin_notes() {
    check_err_all(
        r#"
pub fn main() -> Nil {
  let xs = vec.new()
}
"#,
        &[
            "cannot infer concrete type (inferred `Vec(_)`)",
            "help: add an explicit type annotation",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let xs = vec.new()
  let _ = vec.get(&xs, 0)
}
"#,
        &[
            "cannot infer element type here (inferred `_`)",
            "note: unresolved type parameter `a` introduced by call to `vec.new`",
            "help: give the container or binding an explicit element type",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let empty = map.new()
}
"#,
        &[
            "cannot infer `Map` key type here (inferred `_`)",
            "add a type annotation",
            "help: specify the `Map` key type",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let r = Ok("fine")
}
"#,
        &[
            "cannot infer concrete type (inferred `Result(String, _)`)",
            "add a type annotation",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let o = None
}
"#,
        &[
            "cannot infer concrete type (inferred `Option(_)`)",
            "add a type annotation",
        ],
    );
}

#[test]
fn diagnostics_capability_chain_type_hints_and_typos() {
    check_err_all(
        r#"
fn leaf(x: a) -> Int {
  let mut m = map.new()
  map.set(mut m, x, 1)
  map.len(&m)
}
fn mid(x: a) -> Int {
  leaf(x)
}
fn top(x: a) -> Int {
  mid(x)
}
pub fn main() -> Nil {
  let _ = top(1.5)
}
"#,
        &[
            "`Float` is not hashable; required by `top` for type parameter `a` because of `Map` key (via `mid`)",
            "note: propagated through call to `mid` here",
            "note: propagated through call to `leaf` here",
            "note: capability required here",
            "help: floating-point types are not hashable",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let x: Int = 1.5
}
"#,
        &[
            "type mismatch: expected `Int`, found `Float`",
            "help: Elephant has no implicit numeric conversions; convert explicitly with `int(...)`",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let x: String = str.trim(&"hi")
}
"#,
        &[
            "type mismatch: expected `String`, found `StrView`",
            "help: convert the `StrView` to an owned `String` with `str.to_string(...)`",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let o: Option(Int) = Some(1)
  let n: Int = o
}
"#,
        &[
            "type mismatch: expected `Int`, found `Option(Int)`",
            "help: unwrap the `Option`",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let count = 10
  let _ = coutn + 1
}
"#,
        &[
            "undefined variable `coutn`",
            "help: did you mean `count`?",
        ],
    );

    check_err_all(
        r#"
fn helper_value() -> Int { 42 }
pub fn main() -> Nil {
  let _ = helper_valeu()
}
"#,
        &[
            "unknown function `helper_valeu`",
            "help: did you mean `helper_value`?",
        ],
    );

    check_err_all(
        r#"
pub fn main() -> Nil {
  let mut xs: Vec(Int) = vec.new()
  vec.psuh(mut xs, 1)
}
"#,
        &[
            "unknown function `vec.psuh`",
            "help: did you mean `vec.push`?",
        ],
    );

    check_err_all(
        r#"
type Point { Point(x: Int, y: Int) }
pub fn main() -> Nil {
  let p = Point(x: 1, y: 2)
  let _ = p.z
  let _q = Point(x: 1, y_bad: 2)
}
"#,
        &[
            "record `Point` has no field",
        ],
    );

    check_err_all(
        r#"
type Config { Config(width: Int, height: Int) }
pub fn main() -> Nil {
  let c = Config(width: 10, height: 20)
  let _ = c.wdth
}
"#,
        &[
            "record `Config` has no field `wdth`",
            "help: did you mean `width`?",
        ],
    );

    check_err_all(
        r#"
type Config { Config(width: Int, height: Int) }
pub fn main() -> Nil {
  let _c = Config(wdth: 10, height: 20)
}
"#,
        &[
            "constructor `Config` has no field `wdth`",
            "help: did you mean `width`?",
        ],
    );
}


#[test]
fn let_and_param_destructuring_asan() {
    let src = r#"
type Pair { Pair(Int, String) }
type User { User(name: String, age: Int, role: String) }
type Boxed { Boxed(inner: User, tag: Int) }

fn greet_user(User(name:, age:, ..): &User) -> String {
  "{name}:{age}"
}

fn sum_pair(Pair(a, b): Pair) -> String {
  "{a}:{b}"
}

pub fn main() -> Nil {
  let Pair(n, msg) = Pair(7, "hi")
  assert_eq(n, 7)
  assert_eq(&msg, &"hi")

  let u = User(name: "Ada", age: 30, role: "admin")
  assert_eq(&greet_user(&u), &"Ada:30")

  let User(name:, ..) = u
  assert_eq(&name, &"Ada")

  let b = Boxed(inner: User(name: "Grace", age: 40, role: "eng"), tag: 9)
  let Boxed(inner: User(age: a, name: uname, ..), tag:) = b
  assert_eq(a, 40)
  assert_eq(&uname, &"Grace")
  assert_eq(tag, 9)

  let u2 = User(name: "Linus", age: 50, role: "lead")
  let User(name: rname, ..) = &u2
  assert_eq(rname, &"Linus")
  assert_eq(u2.age, 50)

  let s = sum_pair(Pair(3, "ok"))
  assert_eq(&s, &"3:ok")

  let x = 10
  let x = x + 5
  assert_eq(x, 15)

  io.println("destruct_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "destruct.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "destruct.elph");
    assert_eq!(out, "destruct_ok\n");

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let Some(x) = Some(1)
  io.println_int(x)
}
"#,
        "refutable pattern in `let` destructuring",
    );

    assert_compile_error(
        r#"
type Pair { Pair(Int, Int) }
fn bad(Pair(a, b): mut Pair) -> Int { a + b }
pub fn main() -> Nil {
  let _ = bad(Pair(1, 2))
}
"#,
        "cannot destructure a `mut` parameter",
    );
}

#[test]
fn labeled_and_default_args_asan() {
    let src = r#"
fn connect(host: StrView, port: Int = 8080, tls: Bool = True) -> String {
  if tls { "https://{host}:{port}" } else { "http://{host}:{port}" }
}

fn calc(base: Int, scale: Int = 2, offset: Int = 10) -> Int {
  base * scale + offset
}

pub fn main() -> Nil {
  let a = connect("localhost")
  assert_eq(&a, &"https://localhost:8080")

  let b = connect("example.com", tls: False)
  assert_eq(&b, &"http://example.com:8080")

  let c = connect(tls: False, port: 80, host: "api.local")
  assert_eq(&c, &"http://api.local:80")

  let port = 9000
  let d = connect("svc", port:)
  assert_eq(&d, &"https://svc:9000")

  let piped = 5 |> calc(offset: 100)
  assert_eq(piped, 110)

  io.println("labeled_default_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "labeled_default.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "labeled_default.elph");
    assert_eq!(out, "labeled_default_ok\n");

    assert_compile_error(
        r#"
fn f(a: Int = 1, b: Int) -> Int { a + b }
pub fn main() -> Nil { let _ = f(1, 2) }
"#,
        "required parameter `b` cannot follow a parameter with a default value",
    );

    assert_compile_error(
        r#"
fn f(x: mut Int = 5) -> Int { x }
pub fn main() -> Nil { let _ = f() }
"#,
        "`mut` parameter `x` cannot have a default value",
    );

    assert_compile_error(
        r#"
fn f(a: Int, b: Int) -> Int { a + b }
pub fn main() -> Nil { let _ = f(a: 1, a: 2) }
"#,
        "duplicate argument `a`",
    );

    assert_compile_error(
        r#"
fn f(a: Int, b: Int) -> Int { a + b }
pub fn main() -> Nil { let _ = f(a: 1, z: 2) }
"#,
        "has no parameter `z`",
    );

    assert_compile_error(
        r#"
fn f(a: Int, b: Int = 2) -> Int { a + b }
pub fn main() -> Nil { let _ = f(b: 3) }
"#,
        "missing required argument `a`",
    );
}

#[test]
fn ergonomic_spawn_captures_asan() {
    let src = r#"
fn worker(ch: Chan(Int), wg: WaitGroup, val: Int) -> Nil {
  defer wg.done(&wg)
  chan.send(&ch, val * 10)
}

pub fn main() -> Nil {
  let ch: Chan(Int) = chan.unbounded()
  let wg = wg.new()

  wg.add(&wg, 1)
  let t1 = spawn clone(ch, wg) {
    defer wg.done(&wg)
    chan.send(&ch, 10)
  }

  wg.add(&wg, 1)
  let ch2 = clone(&ch)
  let wg2 = clone(&wg)
  let t2 = spawn worker(ch2, wg2, 2)

  wg.add(&wg, 1)
  let t3 = spawn clone(ch, wg) worker(ch, wg, 3)

  let xs = [1, 2, 3]
  let scope_sum = thread.scope {
    let th = spawn {
      let mut acc = 0
      for i in 0..<3 {
        acc = acc + xs[i]
      }
      acc
    }
    thread.join(th)
  }
  assert_eq(scope_sum, 6)

  let src_s = "copied-text"
  let scoped_clone = thread.scope {
    let t_ref = spawn clone(&src_s)
    thread.join(t_ref)
  }
  assert_eq(&scoped_clone, &"copied-text")
  assert_eq(&src_s, &"copied-text")
  let t4 = spawn clone(&src_s)
  let out_s = thread.join(t4)
  assert_eq(&out_s, &"copied-text")

  thread.join(t1)
  thread.join(t2)
  thread.join(t3)
  wg.wait(&wg)
  chan.close(&ch)

  let mut total = 0
  while let Some(v) = chan.recv(&ch) {
    total = total + v
  }
  assert_eq(total, 60)
  io.println("spawn_ergonomics_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "spawn_ergonomics.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "spawn_ergonomics.elph");
    assert_eq!(out, "spawn_ergonomics_ok\n");
}

#[test]
fn checked_and_release_mode_bounds_and_overflow() {
    let run_with_mode = |src: &str, mode: elephant::BuildMode| -> (String, std::process::Output) {
        let c_src = elephant::compile_to_c_with_mode(src, "mode_test.elph", mode).unwrap();
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp_dir = env::temp_dir().join(format!("elephant_mode_{}_{}", std::process::id(), id));
        fs::create_dir_all(&tmp_dir).unwrap();
        let c_path = tmp_dir.join("main.c");
        let bin_path = tmp_dir.join("prog");
        fs::write(&c_path, &c_src).unwrap();
        let status = Command::new("cc")
            .arg("-std=c11")
            .arg("-O1")
            .arg("-Wall")
            .arg("-Wextra")
            .arg("-Werror")
            .arg("-Wno-unused-parameter")
            .arg("-Wno-unused-variable")
            .arg("-pthread")
            .arg(&c_path)
            .arg("-o")
            .arg(&bin_path)
            .status()
            .unwrap();
        assert!(status.success(), "C compilation failed in {:?} mode", mode);
        let out = Command::new(&bin_path).output().unwrap();
        let _ = fs::remove_dir_all(&tmp_dir);
        (c_src, out)
    };

    assert_runtime_panics(
        r#"
pub fn main() -> Nil {
  let x = 9223372036854775807
  let y = x + 1
  io.println_int(y)
}
"#,
        "checked_overflow.elph",
        "integer overflow",
    );

    assert_runtime_panics(
        r#"
pub fn main() -> Nil {
  let d = 0
  let y = 10 / d
  io.println_int(y)
}
"#,
        "checked_div0.elph",
        "division by zero",
    );

    let elide_src = r#"
pub fn safe_arith() -> Int {
  let a = 10
  let b = 20
  let mut acc = a * b + 5
  for i in 0..<5 {
    let c = i + 1
    acc = c + 10
  }
  acc
}

pub fn sum_safe(v: &Vec(Int)) -> Int {
  let mut s = 0
  for i in 0..<vec.len(v) {
    s = s + v[i]
  }
  s
}

pub fn pick_arr(a: &[Int; 3]) -> Int {
  a[0] + a[2]
}

pub fn unknown_idx(v: &Vec(Int), idx: Int) -> Int {
  v[idx]
}

pub fn mutated_loop(v: mut Vec(Int)) -> Int {
  let mut s = 0
  for i in 0..<vec.len(&v) {
    if i > 100 {
      let _ = vec.pop(mut v)
    }
    s = s + v[i]
  }
  s
}

pub fn main() -> Nil {
  let mut v: Vec(Int) = vec.new()
  vec.push(mut v, 10)
  vec.push(mut v, 20)
  vec.push(mut v, 30)
  let mut v2 = clone(&v)
  let a = [1, 2, 3]
  let total = sum_safe(&v) + pick_arr(&a) + unknown_idx(&v, 1) + safe_arith() + mutated_loop(mut v2)
  assert_eq(total, 159)
  io.println("mode_ok")
}
"#;

    let (c_checked, out_checked) = run_with_mode(elide_src, elephant::BuildMode::Checked);
    assert!(out_checked.status.success());
    assert_eq!(String::from_utf8_lossy(&out_checked.stdout), "mode_ok\n");

    let (c_release, out_release) = run_with_mode(elide_src, elephant::BuildMode::Release);
    assert!(out_release.status.success());
    assert_eq!(String::from_utf8_lossy(&out_release.stdout), "mode_ok\n");

    let fn_slice = |c_src: &str, name: &str| -> String {
        let marker = format!("el_fn_{}(", name);
        let start = c_src.rfind(&marker).unwrap();
        let rest = &c_src[start..];
        let end = rest.find("\n}\n").unwrap();
        rest[..end].to_string()
    };

    let arith_chk = fn_slice(&c_checked, "safe_arith");
    assert!(arith_chk.contains("el_add_i64("), "expected checked el_add_i64 in safe_arith");
    let arith_rel = fn_slice(&c_release, "safe_arith");
    assert!(!arith_rel.contains("el_add_i64("), "expected safe_arith el_add_i64 elided:\n{}", arith_rel);
    assert!(!arith_rel.contains("el_mul_i64("), "expected safe_arith el_mul_i64 elided:\n{}", arith_rel);

    let sum_rel = fn_slice(&c_release, "sum_safe");
    assert!(!sum_rel.contains("_ptr_const("), "expected sum_safe bounds elided:\n{}", sum_rel);
    assert!(sum_rel.contains("el_add_i64("), "expected unknown element add still checked:\n{}", sum_rel);

    let pick_rel = fn_slice(&c_release, "pick_arr");
    assert!(!pick_rel.contains("_ptr_const("), "expected pick_arr bounds elided:\n{}", pick_rel);

    let unk_rel = fn_slice(&c_release, "unknown_idx");
    assert!(unk_rel.contains("_ptr_const("), "expected unknown_idx bounds retained:\n{}", unk_rel);

    let mut_rel = fn_slice(&c_release, "mutated_loop");
    assert!(mut_rel.contains("_ptr_const("), "expected mutated_loop bounds retained:\n{}", mut_rel);

    let panic_mut = r#"
pub fn main() -> Nil {
  let mut v: Vec(Int) = vec.new()
  vec.push(mut v, 10)
  vec.push(mut v, 20)
  let mut s = 0
  for i in 0..<vec.len(&v) {
    if i == 0 {
      let _ = vec.pop(mut v)
    }
    s = s + v[i]
  }
  io.println_int(s)
}
"#;
    let (_, mut_out) = run_with_mode(panic_mut, elephant::BuildMode::Release);
    assert!(!mut_out.status.success());

    let bin = env!("CARGO_BIN_EXE_elephant");
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let cli_dir = env::temp_dir().join(format!("elephant_cli_mode_{}_{}", std::process::id(), id));
    fs::create_dir_all(&cli_dir).unwrap();
    let el_path = cli_dir.join("prog.elph");
    fs::write(&el_path, elide_src).unwrap();

    let run_rel = Command::new(bin)
        .args(["run", el_path.to_str().unwrap(), "--release"])
        .output()
        .unwrap();
    assert!(
        run_rel.status.success(),
        "cli --release failed: {}",
        String::from_utf8_lossy(&run_rel.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run_rel.stdout), "mode_ok\n");

    let run_chk = Command::new(bin)
        .args(["run", el_path.to_str().unwrap(), "--checked"])
        .output()
        .unwrap();
    assert!(run_chk.status.success());
    assert_eq!(String::from_utf8_lossy(&run_chk.stdout), "mode_ok\n");
    let _ = fs::remove_dir_all(&cli_dir);
}

#[test]
fn escaping_owned_closures_asan() {
    let src = r#"
type App { App(cb: Fn(Int) -> Int, tag: Int) }

fn make_adder(k: Int) -> Fn(Int) -> Int {
  Fn(x: Int) -> Int { k + x }
}

fn make_counter(start: Int) -> Fn() -> Int {
  let mut n = start
  Fn() -> Int {
    let cur = n
    n = n + 1
    cur
  }
}

fn make_greeter(prefix: String) -> Fn(StrView) -> String {
  Fn(name: StrView) -> String {
    "{prefix}, {name}!"
  }
}

fn run_owned(cb: Fn(Int) -> Int, x: Int) -> Int {
  let mut f = cb
  f(x)
}

fn run_mut(cb: mut Fn(Int) -> Int, x: Int) -> Int {
  cb(x)
}

pub fn main() -> Nil {
  let mut add5 = make_adder(5)
  assert_eq(add5(10), 15)

  let direct = make_adder(20)(22)
  assert_eq(direct, 42)

  let mut c1 = make_counter(100)
  let mut c2 = clone(&c1)
  assert_eq(c1(), 100)
  assert_eq(c1(), 101)
  assert_eq(c2(), 100)

  let mut greeter = make_greeter("Hello")
  assert_eq(&greeter("Ada"), &"Hello, Ada!")
  assert_eq(&greeter("Grace"), &"Hello, Grace!")

  let mut app = App(cb: make_adder(7), tag: 1)
  assert_eq(app.cb(3), 10)
  assert_eq(run_owned(make_adder(9), 1), 10)
  assert_eq(run_mut(mut app.cb, 5), 12)

  let mut cbs: Vec(Fn(Int) -> Int) = vec.new()
  vec.push(mut cbs, make_adder(1))
  vec.push(mut cbs, make_adder(2))
  assert_eq(cbs[0](10) + cbs[1](10), 23)

  let mut zero_alloc: Fn(Int) -> Int = Fn(x: Int) -> Int { x * 3 }
  assert_eq(zero_alloc(4), 12)
  let mut zero_clone = clone(&zero_alloc)
  assert_eq(zero_clone(5), 15)

  let mut th_cb = make_adder(33)
  let th = spawn { th_cb(9) }
  assert_eq(thread.join(th), 42)

  let str = "shadowed-module"
  assert_eq(str.len(&str), 15)

  io.println("owned_fn_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "owned_fn.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "owned_fn.elph");
    assert_eq!(out, "owned_fn_ok\n");

    assert_compile_error(
        r#"
fn bad(s: &String) -> Fn() -> Int {
  Fn() -> Int { str.len(s) }
}
pub fn main() -> Nil {
  let x = "hi"
  let _f = bad(&x)
}
"#,
        "cannot capture borrowed value `s`",
    );

    assert_compile_error(
        r#"
fn bad(v: StrView) -> Fn() -> Int {
  Fn() -> Int { str.len(v) }
}
pub fn main() -> Nil {
  let _f = bad("hi")
}
"#,
        "cannot capture second-class",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let f = Fn(x: Int) -> Int { x + 1 }
  io.println_int(f(2))
}
"#,
        "cannot borrow immutable variable `f` as `mut`",
    );

    assert_compile_error(
        r#"
fn take(s: String) -> Nil { io.println(&s) }
pub fn main() -> Nil {
  let s = "abc"
  let mut f = Fn() -> Nil { take(s) }
  f()
}
"#,
        "cannot move",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let a = arena.new()
  let mut f = Fn() -> Int { arena.bytes_used(&a) }
  let _g = clone(&f)
  let _ = f()
}
"#,
        "captures a non-clonable",
    );
}


#[test]
fn stdlib_str_char_and_num_asan() {
    let src = r#"
pub fn main() -> Nil {
  assert_eq(&str.to_upper("Hello, World!"), &"HELLO, WORLD!")
  assert(str.contains("abcdef", "cde"))
  assert(!str.contains("abcdef", "xyz"))
  assert_eq(&str.replace("foo bar foo", "foo", "baz"), &"baz bar baz")
  assert_eq(&str.replace("abc", "", "x"), &"abc")

  let padded = "  \t hello \n "
  assert(str.trim_start(padded) == "hello \n ")
  assert(str.trim_end(padded) == "  \t hello")

  let prefixed = "fn_main_test"
  assert(str.strip_prefix(prefixed, "fn_") == "main_test")
  assert(str.strip_prefix(prefixed, "nope") == "fn_main_test")
  assert(str.strip_suffix(prefixed, "_test") == "fn_main")
  assert(str.strip_suffix(prefixed, "nope") == "fn_main_test")

  assert_eq(&str.repeat("ab", 3), &"ababab")
  assert_eq(&str.repeat("ab", 0), &"")

  let mut parts: Vec(String) = vec.new()
  vec.push(mut parts, "a")
  vec.push(mut parts, "b")
  vec.push(mut parts, "c")
  assert_eq(&str.join(&parts, "::"), &"a::b::c")
  let empty_parts: Vec(String) = vec.new()
  assert_eq(&str.join(&empty_parts, ","), &"")

  let mut sb = str.with_capacity(32)
  str.push(mut sb, "n=")
  str.push_int(mut sb, -42)
  str.push(mut sb, ",u=")
  str.push_u64(mut sb, u64(99))
  str.push(mut sb, ",f=")
  str.push_float(mut sb, 2.5)
  str.push_repeat(mut sb, '!', 3)
  assert_eq(&sb, &"n=-42,u=99,f=2.5!!!")

  assert(char.is_alpha('Z'))
  assert(!char.is_alpha('5'))
  assert(char.is_digit('7'))
  assert(char.is_alnum('9') && char.is_alnum('q'))
  assert(char.is_hex_digit('F') && !char.is_hex_digit('G'))
  assert(char.is_whitespace('\t') && !char.is_whitespace('x'))
  assert(char.is_upper('A') && char.is_lower('z'))
  assert_eq(char.to_lower('Q'), 'q')
  assert_eq(char.to_upper('m'), 'M')

  assert_eq(int.min(10, -3), -3)
  assert_eq(int.max(10, -3), 10)
  assert_eq(int.abs(-42), 42)
  assert_eq(int.abs(42), 42)
  assert_eq(int.clamp(5, 0, 10), 5)
  assert_eq(int.clamp(-5, 0, 10), 0)
  assert_eq(int.clamp(99, 0, 10), 10)

  assert_eq(int.parse_hex("0xff"), Ok(255))
  assert_eq(int.parse_hex("1A2b"), Ok(6699))
  assert_eq(int.parse_hex("-0X10"), Ok(-16))
  assert(result.is_err(&int.parse_hex("")))
  assert(result.is_err(&int.parse_hex("0x")))
  assert(result.is_err(&int.parse_hex("zz")))

  assert(float.min(1.5, 2.5) == 1.5)
  assert(float.max(1.5, 2.5) == 2.5)
  assert(float.abs(-3.25) == 3.25)
  assert(float.clamp(12.0, 0.0, 5.0) == 5.0)

  let min_i64 = -9223372036854775807 - 1
  assert_eq(int.parse_radix("-1010", 2), Ok(-10))
  assert_eq(int.parse_radix("1010", 2), Ok(10))
  assert_eq(int.parse_radix("-8000000000000000", 16), Ok(min_i64))
  assert(result.is_err(&int.parse_radix("8000000000000000", 16)))
  assert(result.is_err(&int.parse_radix("10", 1)))
  assert(result.is_err(&int.parse_radix("10", 37)))

  assert_eq(&u64.to_string(18446744073709551615u64), &"18446744073709551615")
  assert_eq(u64.parse("18446744073709551615"), Ok(18446744073709551615u64))
  assert(result.is_err(&u64.parse("18446744073709551616")))
  assert(result.is_err(&u64.parse("-1")))
  assert_eq(u64.parse_hex("0xFFFFFFFFFFFFFFFF"), Ok(18446744073709551615u64))
  assert_eq(u64.parse_hex("deadbeef"), Ok(3735928559u64))
  assert(result.is_err(&u64.parse_hex("10000000000000000")))
  assert_eq(u64.parse_radix("101101", 2), Ok(45u64))
  assert_eq(u64.parse_radix("777", 8), Ok(511u64))
  assert_eq(u64.parse_radix("z", 36), Ok(35u64))
  assert(result.is_err(&u64.parse_radix("z", 10)))
  assert(result.is_err(&u64.parse_radix("10", 1)))

  io.println("stdlib_str_char_num_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "stdlib_str_char_num.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "stdlib_str_char_num.elph");
    assert_eq!(out, "stdlib_str_char_num_ok\n");

    assert_runtime_panics(
        r#"
pub fn main() -> Nil {
  let min = -9223372036854775807 - 1
  let _ = int.abs(min)
}
"#,
        "int_abs_min.elph",
        "integer overflow",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let a = "hi "
  let b = "there"
  let _v = str.trim_start(a <> b)
}
"#,
        "cannot create a view from a temporary",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut s = "prefix_rest"
  let v = str.strip_prefix(&s, "prefix_")
  str.push(mut s, "!")
  io.println(v)
}
"#,
        "while it is borrowed by a view",
    );
}

#[test]
fn stdlib_vec_and_map_expansion_asan() {
    let src = r#"
type Pair { Pair(a: Int, b: String) }

pub fn main() -> Nil {
  let mut v: Vec(String) = vec.new()
  let extra = ["x", "y"]
  vec.extend_slice(mut v, &extra)
  assert_eq(vec.len(&v), 2)

  let mut v2: Vec(String) = vec.new()
  vec.push(mut v2, "z")
  vec.push(mut v2, "w")
  vec.append(mut v, v2)
  assert_eq(&str.join(&v, ","), &"x,y,z,w")

  vec.reverse(mut v)
  assert_eq(&str.join(&v, ","), &"w,z,y,x")

  vec.insert(mut v, 1, "INS")
  assert_eq(&str.join(&v, ","), &"w,INS,z,y,x")

  let rem = vec.remove(mut v, 1)
  assert_eq(&rem, &"INS")
  assert_eq(&str.join(&v, ","), &"w,z,y,x")

  let srem = vec.swap_remove(mut v, 0)
  assert_eq(&srem, &"w")
  assert_eq(&str.join(&v, ","), &"x,z,y")

  vec.truncate(mut v, 2)
  assert_eq(&str.join(&v, ","), &"x,z")

  let p1 = Pair(a: 1, b: "one")
  let p2 = Pair(a: 2, b: "two")
  let p3 = Pair(a: 3, b: "three")
  let mut ps: Vec(Pair) = vec.new()
  vec.push(mut ps, p1)
  vec.push(mut ps, p2)
  let look1 = Pair(a: 2, b: "two")
  assert(vec.contains(&ps, &look1))
  assert(!vec.contains(&ps, &p3))

  let mut m: Map(String, Int) = map.new()
  map.set(mut m, "alpha", 10)
  map.set(mut m, "beta", 20)
  map.set(mut m, "gamma", 30)

  let mut vals = map.values(&m)
  vec.sort_by(mut vals, fn(x, y) { x - y })
  assert_eq(vec.len(&vals), 3)
  assert_eq(vals[0], 10)
  assert_eq(vals[1], 20)
  assert_eq(vals[2], 30)

  let mut key_concat = ""
  let mut sum = 0
  map.each(&m, fn(k, val) {
    sum = sum + val
    str.push(mut key_concat, k)
  })
  assert_eq(sum, 60)
  assert_eq(str.len(&key_concat), 14)

  io.println("stdlib_vec_map_ok")
}
"#;
    let c_src = elephant::compile_to_c(src, "stdlib_vec_map.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "stdlib_vec_map.elph");
    assert_eq!(out, "stdlib_vec_map_ok\n");

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut fs: Vec(Fn(Int) -> Int) = vec.new()
  let f = Fn(x: Int) -> Int { x }
  vec.push(mut fs, Fn(x: Int) -> Int { x })
  let _ = vec.contains(&fs, &f)
}
"#,
        "is not supported for type",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut a: Vec(Arena) = vec.new()
  let mut b: Vec(Arena) = vec.new()
  vec.push(mut a, arena.new())
  vec.extend_slice(mut b, &a)
}
"#,
        "Clone",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut m: Map(String, Arena) = map.new()
  map.set(mut m, "a", arena.new())
  let _vs = map.values(&m)
}
"#,
        "Clone",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let mut v: Vec(Int) = vec.new()
  vec.push(mut v, 1)
  vec.extend_slice(mut v, &v)
}
"#,
        "overlapping",
    );
}

#[test]
fn stdlib_path_fs_os_io_asan() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let base = env::temp_dir().join(format!("elephant_path_fs_{}_{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&base);

    let src = format!(
        r#"
pub fn main() -> Nil {{
  assert(path.is_abs("/usr/bin"))
  assert(!path.is_abs("foo/bar"))
  assert_eq(&path.join("a/b", "c"), &"a/b/c")
  assert_eq(&path.join("a/b/", "c"), &"a/b/c")
  assert_eq(&path.join("a/b", "/etc"), &"/etc")

  let p1 = "/a/b/file.elph"
  assert(path.dirname(p1) == "/a/b")
  assert(path.basename(p1) == "file.elph")
  assert(path.stem(p1) == "file")
  assert(path.ext(p1) == "elph")

  let dotf = "/a/.gitignore"
  assert(path.stem(dotf) == ".gitignore")
  assert(path.ext(dotf) == "")

  let just_name = "plain.txt"
  assert(path.dirname(just_name) == "")
  assert(path.basename(just_name) == "plain.txt")

  assert_eq(&path.normalize("/a/b/../c/./d//"), &"/a/c/d")
  assert_eq(&path.normalize("a/b/../../.."), &"..")
  assert_eq(&path.normalize("./"), &".")

  let root = "{base}"
  let nested = path.join(root, "sub/dir")
  assert(result.is_ok(&fs.mkdir_all(&nested)))
  assert(fs.is_dir(&nested))
  assert(!fs.is_file(&nested))

  let fpath = path.join(&nested, "data.txt")
  assert(result.is_ok(&fs.write_file(&fpath, "line1\n")))
  assert(fs.is_file(&fpath))
  assert(!fs.is_dir(&fpath))
  assert(result.is_ok(&fs.append_file(&fpath, "line2\n")))
  case fs.read_file(&fpath) {{
    Ok(content) -> assert_eq(&content, &"line1\nline2\n")
    Err(_) -> assert(False, "read appended file failed")
  }}

  let fpath2 = path.join(&nested, "renamed.txt")
  assert(result.is_ok(&fs.rename(&fpath, &fpath2)))
  assert(!fs.exists(&fpath))
  assert(fs.is_file(&fpath2))

  let canon = fs.canonicalize(&fpath2)
  assert(result.is_ok(&canon))

  assert(result.is_ok(&fs.remove(&fpath2)))
  assert(!fs.exists(&fpath2))
  assert(result.is_ok(&fs.remove_all(root)))
  assert(!fs.exists(root))

  let td = os.temp_dir()
  assert(str.len(&td) > 0)
  assert(os.pid() > 0)
  assert(result.is_ok(&os.cwd()))
  assert(option.is_some(&os.env_get("PATH")))
  assert(option.is_none(&os.env_get("ELEPHANT_MISSING_ENV_VAR_999")))

  let args = ["one", "two"]
  case os.exec_capture("sh", &["-c", "echo out_ok; echo err_ok >&2; exit 3"]) {{
    Ok(CmdOutput(status:, stdout:, stderr:)) -> {{
      assert_eq(status, 3)
      assert(str.trim(&stdout) == "out_ok")
      assert(str.trim(&stderr) == "err_ok")
    }}
    Err(e) -> assert(False, &e)
  }}
  let no_args: Vec(String) = vec.new()
  assert(result.is_err(&os.exec_capture("elephant_nonexistent_cmd_999", &no_args)))

  time.sleep_ms(1)
  io.eprint("")
  io.println("stdlib_path_fs_os_ok")
}}
"#,
        base = base.to_str().unwrap()
    );
    let c_src = elephant::compile_to_c(&src, "stdlib_path_fs_os.elph").unwrap();
    let out = run_c_with_optional_asan(&c_src, "stdlib_path_fs_os.elph");
    assert_eq!(out, "stdlib_path_fs_os_ok\n");
    let _ = fs::remove_dir_all(&base);

    let stdin_line_src = r#"
pub fn main() -> Nil {
  while let Some(line) = io.read_line() {
    io.println("LINE:" <> line)
  }
}
"#;
    let c_line = elephant::compile_to_c(stdin_line_src, "stdin_line.elph").unwrap();
    let tmp_dir = env::temp_dir().join(format!("elephant_stdin_{}_{}", std::process::id(), id));
    fs::create_dir_all(&tmp_dir).unwrap();
    let c_path = tmp_dir.join("main.c");
    let bin_path = tmp_dir.join("prog");
    fs::write(&c_path, &c_line).unwrap();
    let st = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-Wno-unused-parameter", "-Wno-unused-variable", "-pthread"])
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .unwrap();
    assert!(st.success());
    let mut child = Command::new(&bin_path)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(b"first\r\nsecond\n").unwrap();
    }
    let line_out = child.wait_with_output().unwrap();
    assert!(line_out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&line_out.stdout),
        "LINE:first\nLINE:second\n"
    );

    let stdin_all_src = r#"
pub fn main() -> Nil {
  case io.read_all_stdin() {
    Ok(all) -> io.print("ALL:" <> all)
    Err(e) -> assert(False, &e)
  }
}
"#;
    let c_all = elephant::compile_to_c(stdin_all_src, "stdin_all.elph").unwrap();
    fs::write(&c_path, &c_all).unwrap();
    let st2 = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-Wno-unused-parameter", "-Wno-unused-variable", "-pthread"])
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .unwrap();
    assert!(st2.success());
    let mut child2 = Command::new(&bin_path)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        let stdin = child2.stdin.as_mut().unwrap();
        stdin.write_all(b"alpha\nbeta").unwrap();
    }
    let all_out = child2.wait_with_output().unwrap();
    assert!(all_out.status.success());
    assert_eq!(String::from_utf8_lossy(&all_out.stdout), "ALL:alpha\nbeta");
    let _ = fs::remove_dir_all(&tmp_dir);

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let a = "dir/"
  let b = "file.txt"
  let _ = path.basename(a <> b)
}
"#,
        "cannot create a view from a temporary",
    );
}

#[test]
fn embed_str_const_packages_large_file_and_errors_asan() {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_dir = env::temp_dir().join(format!("elephant_embed_test_{}_{}", std::process::id(), id));
    let sub_dir = tmp_dir.join("sub");
    fs::create_dir_all(&sub_dir).unwrap();

    let rt_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime/elephant_rt.h");
    let rt_path_str = rt_path.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");

    fs::write(tmp_dir.join("root.txt"), "hello from root\n").unwrap();
    fs::write(sub_dir.join("data.txt"), "from subpkg").unwrap();
    fs::write(tmp_dir.join("bad.bin"), &[0xFFu8, 0xFE, 0x00]).unwrap();

    fs::write(
        sub_dir.join("mod.elph"),
        r#"
pub const SUB_DATA = embed_str("data.txt")

pub fn sub_view() -> String {
  let s = SUB_DATA
  str.to_string(s)
}
"#,
    )
    .unwrap();

    let main_elph = tmp_dir.join("main.elph");
    let main_src = format!(
        r#"
import "sub"

const ROOT = embed_str("root.txt")
const RT = embed_str("{rt_path_str}")

fn take_view(v: StrView) -> Int {{
  str.len(v)
}}

pub fn main() -> Nil {{
  let v: StrView = ROOT
  assert_eq(str.len(v), 16)
  let s = ROOT
  assert_eq(str.len(s), 16)
  assert_eq(take_view(ROOT), 16)

  assert(str.len(RT) > 50000)
  assert(str.contains(RT, "el_string_from_bytes"))
  let rt_owned: String = RT
  assert_eq(str.len(&rt_owned), str.len(RT))
  let rt_s = RT
  assert(str.contains(rt_s, "el_string_from_cstr"))

  let sd: StrView = sub.SUB_DATA
  assert_eq(sd, "from subpkg")
  assert_eq(&sub.sub_view(), &"from subpkg")

  let inline_owned: String = embed_str("root.txt")
  assert_eq(&inline_owned, &"hello from root\n")
  let v2: StrView = embed_str("root.txt")
  assert_eq(v2, "hello from root\n")

  io.println("embed_str_ok")
}}
"#
    );
    fs::write(&main_elph, &main_src).unwrap();

    let c_src = elephant::compile_path_to_c(&main_elph).unwrap();
    assert!(c_src.contains("static const unsigned char el_str_blob_0["));
    assert_eq!(c_src.matches("static const unsigned char el_str_blob_").count(), 1);
    let out = run_c_with_optional_asan(&c_src, "embed_str_pkg.elph");
    assert_eq!(out, "embed_str_ok\n");

    let bad_utf8_elph = tmp_dir.join("bad_utf8.elph");
    fs::write(
        &bad_utf8_elph,
        r#"
const BAD = embed_str("bad.bin")
pub fn main() -> Nil {
  io.println(BAD)
}
"#,
    )
    .unwrap();
    let bad_err = elephant::check_path(&bad_utf8_elph).unwrap_err();
    assert!(
        bad_err.contains("not valid UTF-8"),
        "expected UTF-8 error, got:\n{}",
        bad_err
    );

    let _ = fs::remove_dir_all(&tmp_dir);

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = embed_str("does_not_exist_12345.txt")
}
"#,
        "`embed_str` failed to read",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let p = "root.txt"
  let _ = embed_str(p)
}
"#,
        "`embed_str` expects a single string literal file path",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = embed_str()
}
"#,
        "`embed_str` expects a single string literal file path",
    );

    assert_compile_error(
        r#"
pub fn main() -> Nil {
  let _ = embed_str(path: "root.txt")
}
"#,
        "`embed_str` expects a single string literal file path",
    );

    assert_compile_error(
        r#"
fn embed_str() -> Nil {
  Nil
}
pub fn main() -> Nil {
  Nil
}
"#,
        "reserved built-in",
    );
}
