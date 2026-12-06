use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::ast::{BinaryOp, ParamMode, UnaryOp};
use crate::borrowcheck::*;
use crate::mono::*;
use crate::package::SourceUnit;
use crate::span::Span;
use crate::types::*;

const RUNTIME_H: &str = include_str!("../runtime/elephant_rt.h");

struct SourceUnitLines {
    filename: String,
    base_offset: usize,
    line_starts: Vec<usize>,
}

struct SourceLineMap {
    units: Vec<SourceUnitLines>,
}

impl SourceLineMap {
    fn new(raw_units: &[SourceUnit]) -> Self {
        let units = raw_units
            .iter()
            .map(|u| {
                let mut line_starts = vec![0];
                for (idx, b) in u.source.bytes().enumerate() {
                    if b == b'\n' {
                        line_starts.push(idx + 1);
                    }
                }
                SourceUnitLines {
                    filename: u.filename.clone(),
                    base_offset: u.base_offset,
                    line_starts,
                }
            })
            .collect();
        Self { units }
    }

    fn lookup(&self, offset: usize) -> Option<(&str, usize)> {
        let unit = self
            .units
            .iter()
            .rfind(|u| u.base_offset <= offset)?;
        let local = offset.saturating_sub(unit.base_offset);
        let line = unit.line_starts.partition_point(|&s| s <= local).max(1);
        Some((&unit.filename, line))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildMode {
    Checked,
    Release,
}

pub fn generate_c(prog: &MonoProgram) -> String {
    generate_c_with_options(prog, &[], BuildMode::Checked)
}

pub fn generate_c_with_sources(prog: &MonoProgram, units: &[SourceUnit]) -> String {
    generate_c_with_options(prog, units, BuildMode::Checked)
}

pub fn generate_c_with_options(
    prog: &MonoProgram,
    units: &[SourceUnit],
    mode: BuildMode,
) -> String {
    let mut g = Codegen {
        prog,
        out: String::new(),
        tmp_counter: 0,
        value_type_set: prog.value_types.iter().cloned().collect(),
        active_temps: Vec::new(),
        source_map: SourceLineMap::new(units),
        last_line: None,
        mode,
        proven_ranges: HashMap::new(),
        proven_len_bounds: HashMap::new(),
        str_blobs: Vec::new(),
        str_blob_map: HashMap::new(),
    };
    g.emit_program();
    g.out
}

struct Codegen<'a> {
    prog: &'a MonoProgram,
    out: String,
    tmp_counter: u32,
    value_type_set: HashSet<Type>,
    active_temps: Vec<(String, Type)>,
    source_map: SourceLineMap,
    last_line: Option<(String, usize)>,
    mode: BuildMode,
    proven_ranges: HashMap<VarId, (i128, i128)>,
    proven_len_bounds: HashMap<VarId, VarId>,
    str_blobs: Vec<String>,
    str_blob_map: HashMap<String, usize>,
}

impl<'a> Codegen<'a> {
    fn emit_line_directive(&mut self, span: Span, buf: &mut String) {
        let Some((file, line)) = self.source_map.lookup(span.start) else {
            return;
        };
        if let Some((last_file, last_line)) = &self.last_line {
            if last_file == file && *last_line == line {
                return;
            }
        }
        let file_owned = file.to_string();
        writeln!(buf, "#line {} {}", line, c_string_literal(&file_owned)).unwrap();
        self.last_line = Some((file_owned, line));
    }
    fn fresh_tmp(&mut self) -> String {
        let id = self.tmp_counter;
        self.tmp_counter += 1;
        format!("__t{}", id)
    }

    fn intern_str_blob(&mut self, s: &str) -> String {
        if let Some(&id) = self.str_blob_map.get(s) {
            return format!("el_str_blob_{}", id);
        }
        let id = self.str_blobs.len();
        let owned = s.to_string();
        self.str_blob_map.insert(owned.clone(), id);
        self.str_blobs.push(owned);
        format!("el_str_blob_{}", id)
    }

    fn emit_str_blobs(&self, out: &mut String) {
        for (id, content) in self.str_blobs.iter().enumerate() {
            let bytes = content.as_bytes();
            writeln!(
                out,
                "static const unsigned char el_str_blob_{}[{}] = {{",
                id,
                bytes.len() + 1
            )
            .unwrap();
            for chunk in bytes.chunks(24) {
                out.push_str("    ");
                for b in chunk {
                    write!(out, "{},", b).unwrap();
                }
                out.push('\n');
            }
            out.push_str("    0\n};\n");
        }
    }

    fn has_option(&self, inner: &Type) -> bool {
        self.value_type_set.contains(&Type::Adt {
            name: "Option".into(),
            args: vec![inner.clone()],
        })
    }

    fn has_result(&self, ok: &Type, err: &Type) -> bool {
        self.value_type_set.contains(&Type::Adt {
            name: "Result".into(),
            args: vec![ok.clone(), err.clone()],
        })
    }

    fn has_vec(&self, inner: &Type) -> bool {
        self.value_type_set.contains(&Type::Vec(Box::new(inner.clone())))
    }

    fn emit_program(&mut self) {
        self.out.push_str(RUNTIME_H);
        self.out.push('\n');

        for ty in &self.prog.value_types {
            let cname = c_type_name(ty);
            writeln!(self.out, "typedef struct {} {};", cname, cname).unwrap();
            if let Type::Chan(_) | Type::Mutex(_) = ty {
                writeln!(self.out, "typedef struct {}_Inner {}_Inner;", cname, cname).unwrap();
            }
            if let Type::Thread(_) = ty {
                writeln!(self.out, "typedef struct {}_State {}_State;", cname, cname).unwrap();
            }
        }
        for inner in &self.prog.box_types {
            let bname = format!("El_Box__{}", mangle_type(inner));
            let iname = c_type_name(inner);
            writeln!(self.out, "typedef {}* {};", iname, bname).unwrap();
        }
        self.out.push('\n');

        for ty in &self.prog.value_types {
            self.emit_type_def(ty);
        }
        for ty in &self.prog.value_types {
            match ty {
                Type::Chan(inner) => self.emit_chan_inner_def(inner, &c_type_name(ty)),
                Type::Mutex(inner) => self.emit_mutex_inner_def(inner, &c_type_name(ty)),
                Type::Thread(inner) => self.emit_thread_state_def(inner, &c_type_name(ty)),
                _ => {}
            }
        }
        for sp in &self.prog.spawns {
            self.emit_spawn_arg_def(sp);
        }
        for cl in &self.prog.closures {
            self.emit_closure_env_def(cl);
        }
        for oc in &self.prog.owned_closures {
            self.emit_owned_closure_env_def(oc);
        }
        self.out.push('\n');

        for ty in &self.prog.value_types {
            let cname = c_type_name(ty);
            writeln!(self.out, "static inline void {}_drop({}* p);", cname, cname).unwrap();
            writeln!(self.out, "static inline {} {}_clone(const {}* p);", cname, cname, cname).unwrap();
            if self.prog.env.is_eq_type(ty) {
                writeln!(
                    self.out,
                    "static inline bool {}_eq(const {}* a, const {}* b);",
                    cname, cname, cname
                )
                .unwrap();
            }
            if self.prog.env.is_hashable_type(ty) {
                writeln!(
                    self.out,
                    "static inline uint64_t {}_hash(const {}* p);",
                    cname, cname
                )
                .unwrap();
            }
            writeln!(
                self.out,
                "static inline void {}_debug_into(ElString* out, const {}* p);",
                cname, cname
            )
            .unwrap();
            writeln!(self.out, "static inline ElString {}_debug(const {}* p);", cname, cname)
                .unwrap();
            if let Type::Vec(inner) = ty {
                self.emit_vec_decls(inner, &cname);
            }
            if let Type::Slice(inner) = ty {
                self.emit_slice_decls(inner, &cname);
            }
            if let Type::Array(inner, len) = ty {
                self.emit_array_decls(inner, *len, &cname);
            }
            if let Type::Map(k, v) = ty {
                self.emit_map_decls(k, v, &cname);
            }
            if let Type::Pool(inner) = ty {
                self.emit_pool_decls(inner, &cname);
            }
            if let Type::ArenaRef(inner) = ty {
                self.emit_arena_ref_decls(inner, &cname);
            }
            if let Type::ArenaSlice(inner) = ty {
                self.emit_arena_slice_decls(inner, &cname);
            }
            if let Type::Chan(inner) = ty {
                self.emit_chan_decls(inner, &cname);
            }
            if let Type::Mutex(inner) = ty {
                self.emit_mutex_decls(inner, &cname);
            }
            if let Type::Thread(inner) = ty {
                self.emit_thread_decls(inner, &cname);
            }
        }
        for inner in &self.prog.box_types {
            let bname = format!("El_Box__{}", mangle_type(inner));
            let iname = c_type_name(inner);
            let box_ty = Type::Box(Box::new(inner.clone()));
            writeln!(self.out, "static inline void {}_drop({}* p);", bname, bname).unwrap();
            writeln!(self.out, "static inline {} {}_clone(const {}* p);", bname, bname, bname).unwrap();
            if self.prog.env.is_eq_type(&box_ty) {
                writeln!(
                    self.out,
                    "static inline bool {}_eq(const {}* a, const {}* b);",
                    bname, bname, bname
                )
                .unwrap();
            }
            if self.prog.env.is_hashable_type(&box_ty) {
                writeln!(
                    self.out,
                    "static inline uint64_t {}_hash(const {}* p);",
                    bname, bname
                )
                .unwrap();
            }
            writeln!(
                self.out,
                "static inline void {}_debug_into(ElString* out, const {}* p);",
                bname, bname
            )
            .unwrap();
            writeln!(self.out, "static inline ElString {}_debug(const {}* p);", bname, bname)
                .unwrap();
            writeln!(self.out, "static inline {} {}_new({} val);", bname, bname, iname).unwrap();
            writeln!(self.out, "static inline {} {}_unbox({} b);", iname, bname, bname).unwrap();
        }
        for f in &self.prog.functions {
            writeln!(self.out, "{};", self.fn_signature(f)).unwrap();
        }
        for sp in &self.prog.spawns {
            writeln!(self.out, "static void* {}_entry(void* raw);", sp.c_name).unwrap();
        }
        for cl in &self.prog.closures {
            writeln!(self.out, "{};", self.closure_fn_signature(cl)).unwrap();
            if cl
                .captures
                .iter()
                .any(|c| c.capture_mode == ClosureCaptureMode::Move)
            {
                writeln!(
                    self.out,
                    "static inline void {}_drop_uncalled(void* __raw_env);",
                    cl.c_name
                )
                .unwrap();
            }
        }
        for oc in &self.prog.owned_closures {
            writeln!(self.out, "{};", self.owned_closure_fn_signature(oc)).unwrap();
            if !oc.captures.is_empty() {
                writeln!(
                    self.out,
                    "static void {}_drop_env(void* __raw_env);",
                    oc.c_name
                )
                .unwrap();
                if oc.clonable {
                    writeln!(
                        self.out,
                        "static void* {}_clone_env(const void* __raw_env);",
                        oc.c_name
                    )
                    .unwrap();
                }
            }
        }
        self.out.push('\n');

        for ty in &self.prog.value_types {
            self.emit_type_drop_and_clone(ty);
            if let Type::Vec(inner) = ty {
                self.emit_vec_impls(inner);
            }
            if let Type::Slice(inner) = ty {
                self.emit_slice_impls(inner, &c_type_name(ty));
            }
            if let Type::Array(inner, len) = ty {
                self.emit_array_impls(inner, *len, &c_type_name(ty));
            }
            if let Type::Map(k, v) = ty {
                self.emit_map_impls(k, v);
            }
            if let Type::Pool(inner) = ty {
                self.emit_pool_impls(inner);
            }
            if let Type::ArenaRef(inner) = ty {
                self.emit_arena_ref_impls(inner);
            }
            if let Type::ArenaSlice(inner) = ty {
                self.emit_arena_slice_impls(inner);
            }
            if let Type::Chan(inner) = ty {
                self.emit_chan_impls(inner);
            }
            if let Type::Mutex(inner) = ty {
                self.emit_mutex_impls(inner);
            }
            if let Type::Thread(inner) = ty {
                self.emit_thread_impls(inner);
            }
        }
        for inner in &self.prog.box_types {
            self.emit_box_impls(inner);
        }
        for ty in &self.prog.value_types {
            if self.prog.env.is_eq_type(ty) {
                self.emit_type_eq(ty);
            }
            if self.prog.env.is_hashable_type(ty) {
                self.emit_type_hash(ty);
            }
        }
        for inner in &self.prog.box_types {
            let box_ty = Type::Box(Box::new(inner.clone()));
            if self.prog.env.is_eq_type(&box_ty) {
                self.emit_box_eq(inner);
            }
            if self.prog.env.is_hashable_type(&box_ty) {
                self.emit_box_hash(inner);
            }
        }
        for ty in &self.prog.value_types {
            self.emit_type_debug(ty);
        }
        for inner in &self.prog.box_types {
            self.emit_box_debug(inner);
        }
        self.emit_stdlib_wrappers();
        for cl in &self.prog.closures {
            self.emit_closure_drop_uncalled(cl);
        }

        let mut header_out = std::mem::take(&mut self.out);

        for sp in &self.prog.spawns {
            self.emit_spawn_fn(sp);
        }
        for cl in &self.prog.closures {
            self.emit_closure_fn(cl);
        }
        for oc in &self.prog.owned_closures {
            self.emit_owned_closure_drop_env(oc);
            self.emit_owned_closure_clone_env(oc);
            self.emit_owned_closure_fn(oc);
        }
        for f in &self.prog.functions {
            self.emit_fn(f);
        }

        if !self.str_blobs.is_empty() {
            self.emit_str_blobs(&mut header_out);
            header_out.push('\n');
        }
        header_out.push_str(&self.out);
        self.out = header_out;

        if self.prog.test_mode {
            self.emit_test_main();
        } else {
            self.out.push_str(
                "int main(int argc, char** argv) {\n    el_argc = argc;\n    el_argv = argv;\n    el_fn_main();\n    return 0;\n}\n",
            );
        }
    }

    fn emit_test_main(&mut self) {
        if self.prog.tests.is_empty() {
            self.out.push_str(
                "int main(int argc, char** argv) {\n    el_argc = argc;\n    el_argv = argv;\n    const char* filter = NULL;\n    for (int i = 1; i + 1 < argc; i++) {\n        if (strcmp(argv[i], \"--filter\") == 0) {\n            filter = argv[i + 1];\n            i++;\n        }\n    }\n    (void)filter;\n    printf(\"running 0 tests\\n\\nTest result: 0 passed, 0 failed\\n\");\n    return 0;\n}\n",
            );
            return;
        }
        self.out.push_str("typedef struct {\n    const char* name;\n    ElNil (*run)(void);\n} ElTestEntry;\n\n");
        self.out.push_str("int main(int argc, char** argv) {\n    el_argc = argc;\n    el_argv = argv;\n    const char* filter = NULL;\n    for (int i = 1; i + 1 < argc; i++) {\n        if (strcmp(argv[i], \"--filter\") == 0) {\n            filter = argv[i + 1];\n            i++;\n        }\n    }\n    ElTestEntry tests[] = {\n");
        for t in &self.prog.tests {
            writeln!(self.out, "        {{ {}, {} }},", c_string_literal(&t.name), t.c_name).unwrap();
        }
        self.out.push_str(
            "    };\n    size_t total = sizeof(tests) / sizeof(tests[0]);\n    size_t matched = 0;\n    for (size_t i = 0; i < total; i++) {\n        if (!filter || strstr(tests[i].name, filter) != NULL) matched++;\n    }\n    size_t filtered = total - matched;\n    printf(\"running %zu test%s\\n\", matched, matched == 1 ? \"\" : \"s\");\n    size_t passed = 0;\n    size_t failed = 0;\n    for (size_t i = 0; i < total; i++) {\n        if (filter && strstr(tests[i].name, filter) == NULL) continue;\n        fflush(stdout);\n        fflush(stderr);\n        pid_t pid = fork();\n        if (pid < 0) {\n            fprintf(stderr, \"failed to fork for test %s: %s\\n\", tests[i].name, strerror(errno));\n            failed++;\n            continue;\n        }\n        if (pid == 0) {\n            (void)tests[i].run();\n            exit(0);\n        }\n        int status = 0;\n        if (waitpid(pid, &status, 0) < 0) {\n            printf(\"  FAIL  %s (waitpid error)\\n\", tests[i].name);\n            failed++;\n        } else if (WIFEXITED(status) && WEXITSTATUS(status) == 0) {\n            printf(\"  PASS  %s\\n\", tests[i].name);\n            passed++;\n        } else if (WIFEXITED(status)) {\n            printf(\"  FAIL  %s (exit %d)\\n\", tests[i].name, WEXITSTATUS(status));\n            failed++;\n        } else if (WIFSIGNALED(status)) {\n            printf(\"  FAIL  %s (signal %d)\\n\", tests[i].name, WTERMSIG(status));\n            failed++;\n        } else {\n            printf(\"  FAIL  %s\\n\", tests[i].name);\n            failed++;\n        }\n    }\n    if (filtered > 0) {\n        printf(\"\\nTest result: %zu passed, %zu failed, %zu filtered\\n\", passed, failed, filtered);\n    } else {\n        printf(\"\\nTest result: %zu passed, %zu failed\\n\", passed, failed);\n    }\n    return failed == 0 ? 0 : 1;\n}\n",
        );
    }

    fn emit_type_def(&mut self, ty: &Type) {
        let cname = c_type_name(ty);
        match ty {
            Type::Vec(inner) => {
                let c_inner = c_type_name(inner);
                writeln!(
                    self.out,
                    "struct {} {{ {}* data; size_t len; size_t cap; }};",
                    cname, c_inner
                )
                .unwrap();
            }
            Type::Slice(inner) => {
                let c_inner = c_type_name(inner);
                writeln!(
                    self.out,
                    "struct {} {{ const {}* data; int64_t len; }};",
                    cname, c_inner
                )
                .unwrap();
            }
            Type::Array(inner, len) => {
                let c_inner = c_type_name(inner);
                writeln!(
                    self.out,
                    "struct {} {{ {} data[{}]; }};",
                    cname, c_inner, len
                )
                .unwrap();
            }
            Type::Map(k, v) => {
                let ck = c_type_name(k);
                let cv = c_type_name(v);
                writeln!(
                    self.out,
                    "struct {} {{ uint8_t* states; {}* keys; {}* vals; size_t len; size_t filled; size_t cap; }};",
                    cname, ck, cv
                )
                .unwrap();
            }
            Type::Pool(inner) => {
                let c_inner = c_type_name(inner);
                writeln!(
                    self.out,
                    "struct {} {{ {}* data; uint32_t* generations; uint8_t* occupied; uint32_t* free_list; size_t slot_len; size_t slot_cap; size_t free_len; size_t free_cap; size_t live_len; }};",
                    cname, c_inner
                )
                .unwrap();
            }
            Type::Handle(_) => {
                writeln!(
                    self.out,
                    "struct {} {{ uint32_t idx; uint32_t gen; }};",
                    cname
                )
                .unwrap();
            }
            Type::ArenaRef(inner) => {
                let c_inner = c_type_name(inner);
                writeln!(
                    self.out,
                    "struct {} {{ {}* ptr; uint64_t arena_id; uint64_t gen; uint32_t depth; uint32_t seq; }};",
                    cname, c_inner
                )
                .unwrap();
            }
            Type::ArenaSlice(inner) => {
                let c_inner = c_type_name(inner);
                writeln!(
                    self.out,
                    "struct {} {{ {}* ptr; int64_t len; uint64_t arena_id; uint64_t gen; uint32_t depth; uint32_t seq; }};",
                    cname, c_inner
                )
                .unwrap();
            }
            Type::Chan(_) | Type::Mutex(_) => {
                writeln!(self.out, "struct {} {{ {}_Inner* inner; }};", cname, cname).unwrap();
            }
            Type::Thread(_) => {
                writeln!(self.out, "struct {} {{ {}_State* state; }};", cname, cname).unwrap();
            }
            Type::Fn { params, ret } => {
                let mut plist = vec!["void*".to_string()];
                for (m, t) in params {
                    let cty = c_type_name(t);
                    plist.push(match m {
                        ParamMode::Owned => cty,
                        ParamMode::Ref => format!("const {}*", cty),
                        ParamMode::Mut => format!("{}*", cty),
                    });
                }
                writeln!(
                    self.out,
                    "struct {} {{ void* env; {} (*call)({}); }};",
                    cname,
                    c_type_name(ret),
                    plist.join(", ")
                )
                .unwrap();
            }
            Type::OwnedFn { params, ret } => {
                let mut plist = vec!["void*".to_string()];
                for (m, t) in params {
                    let cty = c_type_name(t);
                    plist.push(match m {
                        ParamMode::Owned => cty,
                        ParamMode::Ref => format!("const {}*", cty),
                        ParamMode::Mut => format!("{}*", cty),
                    });
                }
                writeln!(
                    self.out,
                    "struct {} {{ void* env; {} (*call)({}); void (*drop)(void*); void* (*clone_env)(const void*); }};",
                    cname,
                    c_type_name(ret),
                    plist.join(", ")
                )
                .unwrap();
            }
            Type::Adt { name, args } => {
                let sig = self.prog.env.types.get(name).unwrap();
                let sub = sig
                    .type_params
                    .iter()
                    .cloned()
                    .zip(args.iter().cloned())
                    .collect();

                if sig.variants.len() == 1 {
                    let v = &sig.variants[0];
                    if v.fields.is_empty() {
                        writeln!(self.out, "struct {} {{ uint8_t _unused; }};", cname).unwrap();
                    } else {
                        writeln!(self.out, "struct {} {{", cname).unwrap();
                        for (i, f) in v.fields.iter().enumerate() {
                            let cf = f.substitute(&sub);
                            writeln!(self.out, "    {} f{};", c_type_name(&cf), i).unwrap();
                        }
                        writeln!(self.out, "}};").unwrap();
                    }
                } else {
                    let has_any_fields = sig.variants.iter().any(|v| !v.fields.is_empty());
                    if !has_any_fields {
                        writeln!(self.out, "struct {} {{ int tag; }};", cname).unwrap();
                    } else {
                        writeln!(self.out, "struct {} {{\n    int tag;\n    union {{", cname)
                            .unwrap();
                        for (vi, v) in sig.variants.iter().enumerate() {
                            if !v.fields.is_empty() {
                                writeln!(self.out, "        struct {{").unwrap();
                                for (fi, f) in v.fields.iter().enumerate() {
                                    let cf = f.substitute(&sub);
                                    writeln!(
                                        self.out,
                                        "            {} f{};",
                                        c_type_name(&cf),
                                        fi
                                    )
                                    .unwrap();
                                }
                                writeln!(self.out, "        }} v{};", vi).unwrap();
                            }
                        }
                        writeln!(self.out, "    }} data;\n}};").unwrap();
                    }
                }
            }
            _ => {}
        }
    }

    fn emit_closure_env_def(&mut self, cl: &crate::mono::MonoClosure) {
        if cl.captures.is_empty() {
            return;
        }
        writeln!(self.out, "typedef struct {{").unwrap();
        for (i, cap) in cl.captures.iter().enumerate() {
            let cty = c_type_name(&cap.ty);
            match cap.capture_mode {
                ClosureCaptureMode::Ref => {
                    writeln!(self.out, "    const {}* cap_{};", cty, i).unwrap();
                }
                ClosureCaptureMode::Mut => {
                    writeln!(self.out, "    {}* cap_{};", cty, i).unwrap();
                }
                ClosureCaptureMode::Move => {
                    writeln!(self.out, "    {} cap_{};", cty, i).unwrap();
                }
            }
        }
        writeln!(self.out, "}} {}_env;", cl.c_name).unwrap();
    }

    fn emit_owned_closure_env_def(&mut self, oc: &crate::mono::MonoOwnedClosure) {
        if oc.captures.is_empty() {
            return;
        }
        writeln!(self.out, "typedef struct {{").unwrap();
        for (i, cap) in oc.captures.iter().enumerate() {
            writeln!(self.out, "    {} cap_{};", c_type_name(&cap.ty), i).unwrap();
        }
        writeln!(self.out, "}} {}_env;", oc.c_name).unwrap();
    }

    fn emit_chan_inner_def(&mut self, inner: &Type, cname: &str) {
        let c_inner = c_type_name(inner);
        writeln!(
            self.out,
            "struct {}_Inner {{\n    pthread_mutex_t mu;\n    pthread_cond_t not_empty;\n    pthread_cond_t not_full;\n    {}* buf;\n    size_t cap;\n    size_t head;\n    size_t tail;\n    size_t count;\n    bool closed;\n    bool unbounded;\n    size_t refcount;\n}};",
            cname, c_inner
        )
        .unwrap();
    }

    fn emit_mutex_inner_def(&mut self, inner: &Type, cname: &str) {
        let c_inner = c_type_name(inner);
        writeln!(
            self.out,
            "struct {}_Inner {{\n    pthread_mutex_t mu;\n    {} value;\n    size_t refcount;\n}};",
            cname, c_inner
        )
        .unwrap();
    }

    fn emit_thread_state_def(&mut self, inner: &Type, cname: &str) {
        let c_inner = c_type_name(inner);
        writeln!(
            self.out,
            "struct {}_State {{\n    pthread_t handle;\n    {} result;\n}};",
            cname, c_inner
        )
        .unwrap();
    }

    fn emit_spawn_arg_def(&mut self, sp: &crate::mono::MonoSpawn) {
        let thread_ty = Type::Thread(Box::new(sp.ret_type.clone()));
        let tname = c_type_name(&thread_ty);
        writeln!(self.out, "typedef struct {}_arg {{", sp.c_name).unwrap();
        writeln!(self.out, "    {}_State* state;", tname).unwrap();
        for (i, cap) in sp.captures.iter().enumerate() {
            let cty = c_type_name(&cap.ty);
            match cap.capture_mode {
                CaptureMode::Copy | CaptureMode::Move => {
                    writeln!(self.out, "    {} cap_{};", cty, i).unwrap();
                }
                CaptureMode::Ref => {
                    writeln!(self.out, "    const {}* cap_{};", cty, i).unwrap();
                }
            }
        }
        writeln!(self.out, "}} {}_arg;", sp.c_name).unwrap();
    }

    fn emit_chan_decls(&mut self, inner: &Type, cname: &str) {
        let c_inner = c_type_name(inner);
        writeln!(self.out, "static inline {} {}_new(int64_t cap);", cname, cname).unwrap();
        writeln!(self.out, "static inline {} {}_unbounded(void);", cname, cname).unwrap();
        writeln!(
            self.out,
            "static inline bool {}_send(const {}* c, {} val);",
            cname, cname, c_inner
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline ElNil {}_close(const {}* c);",
            cname, cname
        )
        .unwrap();
        if self.has_option(inner) {
            let opt_name = format!("El_Option__{}", mangle_type(inner));
            writeln!(
                self.out,
                "static inline {} {}_recv(const {}* c);",
                opt_name, cname, cname
            )
            .unwrap();
        }
    }

    fn emit_thread_decls(&mut self, inner: &Type, cname: &str) {
        let c_inner = c_type_name(inner);
        writeln!(self.out, "static inline {} {}_join({} t);", c_inner, cname, cname).unwrap();
    }

    fn emit_mutex_decls(&mut self, inner: &Type, cname: &str) {
        let c_inner = c_type_name(inner);
        writeln!(
            self.out,
            "static inline {} {}_new({} val);",
            cname, cname, c_inner
        )
        .unwrap();
        if self.prog.env.is_copy(inner) {
            writeln!(
                self.out,
                "static inline {} {}_get(const {}* m);",
                c_inner, cname, cname
            )
            .unwrap();
        }
        writeln!(
            self.out,
            "static inline {} {}_get_clone(const {}* m);",
            c_inner, cname, cname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline ElNil {}_set(const {}* m, {} val);",
            cname, cname, c_inner
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline {} {}_replace(const {}* m, {} val);",
            c_inner, cname, cname, c_inner
        )
        .unwrap();
    }

    fn emit_chan_impls(&mut self, inner: &Type) {
        let cty = Type::Chan(Box::new(inner.clone()));
        let cname = c_type_name(&cty);
        let c_inner = c_type_name(inner);
        let inner_copy = self.prog.env.is_copy(inner);

        writeln!(
            self.out,
            "static inline {} {}_new(int64_t cap) {{\n    size_t c = cap > 0 ? (size_t)cap : 1;\n    {}_Inner* inner = ({}_Inner*)malloc(sizeof({}_Inner));\n    if (!inner) el_panic(\"out of memory\");\n    pthread_mutex_init(&inner->mu, NULL);\n    pthread_cond_init(&inner->not_empty, NULL);\n    pthread_cond_init(&inner->not_full, NULL);\n    inner->buf = ({}*)malloc(sizeof({}) * c);\n    if (!inner->buf) el_panic(\"out of memory\");\n    inner->cap = c;\n    inner->head = 0;\n    inner->tail = 0;\n    inner->count = 0;\n    inner->closed = false;\n    inner->unbounded = false;\n    inner->refcount = 1;\n    return ({}){{ inner }};\n}}",
            cname, cname, cname, cname, cname, c_inner, c_inner, cname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline {} {}_unbounded(void) {{\n    size_t c = 64;\n    {}_Inner* inner = ({}_Inner*)malloc(sizeof({}_Inner));\n    if (!inner) el_panic(\"out of memory\");\n    pthread_mutex_init(&inner->mu, NULL);\n    pthread_cond_init(&inner->not_empty, NULL);\n    pthread_cond_init(&inner->not_full, NULL);\n    inner->buf = ({}*)malloc(sizeof({}) * c);\n    if (!inner->buf) el_panic(\"out of memory\");\n    inner->cap = c;\n    inner->head = 0;\n    inner->tail = 0;\n    inner->count = 0;\n    inner->closed = false;\n    inner->unbounded = true;\n    inner->refcount = 1;\n    return ({}){{ inner }};\n}}",
            cname, cname, cname, cname, cname, c_inner, c_inner, cname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline bool {}_send(const {}* c, {} val) {{\n    {}_Inner* inner = c->inner;\n    pthread_mutex_lock(&inner->mu);\n    while (!inner->unbounded && inner->count == inner->cap && !inner->closed) {{\n        pthread_cond_wait(&inner->not_full, &inner->mu);\n    }}\n    if (inner->closed) {{\n        pthread_mutex_unlock(&inner->mu);",
            cname, cname, c_inner, cname
        )
        .unwrap();
        if !inner_copy {
            writeln!(self.out, "        {};", self.c_drop_stmt(inner, "&val")).unwrap();
        }
        writeln!(
            self.out,
            "        return false;\n    }}\n    if (inner->unbounded && inner->count == inner->cap) {{\n        size_t new_cap = inner->cap * 2;\n        {}* nb = ({}*)malloc(sizeof({}) * new_cap);\n        if (!nb) el_panic(\"out of memory\");\n        for (size_t i = 0; i < inner->count; i++) {{\n            nb[i] = inner->buf[(inner->head + i) % inner->cap];\n        }}\n        free(inner->buf);\n        inner->buf = nb;\n        inner->cap = new_cap;\n        inner->head = 0;\n        inner->tail = inner->count;\n    }}\n    inner->buf[inner->tail] = val;\n    inner->tail = (inner->tail + 1) % inner->cap;\n    inner->count++;\n    pthread_cond_signal(&inner->not_empty);\n    pthread_mutex_unlock(&inner->mu);\n    return true;\n}}",
            c_inner, c_inner, c_inner
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline ElNil {}_close(const {}* c) {{\n    {}_Inner* inner = c->inner;\n    pthread_mutex_lock(&inner->mu);\n    inner->closed = true;\n    pthread_cond_broadcast(&inner->not_empty);\n    pthread_cond_broadcast(&inner->not_full);\n    pthread_mutex_unlock(&inner->mu);\n    return el_nil();\n}}",
            cname, cname, cname
        )
        .unwrap();

        if self.has_option(inner) {
            let opt_name = format!("El_Option__{}", mangle_type(inner));
            writeln!(
                self.out,
                "static inline {} {}_recv(const {}* c) {{\n    {}_Inner* inner = c->inner;\n    pthread_mutex_lock(&inner->mu);\n    while (inner->count == 0 && !inner->closed) {{\n        pthread_cond_wait(&inner->not_empty, &inner->mu);\n    }}\n    if (inner->count == 0 && inner->closed) {{\n        pthread_mutex_unlock(&inner->mu);\n        return ({}){{ .tag = 1 }};\n    }}\n    {} val = inner->buf[inner->head];\n    inner->head = (inner->head + 1) % inner->cap;\n    inner->count--;\n    pthread_cond_signal(&inner->not_full);\n    pthread_mutex_unlock(&inner->mu);\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = val }} }} }};\n}}",
                opt_name, cname, cname, cname, opt_name, c_inner, opt_name
            )
            .unwrap();
        }
    }

    fn emit_thread_impls(&mut self, inner: &Type) {
        let tty = Type::Thread(Box::new(inner.clone()));
        let tname = c_type_name(&tty);
        let c_inner = c_type_name(inner);
        writeln!(
            self.out,
            "static inline {} {}_join({} t) {{\n    {}_State* st = t.state;\n    if (!st) el_panic(\"thread already joined\");\n    pthread_join(st->handle, NULL);\n    {} res = st->result;\n    free(st);\n    return res;\n}}",
            c_inner, tname, tname, tname, c_inner
        )
        .unwrap();
    }

    fn emit_mutex_impls(&mut self, inner: &Type) {
        let mty = Type::Mutex(Box::new(inner.clone()));
        let cname = c_type_name(&mty);
        let c_inner = c_type_name(inner);
        let inner_copy = self.prog.env.is_copy(inner);

        writeln!(
            self.out,
            "static inline {} {}_new({} val) {{\n    {}_Inner* inner = ({}_Inner*)malloc(sizeof({}_Inner));\n    if (!inner) el_panic(\"out of memory\");\n    pthread_mutex_init(&inner->mu, NULL);\n    inner->value = val;\n    inner->refcount = 1;\n    return ({}){{ inner }};\n}}",
            cname, cname, c_inner, cname, cname, cname, cname
        )
        .unwrap();

        if inner_copy {
            writeln!(
                self.out,
                "static inline {} {}_get(const {}* m) {{\n    {}_Inner* inner = m->inner;\n    pthread_mutex_lock(&inner->mu);\n    {} out = inner->value;\n    pthread_mutex_unlock(&inner->mu);\n    return out;\n}}",
                c_inner, cname, cname, cname, c_inner
            )
            .unwrap();
        }

        writeln!(
            self.out,
            "static inline {} {}_get_clone(const {}* m) {{\n    {}_Inner* inner = m->inner;\n    pthread_mutex_lock(&inner->mu);\n    {} out = {};\n    pthread_mutex_unlock(&inner->mu);\n    return out;\n}}",
            c_inner,
            cname,
            cname,
            cname,
            c_inner,
            self.c_clone_expr(inner, "&inner->value")
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline ElNil {}_set(const {}* m, {} val) {{\n    {}_Inner* inner = m->inner;",
            cname, cname, c_inner, cname
        )
        .unwrap();
        if !inner_copy {
            writeln!(
                self.out,
                "    pthread_mutex_lock(&inner->mu);\n    {} old = inner->value;\n    inner->value = val;\n    pthread_mutex_unlock(&inner->mu);\n    {};\n    return el_nil();\n}}",
                c_inner,
                self.c_drop_stmt(inner, "&old")
            )
            .unwrap();
        } else {
            writeln!(
                self.out,
                "    pthread_mutex_lock(&inner->mu);\n    inner->value = val;\n    pthread_mutex_unlock(&inner->mu);\n    return el_nil();\n}}"
            )
            .unwrap();
        }

        writeln!(
            self.out,
            "static inline {} {}_replace(const {}* m, {} val) {{\n    {}_Inner* inner = m->inner;\n    pthread_mutex_lock(&inner->mu);\n    {} old = inner->value;\n    inner->value = val;\n    pthread_mutex_unlock(&inner->mu);\n    return old;\n}}",
            c_inner, cname, cname, c_inner, cname, c_inner
        )
        .unwrap();
    }

    fn emit_type_drop_and_clone(&mut self, ty: &Type) {
        let cname = c_type_name(ty);
        match ty {
            Type::Vec(inner) => {
                let inner_copy = self.prog.env.is_copy(inner);
                let c_inner = c_type_name(inner);
                writeln!(self.out, "static inline void {}_drop({}* p) {{", cname, cname).unwrap();
                writeln!(self.out, "    if (!p) return;").unwrap();
                if !inner_copy {
                    writeln!(self.out, "    for (size_t i = 0; i < p->len; i++) {{").unwrap();
                    writeln!(
                        self.out,
                        "        {};",
                        self.c_drop_stmt(inner, "&p->data[i]")
                    )
                    .unwrap();
                    writeln!(self.out, "    }}").unwrap();
                }
                writeln!(
                    self.out,
                    "    free(p->data);\n    p->data = NULL;\n    p->len = 0;\n    p->cap = 0;\n}}"
                )
                .unwrap();

                writeln!(
                    self.out,
                    "static inline {} {}_clone(const {}* p) {{",
                    cname, cname, cname
                )
                .unwrap();
                writeln!(self.out, "    {} out = {{ NULL, p->len, p->len }};", cname).unwrap();
                writeln!(self.out, "    if (p->len > 0) {{").unwrap();
                writeln!(
                    self.out,
                    "        out.data = ({}*)malloc(sizeof({}) * p->len);",
                    c_inner, c_inner
                )
                .unwrap();
                writeln!(self.out, "        if (!out.data) el_panic(\"out of memory\");").unwrap();
                writeln!(self.out, "        for (size_t i = 0; i < p->len; i++) {{").unwrap();
                writeln!(
                    self.out,
                    "            out.data[i] = {};",
                    self.c_clone_expr(inner, "&p->data[i]")
                )
                .unwrap();
                writeln!(self.out, "        }}").unwrap();
                writeln!(self.out, "    }}").unwrap();
                writeln!(self.out, "    return out;\n}}").unwrap();
            }
            Type::Array(inner, len) => {
                let inner_copy = self.prog.env.is_copy(inner);
                writeln!(self.out, "static inline void {}_drop({}* p) {{", cname, cname).unwrap();
                writeln!(self.out, "    (void)p;").unwrap();
                if !inner_copy {
                    writeln!(self.out, "    if (!p) return;").unwrap();
                    writeln!(self.out, "    for (size_t i = 0; i < {}; i++) {{", len).unwrap();
                    writeln!(
                        self.out,
                        "        {};",
                        self.c_drop_stmt(inner, "&p->data[i]")
                    )
                    .unwrap();
                    writeln!(self.out, "    }}").unwrap();
                }
                writeln!(self.out, "}}").unwrap();

                writeln!(
                    self.out,
                    "static inline {} {}_clone(const {}* p) {{",
                    cname, cname, cname
                )
                .unwrap();
                if inner_copy {
                    writeln!(self.out, "    return *p;\n}}").unwrap();
                } else {
                    writeln!(self.out, "    {} out;", cname).unwrap();
                    writeln!(self.out, "    for (size_t i = 0; i < {}; i++) {{", len).unwrap();
                    writeln!(
                        self.out,
                        "        out.data[i] = {};",
                        self.c_clone_expr(inner, "&p->data[i]")
                    )
                    .unwrap();
                    writeln!(self.out, "    }}").unwrap();
                    writeln!(self.out, "    return out;\n}}").unwrap();
                }
            }
            Type::Slice(_) | Type::Handle(_) | Type::ArenaRef(_) | Type::ArenaSlice(_) | Type::Fn { .. } => {
                writeln!(
                    self.out,
                    "static inline void {}_drop({}* p) {{\n    (void)p;\n}}",
                    cname, cname
                )
                .unwrap();
                writeln!(
                    self.out,
                    "static inline {} {}_clone(const {}* p) {{\n    return *p;\n}}",
                    cname, cname, cname
                )
                .unwrap();
            }
            Type::Pool(inner) => {
                let inner_copy = self.prog.env.is_copy(inner);
                let c_inner = c_type_name(inner);
                writeln!(self.out, "static inline void {}_drop({}* p) {{", cname, cname).unwrap();
                writeln!(self.out, "    if (!p) return;").unwrap();
                if !inner_copy {
                    writeln!(self.out, "    for (size_t i = 0; i < p->slot_len; i++) {{").unwrap();
                    writeln!(self.out, "        if (p->occupied[i]) {{").unwrap();
                    writeln!(
                        self.out,
                        "            {};",
                        self.c_drop_stmt(inner, "&p->data[i]")
                    )
                    .unwrap();
                    writeln!(self.out, "        }}").unwrap();
                    writeln!(self.out, "    }}").unwrap();
                }
                writeln!(
                    self.out,
                    "    free(p->data);\n    free(p->generations);\n    free(p->occupied);\n    free(p->free_list);\n    p->data = NULL;\n    p->generations = NULL;\n    p->occupied = NULL;\n    p->free_list = NULL;\n    p->slot_len = 0;\n    p->slot_cap = 0;\n    p->free_len = 0;\n    p->free_cap = 0;\n    p->live_len = 0;\n}}"
                )
                .unwrap();

                writeln!(
                    self.out,
                    "static inline {} {}_clone(const {}* p) {{",
                    cname, cname, cname
                )
                .unwrap();
                writeln!(
                    self.out,
                    "    {} out = {{ NULL, NULL, NULL, NULL, p->slot_len, p->slot_cap, p->free_len, p->free_cap, p->live_len }};",
                    cname
                )
                .unwrap();
                writeln!(self.out, "    if (p->slot_cap > 0) {{").unwrap();
                writeln!(
                    self.out,
                    "        out.data = ({}*)malloc(sizeof({}) * p->slot_cap);",
                    c_inner, c_inner
                )
                .unwrap();
                writeln!(
                    self.out,
                    "        out.generations = (uint32_t*)calloc(p->slot_cap, sizeof(uint32_t));"
                )
                .unwrap();
                writeln!(
                    self.out,
                    "        out.occupied = (uint8_t*)calloc(p->slot_cap, 1);"
                )
                .unwrap();
                writeln!(
                    self.out,
                    "        if (!out.data || !out.generations || !out.occupied) el_panic(\"out of memory\");"
                )
                .unwrap();
                writeln!(self.out, "        if (p->slot_len > 0) {{").unwrap();
                writeln!(
                    self.out,
                    "            memcpy(out.generations, p->generations, sizeof(uint32_t) * p->slot_len);"
                )
                .unwrap();
                writeln!(
                    self.out,
                    "            memcpy(out.occupied, p->occupied, p->slot_len);"
                )
                .unwrap();
                writeln!(self.out, "            for (size_t i = 0; i < p->slot_len; i++) {{").unwrap();
                writeln!(self.out, "                if (p->occupied[i]) {{").unwrap();
                writeln!(
                    self.out,
                    "                    out.data[i] = {};",
                    self.c_clone_expr(inner, "&p->data[i]")
                )
                .unwrap();
                writeln!(self.out, "                }}").unwrap();
                writeln!(self.out, "            }}").unwrap();
                writeln!(self.out, "        }}").unwrap();
                writeln!(self.out, "    }}").unwrap();
                writeln!(self.out, "    if (p->free_cap > 0) {{").unwrap();
                writeln!(
                    self.out,
                    "        out.free_list = (uint32_t*)malloc(sizeof(uint32_t) * p->free_cap);"
                )
                .unwrap();
                writeln!(
                    self.out,
                    "        if (!out.free_list) el_panic(\"out of memory\");"
                )
                .unwrap();
                writeln!(self.out, "        if (p->free_len > 0) {{").unwrap();
                writeln!(
                    self.out,
                    "            memcpy(out.free_list, p->free_list, sizeof(uint32_t) * p->free_len);"
                )
                .unwrap();
                writeln!(self.out, "        }}").unwrap();
                writeln!(self.out, "    }}").unwrap();
                writeln!(self.out, "    return out;\n}}").unwrap();
            }
            Type::Map(k, v) => {
                let ck = c_type_name(k);
                let cv = c_type_name(v);
                let key_copy = self.prog.env.is_copy(k);
                let val_copy = self.prog.env.is_copy(v);

                writeln!(self.out, "static inline void {}_drop({}* p) {{", cname, cname).unwrap();
                writeln!(self.out, "    if (!p) return;").unwrap();
                if !key_copy || !val_copy {
                    writeln!(self.out, "    for (size_t i = 0; i < p->cap; i++) {{").unwrap();
                    writeln!(self.out, "        if (p->states[i] == 1) {{").unwrap();
                    if !key_copy {
                        writeln!(self.out, "            {};", self.c_drop_stmt(k, "&p->keys[i]")).unwrap();
                    }
                    if !val_copy {
                        writeln!(self.out, "            {};", self.c_drop_stmt(v, "&p->vals[i]")).unwrap();
                    }
                    writeln!(self.out, "        }}").unwrap();
                    writeln!(self.out, "    }}").unwrap();
                }
                writeln!(
                    self.out,
                    "    free(p->states);\n    free(p->keys);\n    free(p->vals);\n    p->states = NULL;\n    p->keys = NULL;\n    p->vals = NULL;\n    p->len = 0;\n    p->filled = 0;\n    p->cap = 0;\n}}"
                )
                .unwrap();

                writeln!(
                    self.out,
                    "static inline {} {}_clone(const {}* p) {{",
                    cname, cname, cname
                )
                .unwrap();
                writeln!(
                    self.out,
                    "    {} out = {{ NULL, NULL, NULL, p->len, p->len, p->cap }};",
                    cname
                )
                .unwrap();
                writeln!(self.out, "    if (p->cap > 0) {{").unwrap();
                writeln!(self.out, "        out.states = (uint8_t*)calloc(p->cap, 1);").unwrap();
                writeln!(
                    self.out,
                    "        out.keys = ({}*)malloc(sizeof({}) * p->cap);",
                    ck, ck
                )
                .unwrap();
                writeln!(
                    self.out,
                    "        out.vals = ({}*)malloc(sizeof({}) * p->cap);",
                    cv, cv
                )
                .unwrap();
                writeln!(
                    self.out,
                    "        if (!out.states || !out.keys || !out.vals) el_panic(\"out of memory\");"
                )
                .unwrap();
                writeln!(self.out, "        for (size_t i = 0; i < p->cap; i++) {{").unwrap();
                writeln!(self.out, "            if (p->states[i] == 1) {{").unwrap();
                writeln!(self.out, "                out.states[i] = 1;").unwrap();
                writeln!(
                    self.out,
                    "                out.keys[i] = {};",
                    self.c_clone_expr(k, "&p->keys[i]")
                )
                .unwrap();
                writeln!(
                    self.out,
                    "                out.vals[i] = {};",
                    self.c_clone_expr(v, "&p->vals[i]")
                )
                .unwrap();
                writeln!(self.out, "            }}").unwrap();
                writeln!(self.out, "        }}").unwrap();
                writeln!(self.out, "    }}").unwrap();
                writeln!(self.out, "    return out;\n}}").unwrap();
            }
            Type::Chan(inner) => {
                let inner_copy = self.prog.env.is_copy(inner);
                writeln!(self.out, "static inline void {}_drop({}* p) {{", cname, cname).unwrap();
                writeln!(
                    self.out,
                    "    if (!p || !p->inner) return;\n    {}_Inner* inner = p->inner;\n    p->inner = NULL;\n    pthread_mutex_lock(&inner->mu);\n    inner->refcount--;\n    size_t rc = inner->refcount;\n    pthread_mutex_unlock(&inner->mu);\n    if (rc == 0) {{",
                    cname
                )
                .unwrap();
                if !inner_copy {
                    writeln!(self.out, "        for (size_t i = 0; i < inner->count; i++) {{").unwrap();
                    writeln!(self.out, "            size_t idx = (inner->head + i) % inner->cap;").unwrap();
                    writeln!(
                        self.out,
                        "            {};",
                        self.c_drop_stmt(inner, "&inner->buf[idx]")
                    )
                    .unwrap();
                    writeln!(self.out, "        }}").unwrap();
                }
                writeln!(
                    self.out,
                    "        free(inner->buf);\n        pthread_cond_destroy(&inner->not_empty);\n        pthread_cond_destroy(&inner->not_full);\n        pthread_mutex_destroy(&inner->mu);\n        free(inner);\n    }}\n}}"
                )
                .unwrap();

                writeln!(
                    self.out,
                    "static inline {} {}_clone(const {}* p) {{\n    {}_Inner* inner = p->inner;\n    if (inner) {{\n        pthread_mutex_lock(&inner->mu);\n        inner->refcount++;\n        pthread_mutex_unlock(&inner->mu);\n    }}\n    return ({}){{ inner }};\n}}",
                    cname, cname, cname, cname, cname
                )
                .unwrap();
            }
            Type::Mutex(inner) => {
                let inner_copy = self.prog.env.is_copy(inner);
                writeln!(self.out, "static inline void {}_drop({}* p) {{", cname, cname).unwrap();
                writeln!(
                    self.out,
                    "    if (!p || !p->inner) return;\n    {}_Inner* inner = p->inner;\n    p->inner = NULL;\n    pthread_mutex_lock(&inner->mu);\n    inner->refcount--;\n    size_t rc = inner->refcount;\n    pthread_mutex_unlock(&inner->mu);\n    if (rc == 0) {{",
                    cname
                )
                .unwrap();
                if !inner_copy {
                    writeln!(
                        self.out,
                        "        {};",
                        self.c_drop_stmt(inner, "&inner->value")
                    )
                    .unwrap();
                }
                writeln!(
                    self.out,
                    "        pthread_mutex_destroy(&inner->mu);\n        free(inner);\n    }}\n}}"
                )
                .unwrap();

                writeln!(
                    self.out,
                    "static inline {} {}_clone(const {}* p) {{\n    {}_Inner* inner = p->inner;\n    if (inner) {{\n        pthread_mutex_lock(&inner->mu);\n        inner->refcount++;\n        pthread_mutex_unlock(&inner->mu);\n    }}\n    return ({}){{ inner }};\n}}",
                    cname, cname, cname, cname, cname
                )
                .unwrap();
            }
            Type::Thread(inner) => {
                let inner_copy = self.prog.env.is_copy(inner);
                writeln!(self.out, "static inline void {}_drop({}* p) {{", cname, cname).unwrap();
                writeln!(
                    self.out,
                    "    if (!p || !p->state) return;\n    {}_State* st = p->state;\n    p->state = NULL;\n    pthread_join(st->handle, NULL);",
                    cname
                )
                .unwrap();
                if !inner_copy {
                    writeln!(
                        self.out,
                        "    {};",
                        self.c_drop_stmt(inner, "&st->result")
                    )
                    .unwrap();
                }
                writeln!(self.out, "    free(st);\n}}").unwrap();

                writeln!(
                    self.out,
                    "static inline {} {}_clone(const {}* p) {{\n    (void)p;\n    el_panic(\"cannot clone Thread\");\n    return ({}){{ NULL }};\n}}",
                    cname, cname, cname, cname
                )
                .unwrap();
            }
            Type::OwnedFn { .. } => {
                writeln!(
                    self.out,
                    "static inline void {}_drop({}* p) {{\n    if (p && p->env && p->drop) {{\n        p->drop(p->env);\n    }}\n    if (p) {{\n        p->env = NULL;\n    }}\n}}",
                    cname, cname
                )
                .unwrap();
                writeln!(
                    self.out,
                    "static inline {} {}_clone(const {}* p) {{\n    {} out = *p;\n    if (p->env) {{\n        if (!p->clone_env) el_panic(\"cannot clone closure capturing non-clonable value\");\n        out.env = p->clone_env(p->env);\n    }}\n    return out;\n}}",
                    cname, cname, cname, cname
                )
                .unwrap();
            }
            Type::Adt { name, args } => {
                let sig = self.prog.env.types.get(name).unwrap();
                let sub = sig
                    .type_params
                    .iter()
                    .cloned()
                    .zip(args.iter().cloned())
                    .collect();

                writeln!(self.out, "static inline void {}_drop({}* p) {{", cname, cname).unwrap();
                writeln!(self.out, "    if (!p) return;").unwrap();
                if sig.variants.len() == 1 {
                    for (fi, f) in sig.variants[0].fields.iter().enumerate() {
                        let cf = f.substitute(&sub);
                        if !self.prog.env.is_copy(&cf) {
                            writeln!(
                                self.out,
                                "    {};",
                                self.c_drop_stmt(&cf, &format!("&p->f{}", fi))
                            )
                            .unwrap();
                        }
                    }
                } else {
                    writeln!(self.out, "    switch (p->tag) {{").unwrap();
                    for (vi, v) in sig.variants.iter().enumerate() {
                        let any_move = v
                            .fields
                            .iter()
                            .any(|f| !self.prog.env.is_copy(&f.substitute(&sub)));
                        if any_move {
                            writeln!(self.out, "        case {}: {{", vi).unwrap();
                            for (fi, f) in v.fields.iter().enumerate() {
                                let cf = f.substitute(&sub);
                                if !self.prog.env.is_copy(&cf) {
                                    writeln!(
                                        self.out,
                                        "            {};",
                                        self.c_drop_stmt(
                                            &cf,
                                            &format!("&p->data.v{}.f{}", vi, fi)
                                        )
                                    )
                                    .unwrap();
                                }
                            }
                            writeln!(self.out, "            break;\n        }}").unwrap();
                        }
                    }
                    writeln!(self.out, "        default: break;\n    }}").unwrap();
                }
                writeln!(self.out, "}}").unwrap();

                writeln!(
                    self.out,
                    "static inline {} {}_clone(const {}* p) {{",
                    cname, cname, cname
                )
                .unwrap();
                if sig.variants.len() == 1 {
                    let v = &sig.variants[0];
                    if v.fields.is_empty() {
                        writeln!(self.out, "    return *p;\n}}").unwrap();
                    } else {
                        writeln!(self.out, "    {} out;", cname).unwrap();
                        for (fi, f) in v.fields.iter().enumerate() {
                            let cf = f.substitute(&sub);
                            writeln!(
                                self.out,
                                "    out.f{} = {};",
                                fi,
                                self.c_clone_expr(&cf, &format!("&p->f{}", fi))
                            )
                            .unwrap();
                        }
                        writeln!(self.out, "    return out;\n}}").unwrap();
                    }
                } else {
                    writeln!(self.out, "    {} out;\n    out.tag = p->tag;", cname).unwrap();
                    writeln!(self.out, "    switch (p->tag) {{").unwrap();
                    for (vi, v) in sig.variants.iter().enumerate() {
                        if !v.fields.is_empty() {
                            writeln!(self.out, "        case {}: {{", vi).unwrap();
                            for (fi, f) in v.fields.iter().enumerate() {
                                let cf = f.substitute(&sub);
                                writeln!(
                                    self.out,
                                    "            out.data.v{}.f{} = {};",
                                    vi,
                                    fi,
                                    self.c_clone_expr(
                                        &cf,
                                        &format!("&p->data.v{}.f{}", vi, fi)
                                    )
                                )
                                .unwrap();
                            }
                            writeln!(self.out, "            break;\n        }}").unwrap();
                        }
                    }
                    writeln!(self.out, "        default: break;\n    }}").unwrap();
                    writeln!(self.out, "    return out;\n}}").unwrap();
                }
            }
            _ => {}
        }
    }

    fn emit_vec_decls(&mut self, inner: &Type, vname: &str) {
        let c_inner = c_type_name(inner);
        writeln!(self.out, "static inline {} {}_new(void);", vname, vname).unwrap();
        writeln!(self.out, "static inline {} {}_with_capacity(int64_t cap);", vname, vname).unwrap();
        writeln!(self.out, "static inline ElNil {}_push({}* v, {} item);", vname, vname, c_inner)
            .unwrap();
        writeln!(self.out, "static inline {} {}_with({} v, {} item);", vname, vname, vname, c_inner)
            .unwrap();
        writeln!(self.out, "static inline int64_t {}_len(const {}* v);", vname, vname).unwrap();
        writeln!(self.out, "static inline ElNil {}_clear({}* v);", vname, vname).unwrap();
        writeln!(self.out, "static inline ElNil {}_reserve({}* v, int64_t additional);", vname, vname).unwrap();
        writeln!(self.out, "static inline int64_t {}_capacity(const {}* v);", vname, vname).unwrap();
        writeln!(self.out, "static inline bool {}_is_empty(const {}* v);", vname, vname).unwrap();
        writeln!(self.out, "static inline ElNil {}_append({}* v, {} other);", vname, vname, vname)
            .unwrap();
        writeln!(self.out, "static inline ElNil {}_reverse({}* v);", vname, vname).unwrap();
        writeln!(self.out, "static inline ElNil {}_truncate({}* v, int64_t new_len);", vname, vname)
            .unwrap();
        writeln!(self.out, "static inline {} {}_remove({}* v, int64_t idx);", c_inner, vname, vname)
            .unwrap();
        writeln!(
            self.out,
            "static inline {} {}_swap_remove({}* v, int64_t idx);",
            c_inner, vname, vname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline ElNil {}_insert({}* v, int64_t idx, {} item);",
            vname, vname, c_inner
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline ElNil {}_set({}* v, int64_t idx, {} item);",
            vname, vname, c_inner
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline {}* {}_ptr_mut({}* v, int64_t idx);",
            c_inner, vname, vname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const {}* v, int64_t idx);",
            c_inner, vname, vname
        )
        .unwrap();
        if self.has_option(inner) {
            let opt_name = format!("El_Option__{}", mangle_type(inner));
            writeln!(self.out, "static inline {} {}_pop({}* v);", opt_name, vname, vname).unwrap();
            writeln!(
                self.out,
                "static inline {} {}_get(const {}* v, int64_t idx);",
                opt_name, vname, vname
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline {} {}_get_clone(const {}* v, int64_t idx);",
                opt_name, vname, vname
            )
            .unwrap();
        }
        let cmp_ty = Type::Fn {
            params: vec![
                (ParamMode::Ref, inner.clone()),
                (ParamMode::Ref, inner.clone()),
            ],
            ret: Box::new(Type::Int),
        };
        if self.value_type_set.contains(&cmp_ty) {
            let cmp_cname = c_type_name(&cmp_ty);
            writeln!(
                self.out,
                "static inline ElNil {}_sort_by({}* v, {} cmp);",
                vname, vname, cmp_cname
            )
            .unwrap();
        }
    }

    fn emit_array_decls(&mut self, inner: &Type, _len: usize, cname: &str) {
        let c_inner = c_type_name(inner);
        writeln!(
            self.out,
            "static inline {}* {}_ptr_mut({}* a, int64_t idx);",
            c_inner, cname, cname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const {}* a, int64_t idx);",
            c_inner, cname, cname
        )
        .unwrap();
    }

    fn emit_array_impls(&mut self, inner: &Type, len: usize, cname: &str) {
        let c_inner = c_type_name(inner);
        writeln!(
            self.out,
            "static inline {}* {}_ptr_mut({}* a, int64_t idx) {{\n    if (idx < 0 || (size_t)idx >= {}) el_panic(\"array index out of bounds\");\n    return &a->data[idx];\n}}",
            c_inner, cname, cname, len
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const {}* a, int64_t idx) {{\n    if (idx < 0 || (size_t)idx >= {}) el_panic(\"array index out of bounds\");\n    return &a->data[idx];\n}}",
            c_inner, cname, cname, len
        )
        .unwrap();
    }

    fn emit_slice_decls(&mut self, inner: &Type, cname: &str) {
        let c_inner = c_type_name(inner);
        writeln!(
            self.out,
            "static inline {} {}_from_ptr(const {}* data, int64_t len, int64_t start, int64_t end);",
            cname, cname, c_inner
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const {}* s, int64_t idx);",
            c_inner, cname, cname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline int64_t {}_len({} s);",
            cname, cname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline bool {}_is_empty({} s);",
            cname, cname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline {} {}_sub({} s, int64_t start, int64_t end);",
            cname, cname, cname
        )
        .unwrap();
        if self.has_option(inner) {
            let opt_name = c_type_name(&Type::Adt {
                name: "Option".into(),
                args: vec![inner.clone()],
            });
            if self.prog.env.is_copy(inner) {
                writeln!(
                    self.out,
                    "static inline {} {}_get({} s, int64_t idx);",
                    opt_name, cname, cname
                )
                .unwrap();
            }
            writeln!(
                self.out,
                "static inline {} {}_get_clone({} s, int64_t idx);",
                opt_name, cname, cname
            )
            .unwrap();
        }
        let vty = Type::Vec(Box::new(inner.clone()));
        if self.prog.value_types.contains(&vty) {
            let vname = c_type_name(&vty);
            writeln!(
                self.out,
                "static inline {} {}_to_vec({} s);",
                vname, cname, cname
            )
            .unwrap();
        }
    }

    fn emit_slice_impls(&mut self, inner: &Type, cname: &str) {
        let c_inner = c_type_name(inner);
        writeln!(
            self.out,
            "static inline {} {}_from_ptr(const {}* data, int64_t len, int64_t start, int64_t end) {{\n    if (start < 0 || end < start || end > len) el_panic(\"slice range out of bounds\");\n    int64_t n = end - start;\n    {} out = {{ (data && n > 0) ? (data + start) : NULL, n }};\n    return out;\n}}",
            cname, cname, c_inner, cname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const {}* s, int64_t idx) {{\n    if (idx < 0 || idx >= s->len) el_panic(\"slice index out of bounds\");\n    return &s->data[idx];\n}}",
            c_inner, cname, cname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline int64_t {}_len({} s) {{\n    return s.len;\n}}",
            cname, cname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline bool {}_is_empty({} s) {{\n    return s.len == 0;\n}}",
            cname, cname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline {} {}_sub({} s, int64_t start, int64_t end) {{\n    return {}_from_ptr(s.data, s.len, start, end);\n}}",
            cname, cname, cname, cname
        )
        .unwrap();
        if self.has_option(inner) {
            let opt_name = c_type_name(&Type::Adt {
                name: "Option".into(),
                args: vec![inner.clone()],
            });
            if self.prog.env.is_copy(inner) {
                writeln!(
                    self.out,
                    "static inline {} {}_get({} s, int64_t idx) {{\n    if (idx < 0 || idx >= s.len) return ({}){{ .tag = 1 }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = s.data[idx] }} }} }};\n}}",
                    opt_name, cname, cname, opt_name, opt_name
                )
                .unwrap();
            }
            writeln!(
                self.out,
                "static inline {} {}_get_clone({} s, int64_t idx) {{\n    if (idx < 0 || idx >= s.len) return ({}){{ .tag = 1 }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};\n}}",
                opt_name,
                cname,
                cname,
                opt_name,
                opt_name,
                self.c_clone_expr(inner, "&s.data[idx]")
            )
            .unwrap();
        }
        let vty = Type::Vec(Box::new(inner.clone()));
        if self.prog.value_types.contains(&vty) {
            let vname = c_type_name(&vty);
            writeln!(
                self.out,
                "static inline {} {}_to_vec({} s) {{\n    size_t n = (size_t)s.len;\n    {}* buf = NULL;\n    if (n > 0) {{\n        buf = ({}*)malloc(sizeof({}) * n);\n        if (!buf) el_panic(\"out of memory\");\n        for (size_t i = 0; i < n; i++) buf[i] = {};\n    }}\n    {} out = {{ buf, n, n }};\n    return out;\n}}",
                vname,
                cname,
                cname,
                c_inner,
                c_inner,
                c_inner,
                self.c_clone_expr(inner, "&s.data[i]"),
                vname
            )
            .unwrap();
        }
    }

    fn emit_vec_impls(&mut self, inner: &Type) {
        let vtype = Type::Vec(Box::new(inner.clone()));
        let vname = c_type_name(&vtype);
        let c_inner = c_type_name(inner);
        let inner_copy = self.prog.env.is_copy(inner);

        writeln!(
            self.out,
            "static inline {} {}_new(void) {{\n    {} v = {{ NULL, 0, 0 }};\n    return v;\n}}",
            vname, vname, vname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline {} {}_with_capacity(int64_t cap) {{\n    if (cap <= 0) return {}_new();\n    {}* buf = ({}*)malloc(sizeof({}) * (size_t)cap);\n    if (!buf) el_panic(\"out of memory\");\n    {} v = {{ buf, 0, (size_t)cap }};\n    return v;\n}}",
            vname, vname, vname, c_inner, c_inner, c_inner, vname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline ElNil {}_push({}* v, {} item) {{\n    if (v->len == v->cap) {{\n        size_t new_cap = v->cap == 0 ? 4 : v->cap * 2;\n        {}* buf = ({}*)realloc(v->data, sizeof({}) * new_cap);\n        if (!buf) el_panic(\"out of memory\");\n        v->data = buf;\n        v->cap = new_cap;\n    }}\n    v->data[v->len++] = item;\n    return el_nil();\n}}",
            vname, vname, c_inner, c_inner, c_inner, c_inner
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline {} {}_with({} v, {} item) {{\n    {}_push(&v, item);\n    return v;\n}}",
            vname, vname, vname, c_inner, vname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline int64_t {}_len(const {}* v) {{\n    return (int64_t)v->len;\n}}",
            vname, vname
        )
        .unwrap();

        writeln!(self.out, "static inline ElNil {}_clear({}* v) {{", vname, vname).unwrap();
        if !inner_copy {
            writeln!(self.out, "    for (size_t i = 0; i < v->len; i++) {{").unwrap();
            writeln!(self.out, "        {};", self.c_drop_stmt(inner, "&v->data[i]")).unwrap();
            writeln!(self.out, "    }}").unwrap();
        }
        writeln!(self.out, "    v->len = 0;\n    return el_nil();\n}}").unwrap();

        writeln!(
            self.out,
            "static inline ElNil {}_reserve({}* v, int64_t additional) {{\n    if (additional <= 0) return el_nil();\n    size_t add = (size_t)additional;\n    if (add > SIZE_MAX - v->len) el_panic(\"out of memory\");\n    size_t needed = v->len + add;\n    if (needed > v->cap) {{\n        size_t new_cap = v->cap == 0 ? 4 : v->cap * 2;\n        while (new_cap < needed) {{\n            if (new_cap > SIZE_MAX / 2) {{ new_cap = needed; break; }}\n            new_cap *= 2;\n        }}\n        if (new_cap > SIZE_MAX / sizeof({})) el_panic(\"out of memory\");\n        {}* buf = ({}*)realloc(v->data, sizeof({}) * new_cap);\n        if (!buf) el_panic(\"out of memory\");\n        v->data = buf;\n        v->cap = new_cap;\n    }}\n    return el_nil();\n}}",
            vname, vname, c_inner, c_inner, c_inner, c_inner
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline int64_t {}_capacity(const {}* v) {{\n    return (int64_t)v->cap;\n}}",
            vname, vname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline bool {}_is_empty(const {}* v) {{\n    return v->len == 0;\n}}",
            vname, vname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline ElNil {}_append({}* v, {} other) {{\n    if (other.len > 0) {{\n        {}_reserve(v, (int64_t)other.len);\n        memcpy(v->data + v->len, other.data, other.len * sizeof({}));\n        v->len += other.len;\n    }}\n    free(other.data);\n    return el_nil();\n}}",
            vname, vname, vname, vname, c_inner
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline ElNil {}_reverse({}* v) {{\n    for (size_t i = 0; i < v->len / 2; i++) {{\n        size_t j = v->len - 1 - i;\n        {} tmp = v->data[i];\n        v->data[i] = v->data[j];\n        v->data[j] = tmp;\n    }}\n    return el_nil();\n}}",
            vname, vname, c_inner
        )
        .unwrap();

        writeln!(self.out, "static inline ElNil {}_truncate({}* v, int64_t new_len) {{", vname, vname)
            .unwrap();
        writeln!(self.out, "    if (new_len < 0) el_panic(\"vec.truncate length cannot be negative\");")
            .unwrap();
        writeln!(self.out, "    if ((size_t)new_len >= v->len) return el_nil();").unwrap();
        if !inner_copy {
            writeln!(self.out, "    for (size_t i = (size_t)new_len; i < v->len; i++) {{").unwrap();
            writeln!(self.out, "        {};", self.c_drop_stmt(inner, "&v->data[i]")).unwrap();
            writeln!(self.out, "    }}").unwrap();
        }
        writeln!(self.out, "    v->len = (size_t)new_len;\n    return el_nil();\n}}").unwrap();

        writeln!(
            self.out,
            "static inline {} {}_remove({}* v, int64_t idx) {{\n    if (idx < 0 || (size_t)idx >= v->len) el_panic(\"vec.remove index out of bounds\");\n    {} out = v->data[idx];\n    size_t tail = v->len - 1 - (size_t)idx;\n    if (tail > 0) memmove(&v->data[idx], &v->data[idx + 1], tail * sizeof({}));\n    v->len--;\n    return out;\n}}",
            c_inner, vname, vname, c_inner, c_inner
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline {} {}_swap_remove({}* v, int64_t idx) {{\n    if (idx < 0 || (size_t)idx >= v->len) el_panic(\"vec.swap_remove index out of bounds\");\n    {} out = v->data[idx];\n    v->len--;\n    if ((size_t)idx < v->len) v->data[idx] = v->data[v->len];\n    return out;\n}}",
            c_inner, vname, vname, c_inner
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline ElNil {}_insert({}* v, int64_t idx, {} item) {{\n    if (idx < 0 || (size_t)idx > v->len) el_panic(\"vec.insert index out of bounds\");\n    {}_reserve(v, 1);\n    size_t tail = v->len - (size_t)idx;\n    if (tail > 0) memmove(&v->data[idx + 1], &v->data[idx], tail * sizeof({}));\n    v->data[idx] = item;\n    v->len++;\n    return el_nil();\n}}",
            vname, vname, c_inner, vname, c_inner
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline ElNil {}_set({}* v, int64_t idx, {} item) {{",
            vname, vname, c_inner
        )
        .unwrap();
        writeln!(
            self.out,
            "    if (idx < 0 || (size_t)idx >= v->len) el_panic(\"vec.set index out of bounds\");"
        )
        .unwrap();
        if !inner_copy {
            writeln!(
                self.out,
                "    {};",
                self.c_drop_stmt(inner, "&v->data[idx]")
            )
            .unwrap();
        }
        writeln!(self.out, "    v->data[idx] = item;\n    return el_nil();\n}}").unwrap();

        writeln!(
            self.out,
            "static inline {}* {}_ptr_mut({}* v, int64_t idx) {{\n    if (idx < 0 || (size_t)idx >= v->len) el_panic(\"vec index out of bounds\");\n    return &v->data[idx];\n}}",
            c_inner, vname, vname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const {}* v, int64_t idx) {{\n    if (idx < 0 || (size_t)idx >= v->len) el_panic(\"vec index out of bounds\");\n    return &v->data[idx];\n}}",
            c_inner, vname, vname
        )
        .unwrap();
        if self.has_option(inner) {
            let opt_name = format!("El_Option__{}", mangle_type(inner));
            writeln!(
                self.out,
                "static inline {} {}_pop({}* v) {{\n    if (v->len == 0) return ({}){{ .tag = 1 }};\n    v->len--;\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = v->data[v->len] }} }} }};\n}}",
                opt_name, vname, vname, opt_name, opt_name
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline {} {}_get(const {}* v, int64_t idx) {{\n    if (idx < 0 || (size_t)idx >= v->len) return ({}){{ .tag = 1 }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = v->data[idx] }} }} }};\n}}",
                opt_name, vname, vname, opt_name, opt_name
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline {} {}_get_clone(const {}* v, int64_t idx) {{\n    if (idx < 0 || (size_t)idx >= v->len) return ({}){{ .tag = 1 }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};\n}}",
                opt_name,
                vname,
                vname,
                opt_name,
                opt_name,
                self.c_clone_expr(inner, "&v->data[idx]")
            )
            .unwrap();
        }
        let cmp_ty = Type::Fn {
            params: vec![
                (ParamMode::Ref, inner.clone()),
                (ParamMode::Ref, inner.clone()),
            ],
            ret: Box::new(Type::Int),
        };
        if self.value_type_set.contains(&cmp_ty) {
            let cmp_cname = c_type_name(&cmp_ty);
            writeln!(
                self.out,
                "static inline ElNil {}_sort_by({}* v, {} cmp) {{\n    size_t n = v->len;\n    if (n < 2) return el_nil();\n    size_t start = n / 2;\n    size_t end = n;\n    while (end > 1) {{\n        if (start > 0) {{\n            start--;\n        }} else {{\n            end--;\n            {} tmp = v->data[end];\n            v->data[end] = v->data[0];\n            v->data[0] = tmp;\n        }}\n        size_t root = start;\n        while (2 * root + 1 < end) {{\n            size_t child = 2 * root + 1;\n            if (child + 1 < end && cmp.call(cmp.env, &v->data[child], &v->data[child + 1]) < 0) {{\n                child++;\n            }}\n            if (cmp.call(cmp.env, &v->data[root], &v->data[child]) < 0) {{\n                {} tmp = v->data[root];\n                v->data[root] = v->data[child];\n                v->data[child] = tmp;\n                root = child;\n            }} else {{\n                break;\n            }}\n        }}\n    }}\n    return el_nil();\n}}",
                vname, vname, cmp_cname, c_inner, c_inner
            )
            .unwrap();
        }
    }

    fn emit_box_impls(&mut self, inner: &Type) {
        let bname = format!("El_Box__{}", mangle_type(inner));
        let iname = c_type_name(inner);
        let inner_copy = self.prog.env.is_copy(inner);

        writeln!(self.out, "static inline void {}_drop({}* p) {{", bname, bname).unwrap();
        writeln!(self.out, "    if (p && *p) {{").unwrap();
        if !inner_copy {
            writeln!(self.out, "        {};", self.c_drop_stmt(inner, "*p")).unwrap();
        }
        writeln!(self.out, "        free(*p);\n        *p = NULL;\n    }}\n}}").unwrap();

        writeln!(
            self.out,
            "static inline {} {}_clone(const {}* p) {{\n    {} copy = {};\n    return {}_new(copy);\n}}",
            bname,
            bname,
            bname,
            iname,
            self.c_clone_expr(inner, "*p"),
            bname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline {} {}_new({} val) {{\n    {}* ptr = ({}*)malloc(sizeof({}));\n    if (!ptr) el_panic(\"out of memory\");\n    *ptr = val;\n    return ptr;\n}}",
            bname, bname, iname, iname, iname, iname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline {} {}_unbox({} b) {{\n    {} val = *b;\n    free(b);\n    return val;\n}}",
            iname, bname, bname, iname
        )
        .unwrap();
    }

    fn c_hash_expr(&self, ty: &Type, ptr: &str) -> String {
        match ty {
            Type::Int => format!("el_int_hash(*({}))", ptr),
            Type::I8
            | Type::I16
            | Type::I32
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64 => format!("el_u64_hash((uint64_t)(*({})))", ptr),
            Type::Bool => format!("el_bool_hash(*({}))", ptr),
            Type::Nil | Type::Never => "0x9e3779b97f4a7c15ULL".into(),
            Type::String => format!("el_string_hash({})", ptr),
            Type::ArenaStr => format!("el_arena_str_hash({})", ptr),
            Type::ArenaMark => format!("el_arena_mark_hash({})", ptr),
            Type::Vec(_)
            | Type::Array(_, _)
            | Type::Box(_)
            | Type::Map(_, _)
            | Type::Pool(_)
            | Type::Handle(_)
            | Type::ArenaRef(_)
            | Type::ArenaSlice(_)
            | Type::Adt { .. } => {
                format!("{}_hash({})", c_type_name(ty), ptr)
            }
            _ => unreachable!("unhashable type in codegen: {}", ty.display()),
        }
    }

    fn c_eq_expr(&self, ty: &Type, a_ptr: &str, b_ptr: &str) -> String {
        match ty {
            Type::Int
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::Float
            | Type::F32
            | Type::Bool => format!("(*({}) == *({}))", a_ptr, b_ptr),
            Type::Nil | Type::Never => "true".into(),
            Type::String => format!("el_string_eq({}, {})", a_ptr, b_ptr),
            Type::StrView => format!("el_str_view_eq(*({}), *({}))", a_ptr, b_ptr),
            Type::ArenaStr => format!("el_arena_str_eq({}, {})", a_ptr, b_ptr),
            Type::ArenaMark => format!("el_arena_mark_eq({}, {})", a_ptr, b_ptr),
            Type::Vec(_)
            | Type::Slice(_)
            | Type::Array(_, _)
            | Type::Box(_)
            | Type::Map(_, _)
            | Type::Pool(_)
            | Type::Handle(_)
            | Type::ArenaRef(_)
            | Type::ArenaSlice(_)
            | Type::Adt { .. } => format!("{}_eq({}, {})", c_type_name(ty), a_ptr, b_ptr),
            _ => unreachable!("unsupported eq type in codegen: {}", ty.display()),
        }
    }

    fn emit_map_decls(&mut self, k: &Type, v: &Type, mname: &str) {
        let ck = c_type_name(k);
        let cv = c_type_name(v);
        writeln!(self.out, "static inline {} {}_new(void);", mname, mname).unwrap();
        writeln!(self.out, "static inline {} {}_with_capacity(int64_t cap);", mname, mname).unwrap();
        writeln!(
            self.out,
            "static inline void {}_rehash({}* m, size_t new_cap);",
            mname, mname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline ElNil {}_set({}* m, {} key, {} val);",
            mname, mname, ck, cv
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline bool {}_has(const {}* m, const {}* key);",
            mname, mname, ck
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline int64_t {}_len(const {}* m);",
            mname, mname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline bool {}_is_empty(const {}* m);",
            mname, mname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline ElNil {}_clear({}* m);",
            mname, mname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline const {}* {}_try_get_ptr(const {}* m, const {}* key);",
            cv, mname, mname, ck
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline {}* {}_ptr_mut({}* m, const {}* key);",
            c_type_name(v), mname, mname, ck
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const {}* m, const {}* key);",
            c_type_name(v), mname, mname, ck
        )
        .unwrap();
        if self.has_option(v) {
            let opt_name = format!("El_Option__{}", mangle_type(v));
            writeln!(
                self.out,
                "static inline {} {}_get(const {}* m, const {}* key);",
                opt_name, mname, mname, ck
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline {} {}_get_clone(const {}* m, const {}* key);",
                opt_name, mname, mname, ck
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline {} {}_remove({}* m, const {}* key);",
                opt_name, mname, mname, ck
            )
            .unwrap();
        }
        if self.has_vec(k) {
            let vec_name = format!("El_Vec__{}", mangle_type(k));
            writeln!(
                self.out,
                "static inline {} {}_keys(const {}* m);",
                vec_name, mname, mname
            )
            .unwrap();
        }
        if self.has_vec(v) {
            let vec_name = format!("El_Vec__{}", mangle_type(v));
            writeln!(
                self.out,
                "static inline {} {}_values(const {}* m);",
                vec_name, mname, mname
            )
            .unwrap();
        }
    }

    fn emit_map_impls(&mut self, k: &Type, v: &Type) {
        let mtype = Type::Map(Box::new(k.clone()), Box::new(v.clone()));
        let mname = c_type_name(&mtype);
        let ck = c_type_name(k);
        let cv = c_type_name(v);
        let key_copy = self.prog.env.is_copy(k);
        let val_copy = self.prog.env.is_copy(v);

        writeln!(
            self.out,
            "static inline {} {}_new(void) {{\n    {} m = {{ NULL, NULL, NULL, 0, 0, 0 }};\n    return m;\n}}",
            mname, mname, mname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline {} {}_with_capacity(int64_t cap) {{\n    if (cap <= 0) return {}_new();\n    size_t need = (size_t)cap;\n    size_t c = 8;\n    while ((need + 1) * 4 >= c * 3) {{\n        if (c > SIZE_MAX / 2) el_panic(\"out of memory\");\n        c *= 2;\n    }}\n    uint8_t* ns = (uint8_t*)calloc(c, 1);\n    {}* nk = ({}*)malloc(sizeof({}) * c);\n    {}* nv = ({}*)malloc(sizeof({}) * c);\n    if (!ns || !nk || !nv) el_panic(\"out of memory\");\n    {} m = {{ ns, nk, nv, 0, 0, c }};\n    return m;\n}}",
            mname, mname, mname, ck, ck, ck, cv, cv, cv, mname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline void {}_rehash({}* m, size_t new_cap) {{\n    uint8_t* ns = (uint8_t*)calloc(new_cap, 1);\n    {}* nk = ({}*)malloc(sizeof({}) * new_cap);\n    {}* nv = ({}*)malloc(sizeof({}) * new_cap);\n    if (!ns || !nk || !nv) el_panic(\"out of memory\");\n    size_t mask = new_cap - 1;\n    for (size_t i = 0; i < m->cap; i++) {{\n        if (m->states[i] == 1) {{\n            size_t idx = (size_t)({} & mask);\n            while (ns[idx] == 1) idx = (idx + 1) & mask;\n            ns[idx] = 1;\n            nk[idx] = m->keys[i];\n            nv[idx] = m->vals[i];\n        }}\n    }}\n    free(m->states);\n    free(m->keys);\n    free(m->vals);\n    m->states = ns;\n    m->keys = nk;\n    m->vals = nv;\n    m->cap = new_cap;\n    m->filled = m->len;\n}}",
            mname,
            mname,
            ck,
            ck,
            ck,
            cv,
            cv,
            cv,
            self.c_hash_expr(k, "&m->keys[i]")
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline ElNil {}_set({}* m, {} key, {} val) {{",
            mname, mname, ck, cv
        )
        .unwrap();
        writeln!(
            self.out,
            "    if (m->cap == 0 || (m->filled + 1) * 4 >= m->cap * 3) {{\n        size_t next_cap = m->cap == 0 ? 8 : ((m->len + 1) * 4 >= m->cap * 3 ? m->cap * 2 : m->cap);\n        {}_rehash(m, next_cap);\n    }}",
            mname
        )
        .unwrap();
        writeln!(
            self.out,
            "    size_t mask = m->cap - 1;\n    size_t idx = (size_t)({} & mask);\n    size_t first_tomb = (size_t)-1;\n    while (m->states[idx] != 0) {{\n        if (m->states[idx] == 1 && {}) {{",
            self.c_hash_expr(k, "&key"),
            self.c_eq_expr(k, "&m->keys[idx]", "&key")
        )
        .unwrap();
        if !key_copy {
            writeln!(self.out, "            {};", self.c_drop_stmt(k, "&key")).unwrap();
        }
        if !val_copy {
            writeln!(
                self.out,
                "            {};",
                self.c_drop_stmt(v, "&m->vals[idx]")
            )
            .unwrap();
        }
        writeln!(
            self.out,
            "            m->vals[idx] = val;\n            return el_nil();\n        }}\n        if (m->states[idx] == 2 && first_tomb == (size_t)-1) first_tomb = idx;\n        idx = (idx + 1) & mask;\n    }}\n    size_t slot = first_tomb != (size_t)-1 ? first_tomb : idx;\n    if (m->states[slot] == 0) m->filled++;\n    m->states[slot] = 1;\n    m->keys[slot] = key;\n    m->vals[slot] = val;\n    m->len++;\n    return el_nil();\n}}"
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline bool {}_has(const {}* m, const {}* key) {{\n    if (m->len == 0) return false;\n    size_t mask = m->cap - 1;\n    size_t idx = (size_t)({} & mask);\n    while (m->states[idx] != 0) {{\n        if (m->states[idx] == 1 && {}) return true;\n        idx = (idx + 1) & mask;\n    }}\n    return false;\n}}",
            mname,
            mname,
            ck,
            self.c_hash_expr(k, "key"),
            self.c_eq_expr(k, "&m->keys[idx]", "key")
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline int64_t {}_len(const {}* m) {{\n    return (int64_t)m->len;\n}}",
            mname, mname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline bool {}_is_empty(const {}* m) {{\n    return m->len == 0;\n}}",
            mname, mname
        )
        .unwrap();

        writeln!(self.out, "static inline ElNil {}_clear({}* m) {{", mname, mname).unwrap();
        if !key_copy || !val_copy {
            writeln!(self.out, "    for (size_t i = 0; i < m->cap; i++) {{").unwrap();
            writeln!(self.out, "        if (m->states[i] == 1) {{").unwrap();
            if !key_copy {
                writeln!(self.out, "            {};", self.c_drop_stmt(k, "&m->keys[i]")).unwrap();
            }
            if !val_copy {
                writeln!(self.out, "            {};", self.c_drop_stmt(v, "&m->vals[i]")).unwrap();
            }
            writeln!(self.out, "        }}").unwrap();
            writeln!(self.out, "    }}").unwrap();
        }
        writeln!(
            self.out,
            "    if (m->states && m->cap > 0) memset(m->states, 0, m->cap);\n    m->len = 0;\n    m->filled = 0;\n    return el_nil();\n}}"
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline const {}* {}_try_get_ptr(const {}* m, const {}* key) {{\n    if (m->len == 0) return NULL;\n    size_t mask = m->cap - 1;\n    size_t idx = (size_t)({} & mask);\n    while (m->states[idx] != 0) {{\n        if (m->states[idx] == 1 && {}) return &m->vals[idx];\n        idx = (idx + 1) & mask;\n    }}\n    return NULL;\n}}",
            cv,
            mname,
            mname,
            ck,
            self.c_hash_expr(k, "key"),
            self.c_eq_expr(k, "&m->keys[idx]", "key")
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline {}* {}_ptr_mut({}* m, const {}* key) {{\n    if (m->len == 0) el_panic(\"map key not found\");\n    size_t mask = m->cap - 1;\n    size_t idx = (size_t)({} & mask);\n    while (m->states[idx] != 0) {{\n        if (m->states[idx] == 1 && {}) return &m->vals[idx];\n        idx = (idx + 1) & mask;\n    }}\n    el_panic(\"map key not found\");\n    return NULL;\n}}",
            cv,
            mname,
            mname,
            ck,
            self.c_hash_expr(k, "key"),
            self.c_eq_expr(k, "&m->keys[idx]", "key")
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const {}* m, const {}* key) {{\n    if (m->len == 0) el_panic(\"map key not found\");\n    size_t mask = m->cap - 1;\n    size_t idx = (size_t)({} & mask);\n    while (m->states[idx] != 0) {{\n        if (m->states[idx] == 1 && {}) return &m->vals[idx];\n        idx = (idx + 1) & mask;\n    }}\n    el_panic(\"map key not found\");\n    return NULL;\n}}",
            cv,
            mname,
            mname,
            ck,
            self.c_hash_expr(k, "key"),
            self.c_eq_expr(k, "&m->keys[idx]", "key")
        )
        .unwrap();

        if self.has_option(v) {
            let opt_name = format!("El_Option__{}", mangle_type(v));
            writeln!(
                self.out,
                "static inline {} {}_get(const {}* m, const {}* key) {{\n    if (m->len == 0) return ({}){{ .tag = 1 }};\n    size_t mask = m->cap - 1;\n    size_t idx = (size_t)({} & mask);\n    while (m->states[idx] != 0) {{\n        if (m->states[idx] == 1 && {}) return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = m->vals[idx] }} }} }};\n        idx = (idx + 1) & mask;\n    }}\n    return ({}){{ .tag = 1 }};\n}}",
                opt_name,
                mname,
                mname,
                ck,
                opt_name,
                self.c_hash_expr(k, "key"),
                self.c_eq_expr(k, "&m->keys[idx]", "key"),
                opt_name,
                opt_name
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline {} {}_get_clone(const {}* m, const {}* key) {{\n    if (m->len == 0) return ({}){{ .tag = 1 }};\n    size_t mask = m->cap - 1;\n    size_t idx = (size_t)({} & mask);\n    while (m->states[idx] != 0) {{\n        if (m->states[idx] == 1 && {}) return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};\n        idx = (idx + 1) & mask;\n    }}\n    return ({}){{ .tag = 1 }};\n}}",
                opt_name,
                mname,
                mname,
                ck,
                opt_name,
                self.c_hash_expr(k, "key"),
                self.c_eq_expr(k, "&m->keys[idx]", "key"),
                opt_name,
                self.c_clone_expr(v, "&m->vals[idx]"),
                opt_name
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline {} {}_remove({}* m, const {}* key) {{\n    if (m->len == 0) return ({}){{ .tag = 1 }};\n    size_t mask = m->cap - 1;\n    size_t idx = (size_t)({} & mask);\n    while (m->states[idx] != 0) {{\n        if (m->states[idx] == 1 && {}) {{\n            {} out = m->vals[idx];",
                opt_name,
                mname,
                mname,
                ck,
                opt_name,
                self.c_hash_expr(k, "key"),
                self.c_eq_expr(k, "&m->keys[idx]", "key"),
                cv
            )
            .unwrap();
            if !key_copy {
                writeln!(
                    self.out,
                    "            {};",
                    self.c_drop_stmt(k, "&m->keys[idx]")
                )
                .unwrap();
            }
            writeln!(
                self.out,
                "            m->states[idx] = 2;\n            m->len--;\n            return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = out }} }} }};\n        }}\n        idx = (idx + 1) & mask;\n    }}\n    return ({}){{ .tag = 1 }};\n}}",
                opt_name, opt_name
            )
            .unwrap();
        }

        if self.has_vec(k) {
            let vec_name = format!("El_Vec__{}", mangle_type(k));
            writeln!(
                self.out,
                "static inline {} {}_keys(const {}* m) {{\n    {} out = {}_new();\n    for (size_t i = 0; i < m->cap; i++) {{\n        if (m->states[i] == 1) {}_push(&out, {});\n    }}\n    return out;\n}}",
                vec_name,
                mname,
                mname,
                vec_name,
                vec_name,
                vec_name,
                self.c_clone_expr(k, "&m->keys[i]")
            )
            .unwrap();
        }
        if self.has_vec(v) {
            let vec_name = format!("El_Vec__{}", mangle_type(v));
            writeln!(
                self.out,
                "static inline {} {}_values(const {}* m) {{\n    {} out = {}_new();\n    for (size_t i = 0; i < m->cap; i++) {{\n        if (m->states[i] == 1) {}_push(&out, {});\n    }}\n    return out;\n}}",
                vec_name,
                mname,
                mname,
                vec_name,
                vec_name,
                vec_name,
                self.c_clone_expr(v, "&m->vals[i]")
            )
            .unwrap();
        }
    }

    fn emit_pool_decls(&mut self, inner: &Type, pname: &str) {
        let hty = Type::Handle(Box::new(inner.clone()));
        let hname = c_type_name(&hty);
        let c_inner = c_type_name(inner);
        writeln!(
            self.out,
            "static inline bool {}_is_live(const {}* p, {} h);",
            pname, pname, hname
        )
        .unwrap();
        writeln!(self.out, "static inline {} {}_new(void);", pname, pname).unwrap();
        writeln!(
            self.out,
            "static inline {} {}_with_capacity(int64_t cap);",
            pname, pname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline {} {}_insert({}* p, {} item);",
            hname, pname, pname, c_inner
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline bool {}_contains(const {}* p, {} h);",
            pname, pname, hname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline bool {}_set({}* p, {} h, {} item);",
            pname, pname, hname, c_inner
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline int64_t {}_len(const {}* p);",
            pname, pname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline bool {}_is_empty(const {}* p);",
            pname, pname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline ElNil {}_clear({}* p);",
            pname, pname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline {}* {}_ptr_mut({}* p, {} h);",
            c_inner, pname, pname, hname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const {}* p, {} h);",
            c_inner, pname, pname, hname
        )
        .unwrap();
        if self.has_option(inner) {
            let opt_name = format!("El_Option__{}", mangle_type(inner));
            writeln!(
                self.out,
                "static inline {} {}_get(const {}* p, {} h);",
                opt_name, pname, pname, hname
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline {} {}_get_clone(const {}* p, {} h);",
                opt_name, pname, pname, hname
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline {} {}_remove({}* p, {} h);",
                opt_name, pname, pname, hname
            )
            .unwrap();
        }
        if self.has_vec(&hty) {
            let vec_name = format!("El_Vec__{}", mangle_type(&hty));
            writeln!(
                self.out,
                "static inline {} {}_handles(const {}* p);",
                vec_name, pname, pname
            )
            .unwrap();
        }
    }

    fn emit_arena_ref_decls(&mut self, inner: &Type, rname: &str) {
        let rty = Type::ArenaRef(Box::new(inner.clone()));
        let c_inner = c_type_name(inner);
        let inner_copy = self.prog.env.is_copy(inner);
        writeln!(
            self.out,
            "static inline {} {}_alloc(ElArena* a, {} val);",
            rname, rname, c_inner
        )
        .unwrap();
        if self.has_option(&rty) {
            let opt_ref = format!("El_Option__{}", mangle_type(&rty));
            writeln!(
                self.out,
                "static inline {} {}_try_alloc(ElArena* a, {} val);",
                opt_ref, rname, c_inner
            )
            .unwrap();
        }
        writeln!(
            self.out,
            "static inline bool {}_contains(const ElArena* a, {} r);",
            rname, rname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline bool {}_set(ElArena* a, {} r, {} val);",
            rname, rname, c_inner
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline {}* {}_ptr_mut(ElArena* a, {} r);",
            c_inner, rname, rname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const ElArena* a, {} r);",
            c_inner, rname, rname
        )
        .unwrap();
        if self.has_option(inner) {
            let opt_name = format!("El_Option__{}", mangle_type(inner));
            if inner_copy {
                writeln!(
                    self.out,
                    "static inline {} {}_get(const ElArena* a, {} r);",
                    opt_name, rname, rname
                )
                .unwrap();
            }
            writeln!(
                self.out,
                "static inline {} {}_get_clone(const ElArena* a, {} r);",
                opt_name, rname, rname
            )
            .unwrap();
        }
    }

    fn emit_arena_slice_decls(&mut self, inner: &Type, sname: &str) {
        let asty = Type::ArenaSlice(Box::new(inner.clone()));
        let slice_c = c_type_name(&Type::Slice(Box::new(inner.clone())));
        let c_inner = c_type_name(inner);
        let inner_copy = self.prog.env.is_copy(inner);
        writeln!(
            self.out,
            "static inline {} {}_alloc_slice(ElArena* a, {} xs);",
            sname, sname, slice_c
        )
        .unwrap();
        if self.has_option(&asty) {
            let opt_slice = format!("El_Option__{}", mangle_type(&asty));
            writeln!(
                self.out,
                "static inline {} {}_try_alloc_slice(ElArena* a, {} xs);",
                opt_slice, sname, slice_c
            )
            .unwrap();
        }
        if inner_copy {
            writeln!(
                self.out,
                "static inline {} {}_alloc_repeat(ElArena* a, {} val, int64_t len);",
                sname, sname, c_inner
            )
            .unwrap();
            if self.has_option(&asty) {
                let opt_slice = format!("El_Option__{}", mangle_type(&asty));
                writeln!(
                    self.out,
                    "static inline {} {}_try_alloc_repeat(ElArena* a, {} val, int64_t len);",
                    opt_slice, sname, c_inner
                )
                .unwrap();
            }
        }
        writeln!(
            self.out,
            "static inline {} {}_view(const ElArena* a, {} s);",
            slice_c, sname, sname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline int64_t {}_len(const ElArena* a, {} s);",
            sname, sname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline bool {}_set(ElArena* a, {} s, int64_t idx, {} val);",
            sname, sname, c_inner
        )
        .unwrap();
        if self.has_option(inner) {
            let opt_name = format!("El_Option__{}", mangle_type(inner));
            if inner_copy {
                writeln!(
                    self.out,
                    "static inline {} {}_get(const ElArena* a, {} s, int64_t idx);",
                    opt_name, sname, sname
                )
                .unwrap();
            }
            writeln!(
                self.out,
                "static inline {} {}_get_clone(const ElArena* a, {} s, int64_t idx);",
                opt_name, sname, sname
            )
            .unwrap();
        }
    }

    fn emit_pool_impls(&mut self, inner: &Type) {
        let ptype = Type::Pool(Box::new(inner.clone()));
        let hty = Type::Handle(Box::new(inner.clone()));
        let pname = c_type_name(&ptype);
        let hname = c_type_name(&hty);
        let c_inner = c_type_name(inner);
        let inner_copy = self.prog.env.is_copy(inner);

        writeln!(
            self.out,
            "static inline bool {}_is_live(const {}* p, {} h) {{\n    return h.gen != 0 && (size_t)h.idx < p->slot_len && p->occupied[h.idx] && p->generations[h.idx] == h.gen;\n}}",
            pname, pname, hname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline {} {}_new(void) {{\n    {} p = {{ NULL, NULL, NULL, NULL, 0, 0, 0, 0, 0 }};\n    return p;\n}}",
            pname, pname, pname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline {} {}_with_capacity(int64_t cap) {{\n    if (cap <= 0) return {}_new();\n    if ((uint64_t)cap > (uint64_t)UINT32_MAX) el_panic(\"pool capacity overflow\");\n    size_t scap = (size_t)cap;\n    {}* dbuf = ({}*)malloc(sizeof({}) * scap);\n    uint32_t* gbuf = (uint32_t*)calloc(scap, sizeof(uint32_t));\n    uint8_t* obuf = (uint8_t*)calloc(scap, 1);\n    if (!dbuf || !gbuf || !obuf) el_panic(\"out of memory\");\n    {} p = {{ dbuf, gbuf, obuf, NULL, 0, scap, 0, 0, 0 }};\n    return p;\n}}",
            pname, pname, pname, c_inner, c_inner, c_inner, pname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline {} {}_insert({}* p, {} item) {{\n    if (p->free_len > 0) {{\n        uint32_t idx = p->free_list[--p->free_len];\n        p->data[idx] = item;\n        p->occupied[idx] = 1;\n        p->live_len++;\n        return ({}){{ idx, p->generations[idx] }};\n    }}\n    if (p->slot_len >= (size_t)UINT32_MAX) el_panic(\"pool capacity overflow\");\n    if (p->slot_len == p->slot_cap) {{\n        size_t new_cap = p->slot_cap == 0 ? 4 : p->slot_cap * 2;\n        if (new_cap > (size_t)UINT32_MAX) new_cap = (size_t)UINT32_MAX;\n        {}* dbuf = ({}*)realloc(p->data, sizeof({}) * new_cap);\n        uint32_t* gbuf = (uint32_t*)realloc(p->generations, sizeof(uint32_t) * new_cap);\n        uint8_t* obuf = (uint8_t*)realloc(p->occupied, new_cap);\n        if (!dbuf || !gbuf || !obuf) el_panic(\"out of memory\");\n        p->data = dbuf;\n        p->generations = gbuf;\n        p->occupied = obuf;\n        p->slot_cap = new_cap;\n    }}\n    uint32_t idx = (uint32_t)p->slot_len++;\n    p->data[idx] = item;\n    p->generations[idx] = 1;\n    p->occupied[idx] = 1;\n    p->live_len++;\n    return ({}){{ idx, 1 }};\n}}",
            hname, pname, pname, c_inner, hname, c_inner, c_inner, c_inner, hname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline bool {}_contains(const {}* p, {} h) {{\n    return {}_is_live(p, h);\n}}",
            pname, pname, hname, pname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline bool {}_set({}* p, {} h, {} item) {{\n    if (!{}_is_live(p, h)) {{",
            pname, pname, hname, c_inner, pname
        )
        .unwrap();
        if !inner_copy {
            writeln!(self.out, "        {};", self.c_drop_stmt(inner, "&item")).unwrap();
        }
        writeln!(self.out, "        return false;\n    }}").unwrap();
        if !inner_copy {
            writeln!(
                self.out,
                "    {};",
                self.c_drop_stmt(inner, "&p->data[h.idx]")
            )
            .unwrap();
        }
        writeln!(
            self.out,
            "    p->data[h.idx] = item;\n    return true;\n}}"
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline int64_t {}_len(const {}* p) {{\n    return (int64_t)p->live_len;\n}}",
            pname, pname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline bool {}_is_empty(const {}* p) {{\n    return p->live_len == 0;\n}}",
            pname, pname
        )
        .unwrap();

        writeln!(self.out, "static inline ElNil {}_clear({}* p) {{", pname, pname).unwrap();
        writeln!(self.out, "    for (size_t i = 0; i < p->slot_len; i++) {{").unwrap();
        writeln!(self.out, "        if (p->occupied[i]) {{").unwrap();
        if !inner_copy {
            writeln!(self.out, "            {};", self.c_drop_stmt(inner, "&p->data[i]")).unwrap();
        }
        writeln!(
            self.out,
            "            p->occupied[i] = 0;\n            p->generations[i]++;\n            if (p->generations[i] == 0) p->generations[i] = 1;\n            if (p->free_len == p->free_cap) {{\n                size_t new_cap = p->free_cap == 0 ? 4 : p->free_cap * 2;\n                uint32_t* fbuf = (uint32_t*)realloc(p->free_list, sizeof(uint32_t) * new_cap);\n                if (!fbuf) el_panic(\"out of memory\");\n                p->free_list = fbuf;\n                p->free_cap = new_cap;\n            }}\n            p->free_list[p->free_len++] = (uint32_t)i;"
        )
        .unwrap();
        writeln!(self.out, "        }}").unwrap();
        writeln!(self.out, "    }}").unwrap();
        writeln!(self.out, "    p->live_len = 0;\n    return el_nil();\n}}").unwrap();

        writeln!(
            self.out,
            "static inline {}* {}_ptr_mut({}* p, {} h) {{\n    if (!{}_is_live(p, h)) el_panic(\"stale or invalid pool handle\");\n    return &p->data[h.idx];\n}}",
            c_inner, pname, pname, hname, pname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const {}* p, {} h) {{\n    if (!{}_is_live(p, h)) el_panic(\"stale or invalid pool handle\");\n    return &p->data[h.idx];\n}}",
            c_inner, pname, pname, hname, pname
        )
        .unwrap();

        if self.has_option(inner) {
            let opt_name = format!("El_Option__{}", mangle_type(inner));
            writeln!(
                self.out,
                "static inline {} {}_get(const {}* p, {} h) {{\n    if (!{}_is_live(p, h)) return ({}){{ .tag = 1 }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = p->data[h.idx] }} }} }};\n}}",
                opt_name, pname, pname, hname, pname, opt_name, opt_name
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline {} {}_get_clone(const {}* p, {} h) {{\n    if (!{}_is_live(p, h)) return ({}){{ .tag = 1 }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};\n}}",
                opt_name,
                pname,
                pname,
                hname,
                pname,
                opt_name,
                opt_name,
                self.c_clone_expr(inner, "&p->data[h.idx]")
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline {} {}_remove({}* p, {} h) {{\n    if (!{}_is_live(p, h)) return ({}){{ .tag = 1 }};\n    {} out = p->data[h.idx];\n    p->occupied[h.idx] = 0;\n    p->generations[h.idx]++;\n    if (p->generations[h.idx] == 0) p->generations[h.idx] = 1;\n    if (p->free_len == p->free_cap) {{\n        size_t new_cap = p->free_cap == 0 ? 4 : p->free_cap * 2;\n        uint32_t* fbuf = (uint32_t*)realloc(p->free_list, sizeof(uint32_t) * new_cap);\n        if (!fbuf) el_panic(\"out of memory\");\n        p->free_list = fbuf;\n        p->free_cap = new_cap;\n    }}\n    p->free_list[p->free_len++] = h.idx;\n    p->live_len--;\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = out }} }} }};\n}}",
                opt_name, pname, pname, hname, pname, opt_name, c_inner, opt_name
            )
            .unwrap();
        }
        if self.has_vec(&hty) {
            let vec_name = format!("El_Vec__{}", mangle_type(&hty));
            writeln!(
                self.out,
                "static inline {} {}_handles(const {}* p) {{\n    {}* buf = NULL;\n    if (p->live_len > 0) {{\n        buf = ({}*)malloc(sizeof({}) * p->live_len);\n        if (!buf) el_panic(\"out of memory\");\n    }}\n    size_t n = 0;\n    for (size_t i = 0; i < p->slot_len; i++) {{\n        if (p->occupied[i]) buf[n++] = ({}){{ (uint32_t)i, p->generations[i] }};\n    }}\n    {} out = {{ buf, n, n }};\n    return out;\n}}",
                vec_name, pname, pname, hname, hname, hname, hname, vec_name
            )
            .unwrap();
        }
    }

    fn emit_arena_ref_impls(&mut self, inner: &Type) {
        let rty = Type::ArenaRef(Box::new(inner.clone()));
        let rname = c_type_name(&rty);
        let c_inner = c_type_name(inner);
        let inner_copy = self.prog.env.is_copy(inner);
        let dstmt = if !inner_copy {
            self.c_drop_stmt(inner, &format!("({}*)raw", c_inner))
        } else {
            String::new()
        };
        let has_drop = !dstmt.is_empty();
        if has_drop {
            writeln!(
                self.out,
                "static void {}_drop_elem(void* raw) {{\n    {};\n}}",
                rname, dstmt
            )
            .unwrap();
        }

        writeln!(
            self.out,
            "static inline {} {}_alloc(ElArena* a, {} val) {{\n    if (!a || a->id == 0) el_panic(\"invalid arena\");\n    {}* p = ({}*)el_arena_alloc_raw(a, sizeof({}), _Alignof({}));\n    *p = val;",
            rname, rname, c_inner, c_inner, c_inner, c_inner, c_inner
        )
        .unwrap();
        if has_drop {
            writeln!(
                self.out,
                "    el_arena_register_drop(a, {}_drop_elem, p, 1, sizeof({}));",
                rname, c_inner
            )
            .unwrap();
        }
        writeln!(
            self.out,
            "    return ({}){{ p, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq }};\n}}",
            rname
        )
        .unwrap();

        if self.has_option(&rty) {
            let opt_ref = format!("El_Option__{}", mangle_type(&rty));
            writeln!(
                self.out,
                "static inline {} {}_try_alloc(ElArena* a, {} val) {{\n    if (!a || a->id == 0) {{",
                opt_ref, rname, c_inner
            )
            .unwrap();
            if !inner_copy {
                let dv = self.c_drop_stmt(inner, "&val");
                if !dv.is_empty() {
                    writeln!(self.out, "        {};", dv).unwrap();
                }
            }
            writeln!(
                self.out,
                "        return ({}){{ .tag = 1 }};\n    }}\n    {}* p = ({}*)el_arena_try_alloc_raw(a, sizeof({}), _Alignof({}));\n    if (!p) {{",
                opt_ref, c_inner, c_inner, c_inner, c_inner
            )
            .unwrap();
            if !inner_copy {
                let dv = self.c_drop_stmt(inner, "&val");
                if !dv.is_empty() {
                    writeln!(self.out, "        {};", dv).unwrap();
                }
            }
            writeln!(self.out, "        return ({}){{ .tag = 1 }};\n    }}\n    *p = val;", opt_ref)
                .unwrap();
            if has_drop {
                writeln!(
                    self.out,
                    "    el_arena_register_drop(a, {}_drop_elem, p, 1, sizeof({}));",
                    rname, c_inner
                )
                .unwrap();
            }
            writeln!(
                self.out,
                "    {} r = ({}){{ p, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = r }} }} }};\n}}",
                rname, rname, opt_ref
            )
            .unwrap();
        }

        writeln!(
            self.out,
            "static inline bool {}_contains(const ElArena* a, {} r) {{\n    return r.ptr != NULL && el_arena_is_valid_scope(a, r.arena_id, r.gen, r.depth);\n}}",
            rname, rname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline bool {}_set(ElArena* a, {} r, {} val) {{\n    if (!r.ptr || !el_arena_is_valid_scope(a, r.arena_id, r.gen, r.depth)) {{",
            rname, rname, c_inner
        )
        .unwrap();
        if !inner_copy {
            let dv = self.c_drop_stmt(inner, "&val");
            if !dv.is_empty() {
                writeln!(self.out, "        {};", dv).unwrap();
            }
        }
        writeln!(self.out, "        return false;\n    }}").unwrap();
        if !inner_copy {
            let dp = self.c_drop_stmt(inner, "r.ptr");
            if !dp.is_empty() {
                writeln!(self.out, "    {};", dp).unwrap();
            }
        }
        writeln!(self.out, "    *r.ptr = val;\n    return true;\n}}").unwrap();

        writeln!(
            self.out,
            "static inline {}* {}_ptr_mut(ElArena* a, {} r) {{\n    if (!r.ptr || !el_arena_is_valid_scope(a, r.arena_id, r.gen, r.depth)) el_panic(\"stale or invalid arena ref\");\n    return r.ptr;\n}}",
            c_inner, rname, rname
        )
        .unwrap();
        writeln!(
            self.out,
            "static inline const {}* {}_ptr_const(const ElArena* a, {} r) {{\n    if (!r.ptr || !el_arena_is_valid_scope(a, r.arena_id, r.gen, r.depth)) el_panic(\"stale or invalid arena ref\");\n    return r.ptr;\n}}",
            c_inner, rname, rname
        )
        .unwrap();

        if self.has_option(inner) {
            let opt_name = format!("El_Option__{}", mangle_type(inner));
            if inner_copy {
                writeln!(
                    self.out,
                    "static inline {} {}_get(const ElArena* a, {} r) {{\n    if (!r.ptr || !el_arena_is_valid_scope(a, r.arena_id, r.gen, r.depth)) return ({}){{ .tag = 1 }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = *r.ptr }} }} }};\n}}",
                    opt_name, rname, rname, opt_name, opt_name
                )
                .unwrap();
            }
            writeln!(
                self.out,
                "static inline {} {}_get_clone(const ElArena* a, {} r) {{\n    if (!r.ptr || !el_arena_is_valid_scope(a, r.arena_id, r.gen, r.depth)) return ({}){{ .tag = 1 }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};\n}}",
                opt_name,
                rname,
                rname,
                opt_name,
                opt_name,
                self.c_clone_expr(inner, "r.ptr")
            )
            .unwrap();
        }
    }

    fn emit_arena_slice_impls(&mut self, inner: &Type) {
        let asty = Type::ArenaSlice(Box::new(inner.clone()));
        let sname = c_type_name(&asty);
        let slice_c = c_type_name(&Type::Slice(Box::new(inner.clone())));
        let c_inner = c_type_name(inner);
        let inner_copy = self.prog.env.is_copy(inner);
        let dstmt = if !inner_copy {
            self.c_drop_stmt(inner, &format!("({}*)raw", c_inner))
        } else {
            String::new()
        };
        let has_drop = !dstmt.is_empty();
        if has_drop {
            writeln!(
                self.out,
                "static void {}_drop_elem(void* raw) {{\n    {};\n}}",
                sname, dstmt
            )
            .unwrap();
        }

        writeln!(
            self.out,
            "static inline {} {}_alloc_slice(ElArena* a, {} xs) {{\n    if (!a || a->id == 0) el_panic(\"invalid arena\");\n    if (xs.len <= 0) return ({}){{ NULL, 0, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq }};\n    size_t count = (size_t)xs.len;\n    if (count > SIZE_MAX / sizeof({})) el_panic(\"out of memory\");\n    {}* p = ({}*)el_arena_alloc_raw(a, count * sizeof({}), _Alignof({}));",
            sname, sname, slice_c, sname, c_inner, c_inner, c_inner, c_inner, c_inner
        )
        .unwrap();
        if inner_copy {
            writeln!(self.out, "    memcpy(p, xs.data, count * sizeof({}));", c_inner).unwrap();
        } else {
            writeln!(
                self.out,
                "    for (size_t i = 0; i < count; i++) {{\n        p[i] = {};\n    }}",
                self.c_clone_expr(inner, "&xs.data[i]")
            )
            .unwrap();
            if has_drop {
                writeln!(
                    self.out,
                    "    el_arena_register_drop(a, {}_drop_elem, p, count, sizeof({}));",
                    sname, c_inner
                )
                .unwrap();
            }
        }
        writeln!(
            self.out,
            "    return ({}){{ p, xs.len, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq }};\n}}",
            sname
        )
        .unwrap();

        if self.has_option(&asty) {
            let opt_slice = format!("El_Option__{}", mangle_type(&asty));
            writeln!(
                self.out,
                "static inline {} {}_try_alloc_slice(ElArena* a, {} xs) {{\n    if (!a || a->id == 0) return ({}){{ .tag = 1 }};\n    if (xs.len <= 0) {{\n        {} s = ({}){{ NULL, 0, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq }};\n        return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = s }} }} }};\n    }}\n    size_t count = (size_t)xs.len;\n    if (count > SIZE_MAX / sizeof({})) return ({}){{ .tag = 1 }};\n    {}* p = ({}*)el_arena_try_alloc_raw(a, count * sizeof({}), _Alignof({}));\n    if (!p) return ({}){{ .tag = 1 }};",
                opt_slice, sname, slice_c, opt_slice, sname, sname, opt_slice, c_inner, opt_slice, c_inner, c_inner, c_inner, c_inner, opt_slice
            )
            .unwrap();
            if inner_copy {
                writeln!(self.out, "    memcpy(p, xs.data, count * sizeof({}));", c_inner).unwrap();
            } else {
                writeln!(
                    self.out,
                    "    for (size_t i = 0; i < count; i++) {{\n        p[i] = {};\n    }}",
                    self.c_clone_expr(inner, "&xs.data[i]")
                )
                .unwrap();
                if has_drop {
                    writeln!(
                        self.out,
                        "    el_arena_register_drop(a, {}_drop_elem, p, count, sizeof({}));",
                        sname, c_inner
                    )
                    .unwrap();
                }
            }
            writeln!(
                self.out,
                "    {} s = ({}){{ p, xs.len, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = s }} }} }};\n}}",
                sname, sname, opt_slice
            )
            .unwrap();
        }

        if inner_copy {
            writeln!(
                self.out,
                "static inline {} {}_alloc_repeat(ElArena* a, {} val, int64_t len) {{\n    if (!a || a->id == 0) el_panic(\"invalid arena\");\n    if (len < 0) el_panic(\"arena.alloc_repeat negative length\");\n    if (len == 0) return ({}){{ NULL, 0, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq }};\n    size_t count = (size_t)len;\n    if (count > SIZE_MAX / sizeof({})) el_panic(\"out of memory\");\n    {}* p = ({}*)el_arena_alloc_raw(a, count * sizeof({}), _Alignof({}));\n    for (size_t i = 0; i < count; i++) p[i] = val;\n    return ({}){{ p, len, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq }};\n}}",
                sname, sname, c_inner, sname, c_inner, c_inner, c_inner, c_inner, c_inner, sname
            )
            .unwrap();
            if self.has_option(&asty) {
                let opt_slice = format!("El_Option__{}", mangle_type(&asty));
                writeln!(
                    self.out,
                    "static inline {} {}_try_alloc_repeat(ElArena* a, {} val, int64_t len) {{\n    if (!a || a->id == 0 || len < 0) return ({}){{ .tag = 1 }};\n    if (len == 0) {{\n        {} s = ({}){{ NULL, 0, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq }};\n        return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = s }} }} }};\n    }}\n    size_t count = (size_t)len;\n    if (count > SIZE_MAX / sizeof({})) return ({}){{ .tag = 1 }};\n    {}* p = ({}*)el_arena_try_alloc_raw(a, count * sizeof({}), _Alignof({}));\n    if (!p) return ({}){{ .tag = 1 }};\n    for (size_t i = 0; i < count; i++) p[i] = val;\n    {} s = ({}){{ p, len, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = s }} }} }};\n}}",
                    opt_slice, sname, c_inner, opt_slice, sname, sname, opt_slice, c_inner, opt_slice, c_inner, c_inner, c_inner, c_inner, opt_slice, sname, sname, opt_slice
                )
                .unwrap();
            }
        }

        writeln!(
            self.out,
            "static inline {} {}_view(const ElArena* a, {} s) {{\n    if (!el_arena_is_valid_scope(a, s.arena_id, s.gen, s.depth) || s.len < 0 || (s.len > 0 && !s.ptr)) el_panic(\"stale or invalid arena slice\");\n    return ({}){{ s.len > 0 ? s.ptr : NULL, s.len }};\n}}",
            slice_c, sname, sname, slice_c
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline int64_t {}_len(const ElArena* a, {} s) {{\n    if (!el_arena_is_valid_scope(a, s.arena_id, s.gen, s.depth) || s.len < 0 || (s.len > 0 && !s.ptr)) el_panic(\"stale or invalid arena slice\");\n    return s.len;\n}}",
            sname, sname
        )
        .unwrap();

        writeln!(
            self.out,
            "static inline bool {}_set(ElArena* a, {} s, int64_t idx, {} val) {{\n    if (!el_arena_is_valid_scope(a, s.arena_id, s.gen, s.depth) || idx < 0 || idx >= s.len || !s.ptr) {{",
            sname, sname, c_inner
        )
        .unwrap();
        if !inner_copy {
            let dv = self.c_drop_stmt(inner, "&val");
            if !dv.is_empty() {
                writeln!(self.out, "        {};", dv).unwrap();
            }
        }
        writeln!(self.out, "        return false;\n    }}").unwrap();
        if !inner_copy {
            let dp = self.c_drop_stmt(inner, "&s.ptr[idx]");
            if !dp.is_empty() {
                writeln!(self.out, "    {};", dp).unwrap();
            }
        }
        writeln!(self.out, "    s.ptr[idx] = val;\n    return true;\n}}").unwrap();

        if self.has_option(inner) {
            let opt_name = format!("El_Option__{}", mangle_type(inner));
            if inner_copy {
                writeln!(
                    self.out,
                    "static inline {} {}_get(const ElArena* a, {} s, int64_t idx) {{\n    if (!el_arena_is_valid_scope(a, s.arena_id, s.gen, s.depth) || idx < 0 || idx >= s.len || !s.ptr) return ({}){{ .tag = 1 }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = s.ptr[idx] }} }} }};\n}}",
                    opt_name, sname, sname, opt_name, opt_name
                )
                .unwrap();
            }
            writeln!(
                self.out,
                "static inline {} {}_get_clone(const ElArena* a, {} s, int64_t idx) {{\n    if (!el_arena_is_valid_scope(a, s.arena_id, s.gen, s.depth) || idx < 0 || idx >= s.len || !s.ptr) return ({}){{ .tag = 1 }};\n    return ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};\n}}",
                opt_name,
                sname,
                sname,
                opt_name,
                opt_name,
                self.c_clone_expr(inner, "&s.ptr[idx]")
            )
            .unwrap();
        }
    }

    fn emit_box_eq(&mut self, inner: &Type) {
        let bname = format!("El_Box__{}", mangle_type(inner));
        writeln!(
            self.out,
            "static inline bool {}_eq(const {}* a, const {}* b) {{\n    if (*a == *b) return true;\n    if (!*a || !*b) return false;\n    return {};\n}}",
            bname,
            bname,
            bname,
            self.c_eq_expr(inner, "*a", "*b")
        )
        .unwrap();
    }

    fn emit_box_hash(&mut self, inner: &Type) {
        let bname = format!("El_Box__{}", mangle_type(inner));
        writeln!(
            self.out,
            "static inline uint64_t {}_hash(const {}* p) {{\n    if (!p || !*p) return 0x9e3779b97f4a7c15ULL;\n    return el_u64_hash({});\n}}",
            bname,
            bname,
            self.c_hash_expr(inner, "*p")
        )
        .unwrap();
    }

    fn emit_type_eq(&mut self, ty: &Type) {
        let cname = c_type_name(ty);
        match ty {
            Type::Vec(inner) => {
                writeln!(
                    self.out,
                    "static inline bool {}_eq(const {}* a, const {}* b) {{\n    if (a == b) return true;\n    if (a->len != b->len) return false;\n    for (size_t i = 0; i < a->len; i++) {{\n        if (!({})) return false;\n    }}\n    return true;\n}}",
                    cname,
                    cname,
                    cname,
                    self.c_eq_expr(inner, "&a->data[i]", "&b->data[i]")
                )
                .unwrap();
            }
            Type::Slice(inner) => {
                writeln!(
                    self.out,
                    "static inline bool {}_eq(const {}* a, const {}* b) {{\n    if (a == b) return true;\n    if (a->len != b->len) return false;\n    for (int64_t i = 0; i < a->len; i++) {{\n        if (!({})) return false;\n    }}\n    return true;\n}}",
                    cname,
                    cname,
                    cname,
                    self.c_eq_expr(inner, "&a->data[i]", "&b->data[i]")
                )
                .unwrap();
            }
            Type::Array(inner, len) => {
                writeln!(
                    self.out,
                    "static inline bool {}_eq(const {}* a, const {}* b) {{\n    if (a == b) return true;\n    for (size_t i = 0; i < {}; i++) {{\n        if (!({})) return false;\n    }}\n    return true;\n}}",
                    cname,
                    cname,
                    cname,
                    len,
                    self.c_eq_expr(inner, "&a->data[i]", "&b->data[i]")
                )
                .unwrap();
            }
            Type::Map(_k, v) => {
                let cv = c_type_name(v);
                writeln!(
                    self.out,
                    "static inline bool {}_eq(const {}* a, const {}* b) {{\n    if (a == b) return true;\n    if (a->len != b->len) return false;\n    for (size_t i = 0; i < a->cap; i++) {{\n        if (a->states[i] == 1) {{\n            const {}* bv = {}_try_get_ptr(b, &a->keys[i]);\n            if (!bv || !({})) return false;\n        }}\n    }}\n    return true;\n}}",
                    cname,
                    cname,
                    cname,
                    cv,
                    cname,
                    self.c_eq_expr(v, "&a->vals[i]", "bv")
                )
                .unwrap();
            }
            Type::Handle(_) => {
                writeln!(
                    self.out,
                    "static inline bool {}_eq(const {}* a, const {}* b) {{\n    return a->idx == b->idx && a->gen == b->gen;\n}}",
                    cname, cname, cname
                )
                .unwrap();
            }
            Type::ArenaRef(_) => {
                writeln!(
                    self.out,
                    "static inline bool {}_eq(const {}* a, const {}* b) {{\n    return a->ptr == b->ptr && a->arena_id == b->arena_id && a->gen == b->gen && a->depth == b->depth;\n}}",
                    cname, cname, cname
                )
                .unwrap();
            }
            Type::ArenaSlice(_) => {
                writeln!(
                    self.out,
                    "static inline bool {}_eq(const {}* a, const {}* b) {{\n    bool same_buf = a->len == 0 ? b->len == 0 : (a->len == b->len && a->ptr == b->ptr);\n    return same_buf && a->arena_id == b->arena_id && a->gen == b->gen && a->depth == b->depth;\n}}",
                    cname, cname, cname
                )
                .unwrap();
            }
            Type::Pool(inner) => {
                writeln!(
                    self.out,
                    "static inline bool {}_eq(const {}* a, const {}* b) {{\n    if (a == b) return true;\n    if (a->live_len != b->live_len) return false;\n    for (size_t i = 0; i < a->slot_len; i++) {{\n        if (a->occupied[i]) {{\n            if (i >= b->slot_len || !b->occupied[i] || a->generations[i] != b->generations[i] || !({})) return false;\n        }}\n    }}\n    return true;\n}}",
                    cname,
                    cname,
                    cname,
                    self.c_eq_expr(inner, "&a->data[i]", "&b->data[i]")
                )
                .unwrap();
            }
            Type::Adt { name, args } => {
                let sig = self.prog.env.types.get(name).unwrap().clone();
                let sub: std::collections::HashMap<String, Type> = sig
                    .type_params
                    .iter()
                    .cloned()
                    .zip(args.iter().cloned())
                    .collect();
                writeln!(
                    self.out,
                    "static inline bool {}_eq(const {}* a, const {}* b) {{\n    if (a == b) return true;",
                    cname, cname, cname
                )
                .unwrap();
                if sig.variants.len() == 1 {
                    for (fi, f) in sig.variants[0].fields.iter().enumerate() {
                        let cf = f.substitute(&sub);
                        let ap = format!("&a->f{}", fi);
                        let bp = format!("&b->f{}", fi);
                        writeln!(
                            self.out,
                            "    if (!({})) return false;",
                            self.c_eq_expr(&cf, &ap, &bp)
                        )
                        .unwrap();
                    }
                    writeln!(self.out, "    return true;\n}}").unwrap();
                } else {
                    writeln!(self.out, "    if (a->tag != b->tag) return false;").unwrap();
                    writeln!(self.out, "    switch (a->tag) {{").unwrap();
                    for (vi, v) in sig.variants.iter().enumerate() {
                        writeln!(self.out, "        case {}: {{", vi).unwrap();
                        for (fi, f) in v.fields.iter().enumerate() {
                            let cf = f.substitute(&sub);
                            let ap = format!("&a->data.v{}.f{}", vi, fi);
                            let bp = format!("&b->data.v{}.f{}", vi, fi);
                            writeln!(
                                self.out,
                                "            if (!({})) return false;",
                                self.c_eq_expr(&cf, &ap, &bp)
                            )
                            .unwrap();
                        }
                        writeln!(self.out, "            return true;\n        }}").unwrap();
                    }
                    writeln!(self.out, "        default: return false;\n    }}\n}}").unwrap();
                }
            }
            _ => {}
        }
    }

    fn emit_type_hash(&mut self, ty: &Type) {
        let cname = c_type_name(ty);
        match ty {
            Type::Vec(inner) => {
                writeln!(
                    self.out,
                    "static inline uint64_t {}_hash(const {}* p) {{\n    uint64_t h = el_u64_hash((uint64_t)p->len);\n    for (size_t i = 0; i < p->len; i++) {{\n        h = el_hash_combine(h, {});\n    }}\n    return h;\n}}",
                    cname,
                    cname,
                    self.c_hash_expr(inner, "&p->data[i]")
                )
                .unwrap();
            }
            Type::Array(inner, len) => {
                writeln!(
                    self.out,
                    "static inline uint64_t {}_hash(const {}* p) {{\n    uint64_t h = el_u64_hash((uint64_t){});\n    for (size_t i = 0; i < {}; i++) {{\n        h = el_hash_combine(h, {});\n    }}\n    return h;\n}}",
                    cname,
                    cname,
                    len,
                    len,
                    self.c_hash_expr(inner, "&p->data[i]")
                )
                .unwrap();
            }
            Type::Map(k, v) => {
                writeln!(
                    self.out,
                    "static inline uint64_t {}_hash(const {}* p) {{\n    uint64_t h = el_u64_hash((uint64_t)p->len);\n    for (size_t i = 0; i < p->cap; i++) {{\n        if (p->states[i] == 1) {{\n            uint64_t kh = {};\n            uint64_t vh = {};\n            h += el_u64_hash(el_hash_combine(kh, vh));\n        }}\n    }}\n    return h;\n}}",
                    cname,
                    cname,
                    self.c_hash_expr(k, "&p->keys[i]"),
                    self.c_hash_expr(v, "&p->vals[i]")
                )
                .unwrap();
            }
            Type::Handle(_) => {
                writeln!(
                    self.out,
                    "static inline uint64_t {}_hash(const {}* p) {{\n    return el_u64_hash((((uint64_t)p->gen) << 32) | (uint64_t)p->idx);\n}}",
                    cname, cname
                )
                .unwrap();
            }
            Type::ArenaRef(_) => {
                writeln!(
                    self.out,
                    "static inline uint64_t {}_hash(const {}* p) {{\n    uint64_t h = el_u64_hash((uint64_t)(uintptr_t)p->ptr);\n    h = el_hash_combine(h, el_u64_hash(p->arena_id));\n    h = el_hash_combine(h, el_u64_hash(p->gen));\n    return el_hash_combine(h, el_u64_hash((uint64_t)p->depth));\n}}",
                    cname, cname
                )
                .unwrap();
            }
            Type::ArenaSlice(_) => {
                writeln!(
                    self.out,
                    "static inline uint64_t {}_hash(const {}* p) {{\n    uint64_t h = el_u64_hash(p->len == 0 ? 0ULL : (uint64_t)(uintptr_t)p->ptr);\n    h = el_hash_combine(h, el_int_hash(p->len));\n    h = el_hash_combine(h, el_u64_hash(p->arena_id));\n    h = el_hash_combine(h, el_u64_hash(p->gen));\n    return el_hash_combine(h, el_u64_hash((uint64_t)p->depth));\n}}",
                    cname, cname
                )
                .unwrap();
            }
            Type::Pool(inner) => {
                writeln!(
                    self.out,
                    "static inline uint64_t {}_hash(const {}* p) {{\n    uint64_t h = el_u64_hash((uint64_t)p->live_len);\n    for (size_t i = 0; i < p->slot_len; i++) {{\n        if (p->occupied[i]) {{\n            uint64_t kh = el_u64_hash((((uint64_t)p->generations[i]) << 32) | (uint64_t)i);\n            uint64_t vh = {};\n            h = el_hash_combine(h, el_hash_combine(kh, vh));\n        }}\n    }}\n    return h;\n}}",
                    cname,
                    cname,
                    self.c_hash_expr(inner, "&p->data[i]")
                )
                .unwrap();
            }
            Type::Adt { name, args } => {
                let sig = self.prog.env.types.get(name).unwrap().clone();
                let sub: std::collections::HashMap<String, Type> = sig
                    .type_params
                    .iter()
                    .cloned()
                    .zip(args.iter().cloned())
                    .collect();
                writeln!(
                    self.out,
                    "static inline uint64_t {}_hash(const {}* p) {{\n    (void)p;",
                    cname, cname
                )
                .unwrap();
                if sig.variants.len() == 1 {
                    writeln!(self.out, "    uint64_t h = 0x517cc1b727220a95ULL;").unwrap();
                    for (fi, f) in sig.variants[0].fields.iter().enumerate() {
                        let cf = f.substitute(&sub);
                        let fp = format!("&p->f{}", fi);
                        writeln!(
                            self.out,
                            "    h = el_hash_combine(h, {});",
                            self.c_hash_expr(&cf, &fp)
                        )
                        .unwrap();
                    }
                    writeln!(self.out, "    return h;\n}}").unwrap();
                } else {
                    writeln!(
                        self.out,
                        "    uint64_t h = el_u64_hash((uint64_t)p->tag);\n    switch (p->tag) {{"
                    )
                    .unwrap();
                    for (vi, v) in sig.variants.iter().enumerate() {
                        writeln!(self.out, "        case {}: {{", vi).unwrap();
                        for (fi, f) in v.fields.iter().enumerate() {
                            let cf = f.substitute(&sub);
                            let fp = format!("&p->data.v{}.f{}", vi, fi);
                            writeln!(
                                self.out,
                                "            h = el_hash_combine(h, {});",
                                self.c_hash_expr(&cf, &fp)
                            )
                            .unwrap();
                        }
                        writeln!(self.out, "            break;\n        }}").unwrap();
                    }
                    writeln!(self.out, "        default: break;\n    }}\n    return h;\n}}").unwrap();
                }
            }
            _ => {}
        }
    }

    fn emit_debug_wrapper(&mut self, cname: &str) {
        writeln!(
            self.out,
            "static inline ElString {}_debug(const {}* p) {{\n    ElString out = el_string_with_capacity(32);\n    {}_debug_into(&out, p);\n    return out;\n}}",
            cname, cname, cname
        )
        .unwrap();
    }

    fn emit_box_debug(&mut self, inner: &Type) {
        let bname = format!("El_Box__{}", mangle_type(inner));
        writeln!(
            self.out,
            "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    if (!p || !(*p)) {{ el_string_push_cstr(out, \"Box(NULL)\"); return; }}\n    el_string_push_cstr(out, \"Box(\");\n    {};\n    el_string_push_cstr(out, \")\");\n}}",
            bname,
            bname,
            self.c_debug_into_stmt(inner, "out", "*p")
        )
        .unwrap();
        self.emit_debug_wrapper(&bname);
    }

    fn emit_type_debug(&mut self, ty: &Type) {
        let cname = c_type_name(ty);
        match ty {
            Type::Vec(inner) => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    if (!p) {{ el_string_push_cstr(out, \"[]\"); return; }}\n    el_string_push_cstr(out, \"[\");\n    for (size_t i = 0; i < p->len; i++) {{\n        if (i > 0) el_string_push_cstr(out, \", \");\n        {};\n    }}\n    el_string_push_cstr(out, \"]\");\n}}",
                    cname,
                    cname,
                    self.c_debug_into_stmt(inner, "out", "&p->data[i]")
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::Slice(inner) => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    if (!p) {{ el_string_push_cstr(out, \"[]\"); return; }}\n    el_string_push_cstr(out, \"[\");\n    for (int64_t i = 0; i < p->len; i++) {{\n        if (i > 0) el_string_push_cstr(out, \", \");\n        {};\n    }}\n    el_string_push_cstr(out, \"]\");\n}}",
                    cname,
                    cname,
                    self.c_debug_into_stmt(inner, "out", "&p->data[i]")
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::Array(inner, len) => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    if (!p) {{ el_string_push_cstr(out, \"[]\"); return; }}\n    el_string_push_cstr(out, \"[\");\n    for (size_t i = 0; i < {}; i++) {{\n        if (i > 0) el_string_push_cstr(out, \", \");\n        {};\n    }}\n    el_string_push_cstr(out, \"]\");\n}}",
                    cname,
                    cname,
                    len,
                    self.c_debug_into_stmt(inner, "out", "&p->data[i]")
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::Map(k, v) => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    if (!p) {{ el_string_push_cstr(out, \"{{}}\"); return; }}\n    el_string_push_cstr(out, \"{{\");\n    bool first = true;\n    for (size_t i = 0; i < p->cap; i++) {{\n        if (p->states[i] == 1) {{\n            if (!first) el_string_push_cstr(out, \", \");\n            first = false;\n            {};\n            el_string_push_cstr(out, \": \");\n            {};\n        }}\n    }}\n    el_string_push_cstr(out, \"}}\");\n}}",
                    cname,
                    cname,
                    self.c_debug_into_stmt(k, "out", "&p->keys[i]"),
                    self.c_debug_into_stmt(v, "out", "&p->vals[i]")
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::Handle(_) => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    if (!p) {{ el_string_push_cstr(out, \"Handle(0:0)\"); return; }}\n    el_string_push_cstr(out, \"Handle(\");\n    el_debug_append_u64(out, (uint64_t)p->idx);\n    el_string_push_cstr(out, \":\");\n    el_debug_append_u64(out, (uint64_t)p->gen);\n    el_string_push_cstr(out, \")\");\n}}",
                    cname, cname
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::ArenaRef(_) => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    if (!p) {{ el_string_push_cstr(out, \"ArenaRef(0:0)\"); return; }}\n    el_string_push_cstr(out, \"ArenaRef(\");\n    el_debug_append_u64(out, (uint64_t)p->seq);\n    el_string_push_cstr(out, \":\");\n    el_debug_append_u64(out, p->gen);\n    el_string_push_cstr(out, \")\");\n}}",
                    cname, cname
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::ArenaSlice(_) => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    if (!p) {{ el_string_push_cstr(out, \"ArenaSlice(0:0, len=0)\"); return; }}\n    el_string_push_cstr(out, \"ArenaSlice(\");\n    el_debug_append_u64(out, (uint64_t)p->seq);\n    el_string_push_cstr(out, \":\");\n    el_debug_append_u64(out, p->gen);\n    el_string_push_cstr(out, \", len=\");\n    el_debug_append_int(out, p->len);\n    el_string_push_cstr(out, \")\");\n}}",
                    cname, cname
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::Pool(inner) => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    if (!p) {{ el_string_push_cstr(out, \"Pool{{}}\"); return; }}\n    el_string_push_cstr(out, \"Pool{{\");\n    bool first = true;\n    for (size_t i = 0; i < p->slot_len; i++) {{\n        if (p->occupied[i]) {{\n            if (!first) el_string_push_cstr(out, \", \");\n            first = false;\n            el_debug_append_u64(out, (uint64_t)i);\n            el_string_push_cstr(out, \":\");\n            el_debug_append_u64(out, (uint64_t)p->generations[i]);\n            el_string_push_cstr(out, \" => \");\n            {};\n        }}\n    }}\n    el_string_push_cstr(out, \"}}\");\n}}",
                    cname,
                    cname,
                    self.c_debug_into_stmt(inner, "out", "&p->data[i]")
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::Chan(_) => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    (void)p;\n    el_string_push_cstr(out, \"<Chan>\");\n}}",
                    cname, cname
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::Mutex(_) => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    (void)p;\n    el_string_push_cstr(out, \"<Mutex>\");\n}}",
                    cname, cname
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::Thread(_) => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    (void)p;\n    el_string_push_cstr(out, \"<Thread>\");\n}}",
                    cname, cname
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::Fn { .. } => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    (void)p;\n    el_string_push_cstr(out, \"<fn>\");\n}}",
                    cname, cname
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::OwnedFn { .. } => {
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    (void)p;\n    el_string_push_cstr(out, \"<Fn>\");\n}}",
                    cname, cname
                )
                .unwrap();
                self.emit_debug_wrapper(&cname);
            }
            Type::Adt { name, args } => {
                let sig = self.prog.env.types.get(name).unwrap().clone();
                let sub: std::collections::HashMap<String, Type> = sig
                    .type_params
                    .iter()
                    .cloned()
                    .zip(args.iter().cloned())
                    .collect();
                writeln!(
                    self.out,
                    "static inline void {}_debug_into(ElString* out, const {}* p) {{\n    (void)p;",
                    cname, cname
                )
                .unwrap();
                if sig.variants.len() == 1 {
                    self.emit_variant_debug(&sig.variants[0], &sub, None);
                } else {
                    writeln!(self.out, "    switch (p->tag) {{").unwrap();
                    for (vi, v) in sig.variants.iter().enumerate() {
                        writeln!(self.out, "        case {}: {{", vi).unwrap();
                        self.emit_variant_debug(v, &sub, Some(vi));
                        writeln!(self.out, "            break;\n        }}").unwrap();
                    }
                    writeln!(self.out, "        default: break;\n    }}").unwrap();
                }
                writeln!(self.out, "}}").unwrap();
                self.emit_debug_wrapper(&cname);
            }
            _ => {}
        }
    }

    fn emit_variant_debug(
        &mut self,
        v: &VariantSig,
        sub: &std::collections::HashMap<String, Type>,
        variant_idx: Option<usize>,
    ) {
        let indent = if variant_idx.is_some() { "            " } else { "    " };
        if v.fields.is_empty() {
            writeln!(
                self.out,
                "{}el_string_push_cstr(out, {});",
                indent,
                c_string_literal(&v.name)
            )
            .unwrap();
            return;
        }
        writeln!(
            self.out,
            "{}el_string_push_cstr(out, {});",
            indent,
            c_string_literal(&format!("{}(", v.name))
        )
        .unwrap();
        for (fi, f) in v.fields.iter().enumerate() {
            if fi > 0 {
                writeln!(self.out, "{}el_string_push_cstr(out, \", \");", indent).unwrap();
            }
            if let Some(Some(fname)) = v.field_names.get(fi) {
                writeln!(
                    self.out,
                    "{}el_string_push_cstr(out, {});",
                    indent,
                    c_string_literal(&format!("{}: ", fname))
                )
                .unwrap();
            }
            let cf = f.substitute(sub);
            let fptr = match variant_idx {
                Some(vi) => format!("&p->data.v{}.f{}", vi, fi),
                None => format!("&p->f{}", fi),
            };
            let stmt = self.c_debug_into_stmt(&cf, "out", &fptr);
            writeln!(self.out, "{}{};", indent, stmt).unwrap();
        }
        writeln!(self.out, "{}el_string_push_cstr(out, \")\");", indent).unwrap();
    }

    fn emit_stdlib_wrappers(&mut self) {
        if self.has_option(&Type::Int) {
            writeln!(
                self.out,
                "static inline El_Option__Int el_rt_str_byte_at(ElStrView v, int64_t idx) {{\n    if (idx < 0 || idx >= v.len) return (El_Option__Int){{ .tag = 1 }};\n    return (El_Option__Int){{ .tag = 0, .data = {{ .v0 = {{ .f0 = (int64_t)(unsigned char)v.data[idx] }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Option__Int el_rt_str_find_byte(ElStrView v, int64_t byte, int64_t from) {{\n    int64_t pos = el_str_view_find_byte_raw(v, byte, from);\n    if (pos < 0) return (El_Option__Int){{ .tag = 1 }};\n    return (El_Option__Int){{ .tag = 0, .data = {{ .v0 = {{ .f0 = pos }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Option__Int el_rt_str_find_sub(ElStrView v, ElStrView needle, int64_t from) {{\n    int64_t pos = el_str_view_find_sub_raw(v, needle, from);\n    if (pos < 0) return (El_Option__Int){{ .tag = 1 }};\n    return (El_Option__Int){{ .tag = 0, .data = {{ .v0 = {{ .f0 = pos }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Option__Int el_rt_str_rfind_byte(ElStrView v, int64_t byte) {{\n    int64_t pos = el_str_view_rfind_byte_raw(v, byte);\n    if (pos < 0) return (El_Option__Int){{ .tag = 1 }};\n    return (El_Option__Int){{ .tag = 0, .data = {{ .v0 = {{ .f0 = pos }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Option__Int el_rt_str_rfind_sub(ElStrView v, ElStrView needle) {{\n    int64_t pos = el_str_view_rfind_sub_raw(v, needle);\n    if (pos < 0) return (El_Option__Int){{ .tag = 1 }};\n    return (El_Option__Int){{ .tag = 0, .data = {{ .v0 = {{ .f0 = pos }} }} }};\n}}"
            )
            .unwrap();
        }
        if self.has_result(&Type::Int, &Type::String) {
            writeln!(
                self.out,
                "static inline El_Result__Int__String el_rt_int_parse(ElStrView s) {{\n    int64_t v = 0;\n    if (el_parse_int_raw(s, &v)) return (El_Result__Int__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = v }} }} }};\n    return (El_Result__Int__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = el_string_from_cstr(\"invalid Int\") }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__Int__String el_rt_int_parse_hex(ElStrView s) {{\n    int64_t v = 0;\n    if (el_parse_hex_raw(s, &v)) return (El_Result__Int__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = v }} }} }};\n    return (El_Result__Int__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = el_string_from_cstr(\"invalid hex Int\") }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__Int__String el_rt_int_parse_radix(ElStrView s, int64_t radix) {{\n    int64_t v = 0;\n    if (el_parse_int_radix_raw(s, radix, &v)) return (El_Result__Int__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = v }} }} }};\n    return (El_Result__Int__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = el_string_from_cstr(\"invalid radix Int\") }} }} }};\n}}"
            )
            .unwrap();
        }
        if self.has_result(&Type::U64, &Type::String) {
            writeln!(
                self.out,
                "static inline El_Result__U64__String el_rt_u64_parse(ElStrView s) {{\n    uint64_t v = 0;\n    if (el_parse_u64_raw(s, &v)) return (El_Result__U64__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = v }} }} }};\n    return (El_Result__U64__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = el_string_from_cstr(\"invalid U64\") }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__U64__String el_rt_u64_parse_hex(ElStrView s) {{\n    uint64_t v = 0;\n    if (el_parse_u64_hex_raw(s, &v)) return (El_Result__U64__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = v }} }} }};\n    return (El_Result__U64__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = el_string_from_cstr(\"invalid hex U64\") }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__U64__String el_rt_u64_parse_radix(ElStrView s, int64_t radix) {{\n    uint64_t v = 0;\n    if (el_parse_u64_radix_raw(s, radix, UINT64_MAX, &v)) return (El_Result__U64__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = v }} }} }};\n    return (El_Result__U64__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = el_string_from_cstr(\"invalid radix U64\") }} }} }};\n}}"
            )
            .unwrap();
        }
        if self.has_option(&Type::String) {
            writeln!(
                self.out,
                "static inline El_Option__String el_rt_io_read_line(void) {{\n    ElString line = {{ NULL, 0, 0 }};\n    if (el_io_read_line_raw(&line)) return (El_Option__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = line }} }} }};\n    return (El_Option__String){{ .tag = 1 }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Option__String el_rt_os_env_get(ElStrView name) {{\n    ElString val = {{ NULL, 0, 0 }};\n    if (el_os_env_get_raw(name, &val)) return (El_Option__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = val }} }} }};\n    return (El_Option__String){{ .tag = 1 }};\n}}"
            )
            .unwrap();
        }
        if self.has_result(&Type::Float, &Type::String) {
            writeln!(
                self.out,
                "static inline El_Result__Float__String el_rt_float_parse(ElStrView s) {{\n    double v = 0.0;\n    if (el_parse_float_raw(s, &v)) return (El_Result__Float__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = v }} }} }};\n    return (El_Result__Float__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = el_string_from_cstr(\"invalid Float\") }} }} }};\n}}"
            )
            .unwrap();
        }
        if self.has_result(&Type::String, &Type::String) {
            writeln!(
                self.out,
                "static inline El_Result__String__String el_rt_fs_read_file(ElStrView path) {{\n    ElString content = {{ NULL, 0, 0 }};\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_fs_read_raw(path, &content, &err)) return (El_Result__String__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = content }} }} }};\n    return (El_Result__String__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__String__String el_rt_io_read_all_stdin(void) {{\n    ElString content = {{ NULL, 0, 0 }};\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_io_read_all_stdin_raw(&content, &err)) return (El_Result__String__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = content }} }} }};\n    return (El_Result__String__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__String__String el_rt_fs_canonicalize(ElStrView path) {{\n    ElString res = {{ NULL, 0, 0 }};\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_fs_canonicalize_raw(path, &res, &err)) return (El_Result__String__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = res }} }} }};\n    return (El_Result__String__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__String__String el_rt_os_cwd(void) {{\n    ElString res = {{ NULL, 0, 0 }};\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_os_cwd_raw(&res, &err)) return (El_Result__String__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = res }} }} }};\n    return (El_Result__String__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
        }
        if self.has_result(&Type::Nil, &Type::String) {
            writeln!(
                self.out,
                "static inline El_Result__Nil__String el_rt_fs_write_file(ElStrView path, ElStrView content) {{\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_fs_write_raw(path, content, &err)) return (El_Result__Nil__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = el_nil() }} }} }};\n    return (El_Result__Nil__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__Nil__String el_rt_fs_read_file_into(ElStrView path, ElString* buf) {{\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_fs_read_into_raw(path, buf, &err)) return (El_Result__Nil__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = el_nil() }} }} }};\n    return (El_Result__Nil__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__Nil__String el_rt_fs_mkdir(ElStrView path) {{\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_fs_mkdir_raw(path, &err)) return (El_Result__Nil__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = el_nil() }} }} }};\n    return (El_Result__Nil__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__Nil__String el_rt_fs_mkdir_all(ElStrView path) {{\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_fs_mkdir_all_raw(path, &err)) return (El_Result__Nil__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = el_nil() }} }} }};\n    return (El_Result__Nil__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__Nil__String el_rt_fs_remove(ElStrView path) {{\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_fs_remove_raw(path, &err)) return (El_Result__Nil__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = el_nil() }} }} }};\n    return (El_Result__Nil__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__Nil__String el_rt_fs_remove_all(ElStrView path) {{\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_fs_remove_all_raw(path, &err)) return (El_Result__Nil__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = el_nil() }} }} }};\n    return (El_Result__Nil__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__Nil__String el_rt_fs_rename(ElStrView from, ElStrView to) {{\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_fs_rename_raw(from, to, &err)) return (El_Result__Nil__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = el_nil() }} }} }};\n    return (El_Result__Nil__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Result__Nil__String el_rt_fs_append_file(ElStrView path, ElStrView content) {{\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_fs_append_raw(path, content, &err)) return (El_Result__Nil__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = el_nil() }} }} }};\n    return (El_Result__Nil__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
        }
        if self.has_vec(&Type::String) {
            writeln!(
                self.out,
                "static inline El_Vec__String el_rt_str_split(ElStrView s, ElStrView sep) {{\n    El_Vec__String out = El_Vec__String_new();\n    if (sep.len == 0) {{\n        El_Vec__String_push(&out, el_str_view_to_string(s));\n        return out;\n    }}\n    int64_t start = 0;\n    int64_t i = 0;\n    while (i + sep.len <= s.len) {{\n        if (memcmp(s.data + i, sep.data, (size_t)sep.len) == 0) {{\n            ElStrView part = {{ i > start ? s.data + start : NULL, i - start }};\n            El_Vec__String_push(&out, el_str_view_to_string(part));\n            i += sep.len;\n            start = i;\n        }} else {{\n            i++;\n        }}\n    }}\n    ElStrView last = {{ s.len > start ? s.data + start : NULL, s.len - start }};\n    El_Vec__String_push(&out, el_str_view_to_string(last));\n    return out;\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Vec__String el_rt_str_lines(ElStrView s) {{\n    El_Vec__String out = El_Vec__String_new();\n    int64_t start = 0;\n    for (int64_t i = 0; i < s.len; i++) {{\n        if (s.data[i] == '\\n') {{\n            int64_t end = i;\n            if (end > start && s.data[end - 1] == '\\r') end--;\n            ElStrView part = {{ end > start ? s.data + start : NULL, end - start }};\n            El_Vec__String_push(&out, el_str_view_to_string(part));\n            start = i + 1;\n        }}\n    }}\n    if (start < s.len) {{\n        int64_t end = s.len;\n        if (end > start && s.data[end - 1] == '\\r') end--;\n        ElStrView part = {{ end > start ? s.data + start : NULL, end - start }};\n        El_Vec__String_push(&out, el_str_view_to_string(part));\n    }}\n    return out;\n}}"
            )
            .unwrap();
            writeln!(
                self.out,
                "static inline El_Vec__String el_rt_os_args(void) {{\n    El_Vec__String out = El_Vec__String_new();\n    for (int i = 0; i < el_argc; i++) {{\n        El_Vec__String_push(&out, el_string_from_cstr(el_argv[i]));\n    }}\n    return out;\n}}"
            )
            .unwrap();
        }
        if self.has_result(&Type::Int, &Type::String)
            && self
                .value_type_set
                .contains(&Type::Slice(Box::new(Type::String)))
        {
            writeln!(
                self.out,
                "static inline El_Result__Int__String el_rt_os_exec(ElStrView cmd, El_Slice__String args) {{\n    int64_t code = 0;\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_os_exec_raw(cmd, args.data, (size_t)args.len, &code, &err)) return (El_Result__Int__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = code }} }} }};\n    return (El_Result__Int__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
        }
        if self.has_vec(&Type::String)
            && self.has_result(&Type::Vec(Box::new(Type::String)), &Type::String)
        {
            writeln!(
                self.out,
                "static inline El_Result__Vec__String__String el_rt_fs_list_dir(ElStrView path) {{\n    char stack_buf[512];\n    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));\n    if (!p) return (El_Result__Vec__String__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = el_string_from_cstr(\"path contains null byte\") }} }} }};\n    DIR* d = opendir(p);\n    if (p != stack_buf) free(p);\n    if (!d) return (El_Result__Vec__String__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = el_string_from_cstr(strerror(errno)) }} }} }};\n    El_Vec__String entries = El_Vec__String_new();\n    struct dirent* ent;\n    while ((ent = readdir(d)) != NULL) {{\n        if (strcmp(ent->d_name, \".\") == 0 || strcmp(ent->d_name, \"..\") == 0) continue;\n        El_Vec__String_push(&entries, el_string_from_cstr(ent->d_name));\n    }}\n    closedir(d);\n    return (El_Result__Vec__String__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = entries }} }} }};\n}}"
            )
            .unwrap();
        }
        let dir_ent = Type::Adt {
            name: "DirEntry".into(),
            args: vec![],
        };
        if self.has_vec(&dir_ent)
            && self.has_result(&Type::Vec(Box::new(dir_ent.clone())), &Type::String)
        {
            writeln!(
                self.out,
                "static inline El_Result__Vec__DirEntry__String el_rt_fs_read_dir(ElStrView path) {{\n    char stack_buf[512];\n    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));\n    if (!p) return (El_Result__Vec__DirEntry__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = el_string_from_cstr(\"path contains null byte\") }} }} }};\n    DIR* d = opendir(p);\n    if (!d) {{\n        if (p != stack_buf) free(p);\n        return (El_Result__Vec__DirEntry__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = el_string_from_cstr(strerror(errno)) }} }} }};\n    }}\n    El_Vec__DirEntry entries = El_Vec__DirEntry_new();\n    struct dirent* ent;\n    while ((ent = readdir(d)) != NULL) {{\n        if (strcmp(ent->d_name, \".\") == 0 || strcmp(ent->d_name, \"..\") == 0) continue;\n        bool is_d = el_dirent_is_dir(p, (size_t)path.len, ent);\n        El_DirEntry item = {{ .f0 = el_string_from_cstr(ent->d_name), .f1 = is_d }};\n        El_Vec__DirEntry_push(&entries, item);\n    }}\n    closedir(d);\n    if (p != stack_buf) free(p);\n    return (El_Result__Vec__DirEntry__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = entries }} }} }};\n}}"
            )
            .unwrap();
        }
        if self
            .value_type_set
            .contains(&Type::Slice(Box::new(Type::String)))
        {
            writeln!(
                self.out,
                "static inline ElString el_rt_str_join(El_Slice__String s, ElStrView sep) {{\n    return el_str_join_raw(s.data, (size_t)s.len, sep);\n}}"
            )
            .unwrap();
        }
        let cmd_out = Type::Adt {
            name: "CmdOutput".into(),
            args: vec![],
        };
        if self.value_type_set.contains(&cmd_out)
            && self.has_result(&cmd_out, &Type::String)
            && self
                .value_type_set
                .contains(&Type::Slice(Box::new(Type::String)))
        {
            writeln!(
                self.out,
                "static inline El_Result__CmdOutput__String el_rt_os_exec_capture(ElStrView cmd, El_Slice__String args) {{\n    int64_t code = 0;\n    ElString out = {{ NULL, 0, 0 }};\n    ElString err_out = {{ NULL, 0, 0 }};\n    ElString err = {{ NULL, 0, 0 }};\n    if (el_os_exec_capture_raw(cmd, args.data, (size_t)args.len, &code, &out, &err_out, &err)) {{\n        El_CmdOutput item = {{ .f0 = code, .f1 = out, .f2 = err_out }};\n        return (El_Result__CmdOutput__String){{ .tag = 0, .data = {{ .v0 = {{ .f0 = item }} }} }};\n    }}\n    return (El_Result__CmdOutput__String){{ .tag = 1, .data = {{ .v1 = {{ .f0 = err }} }} }};\n}}"
            )
            .unwrap();
        }
    }

    fn c_drop_stmt(&self, ty: &Type, ptr_expr: &str) -> String {
        match ty {
            Type::Int
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::Float
            | Type::F32
            | Type::Bool
            | Type::Nil
            | Type::Never
            | Type::StrView
            | Type::Slice(_)
            | Type::Handle(_)
            | Type::ArenaRef(_)
            | Type::ArenaSlice(_)
            | Type::ArenaStr
            | Type::ArenaMark
            | Type::Fn { .. } => String::new(),
            Type::String => format!("el_string_drop({})", ptr_expr),
            Type::Arena => format!("el_arena_drop({})", ptr_expr),
            Type::WaitGroup => format!("el_wg_drop({})", ptr_expr),
            Type::Vec(_)
            | Type::Array(_, _)
            | Type::Box(_)
            | Type::Map(_, _)
            | Type::Pool(_)
            | Type::Mutex(_)
            | Type::Thread(_)
            | Type::Chan(_)
            | Type::OwnedFn { .. }
            | Type::Adt { .. } => {
                format!("{}_drop({})", c_type_name(ty), ptr_expr)
            }
            Type::Param(_) | Type::Var(_) => unreachable!(),
        }
    }

    fn c_debug_into_stmt(&self, ty: &Type, out_ptr: &str, val_ptr: &str) -> String {
        match ty {
            Type::Int => format!("el_debug_append_int({}, *({}))", out_ptr, val_ptr),
            Type::I8 | Type::I16 | Type::I32 => {
                format!("el_debug_append_int({}, (int64_t)(*({})))", out_ptr, val_ptr)
            }
            Type::U8 | Type::U16 | Type::U32 | Type::U64 => {
                format!("el_debug_append_u64({}, (uint64_t)(*({})))", out_ptr, val_ptr)
            }
            Type::Float => format!("el_debug_append_float({}, *({}))", out_ptr, val_ptr),
            Type::F32 => format!("el_debug_append_f32({}, *({}))", out_ptr, val_ptr),
            Type::Bool => format!("el_debug_append_bool({}, *({}))", out_ptr, val_ptr),
            Type::Nil | Type::Never => format!("el_debug_append_nil({})", out_ptr),
            Type::String => format!("el_debug_append_string({}, {})", out_ptr, val_ptr),
            Type::StrView => format!("el_str_view_debug_into({}, {})", out_ptr, val_ptr),
            Type::Arena => format!("el_arena_debug_into({}, {})", out_ptr, val_ptr),
            Type::ArenaStr => format!("el_arena_str_debug_into({}, {})", out_ptr, val_ptr),
            Type::ArenaMark => format!("el_arena_mark_debug_into({}, {})", out_ptr, val_ptr),
            Type::WaitGroup => format!("el_string_push_cstr({}, \"<WaitGroup>\")", out_ptr),
            Type::Vec(_)
            | Type::Slice(_)
            | Type::Array(_, _)
            | Type::Box(_)
            | Type::Map(_, _)
            | Type::Pool(_)
            | Type::Handle(_)
            | Type::ArenaRef(_)
            | Type::ArenaSlice(_)
            | Type::Mutex(_)
            | Type::Thread(_)
            | Type::Chan(_)
            | Type::Fn { .. }
            | Type::OwnedFn { .. }
            | Type::Adt { .. } => {
                format!("{}_debug_into({}, {})", c_type_name(ty), out_ptr, val_ptr)
            }
            Type::Param(_) | Type::Var(_) => unreachable!(),
        }
    }

    fn c_debug_expr(&self, ty: &Type, val_ptr: &str) -> String {
        match ty {
            Type::Int => format!("el_debug_int({})", val_ptr),
            Type::I8 | Type::I16 | Type::I32 => {
                format!("el_int_to_string((int64_t)(*({})))", val_ptr)
            }
            Type::U8 | Type::U16 | Type::U32 | Type::U64 => {
                format!("el_u64_to_string((uint64_t)(*({})))", val_ptr)
            }
            Type::Float => format!("el_debug_float({})", val_ptr),
            Type::F32 => format!("el_debug_f32({})", val_ptr),
            Type::Bool => format!("el_debug_bool({})", val_ptr),
            Type::Nil | Type::Never => format!("el_debug_nil({})", val_ptr),
            Type::String => format!("el_debug_string({})", val_ptr),
            Type::StrView => format!("el_str_view_debug({})", val_ptr),
            Type::Arena => format!("el_arena_debug({})", val_ptr),
            Type::ArenaStr => format!("el_arena_str_debug({})", val_ptr),
            Type::ArenaMark => format!("el_arena_mark_debug({})", val_ptr),
            Type::WaitGroup => format!("el_debug_wg({})", val_ptr),
            Type::Vec(_)
            | Type::Slice(_)
            | Type::Array(_, _)
            | Type::Box(_)
            | Type::Map(_, _)
            | Type::Pool(_)
            | Type::Handle(_)
            | Type::ArenaRef(_)
            | Type::ArenaSlice(_)
            | Type::Mutex(_)
            | Type::Thread(_)
            | Type::Chan(_)
            | Type::Fn { .. }
            | Type::OwnedFn { .. }
            | Type::Adt { .. } => {
                format!("{}_debug({})", c_type_name(ty), val_ptr)
            }
            Type::Param(_) | Type::Var(_) => unreachable!(),
        }
    }

    fn c_clone_expr(&self, ty: &Type, ptr_expr: &str) -> String {
        match ty {
            Type::Int
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::Float
            | Type::F32
            | Type::Bool
            | Type::Nil
            | Type::Never
            | Type::StrView
            | Type::Slice(_)
            | Type::Handle(_)
            | Type::ArenaRef(_)
            | Type::ArenaSlice(_)
            | Type::ArenaStr
            | Type::ArenaMark
            | Type::Fn { .. } => format!("(*({}))", ptr_expr),
            Type::String => format!("el_string_clone({})", ptr_expr),
            Type::Arena => format!("el_arena_clone({})", ptr_expr),
            Type::WaitGroup => format!("el_wg_clone({})", ptr_expr),
            Type::Vec(_)
            | Type::Array(_, _)
            | Type::Box(_)
            | Type::Map(_, _)
            | Type::Pool(_)
            | Type::Mutex(_)
            | Type::Thread(_)
            | Type::Chan(_)
            | Type::OwnedFn { .. }
            | Type::Adt { .. } => {
                format!("{}_clone({})", c_type_name(ty), ptr_expr)
            }
            Type::Param(_) | Type::Var(_) => unreachable!(),
        }
    }

    fn fn_signature(&self, f: &MonoFn) -> String {
        let ret = c_type_name(&f.ret_type);
        let params = if f.params.is_empty() {
            "void".to_string()
        } else {
            f.params
                .iter()
                .map(|p| {
                    let cty = c_type_name(&p.ty);
                    match p.mode {
                        ParamMode::Owned => format!("{} v_{}", cty, p.id.0),
                        ParamMode::Ref => format!("const {}* v_{}", cty, p.id.0),
                        ParamMode::Mut => format!("{}* v_{}", cty, p.id.0),
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!("static {} {}({})", ret, f.c_name, params)
    }

    fn emit_spawn_fn(&mut self, sp: &crate::mono::MonoSpawn) {
        self.last_line = None;
        let mut head = String::new();
        self.emit_line_directive(sp.body.span, &mut head);
        self.out.push_str(&head);
        writeln!(self.out, "static void* {}_entry(void* raw) {{", sp.c_name).unwrap();
        let mut body_buf = String::new();
        let thread_ty = Type::Thread(Box::new(sp.ret_type.clone()));
        let tname = c_type_name(&thread_ty);
        writeln!(body_buf, "    {}_arg* __arg = ({}_arg*)raw;", sp.c_name, sp.c_name).unwrap();
        writeln!(body_buf, "    {}_State* __state = __arg->state;", tname).unwrap();
        for (i, cap) in sp.captures.iter().enumerate() {
            let cty = c_type_name(&cap.ty);
            match cap.capture_mode {
                CaptureMode::Copy | CaptureMode::Move => {
                    writeln!(body_buf, "    {} v_{} = __arg->cap_{};", cty, cap.inner_id.0, i)
                        .unwrap();
                    if cap.capture_mode == CaptureMode::Move
                        && sp.drop_flag_vars.contains(&cap.inner_id)
                    {
                        writeln!(body_buf, "    bool v_{}__moved = false;", cap.inner_id.0)
                            .unwrap();
                    }
                }
                CaptureMode::Ref => {
                    writeln!(
                        body_buf,
                        "    const {}* v_{} = __arg->cap_{};",
                        cty, cap.inner_id.0, i
                    )
                    .unwrap();
                }
            }
        }
        writeln!(body_buf, "    free(__arg);").unwrap();

        let tail_expr = self.emit_block_contents(
            &sp.body,
            &sp.drop_flag_vars,
            Some("__state->result"),
            &mut body_buf,
            1,
        );
        if !block_diverges(&sp.body) {
            if sp.ret_type != Type::Nil && sp.ret_type != Type::Never {
                writeln!(body_buf, "    __state->result = {};", tail_expr).unwrap();
            } else {
                let _ = tail_expr;
                writeln!(body_buf, "    __state->result = el_nil();").unwrap();
            }
            self.emit_drops(
                &sp.capture_end_drops,
                &sp.drop_flag_vars,
                Some("__state->result"),
                &mut body_buf,
                1,
            );
        }
        writeln!(body_buf, "    return NULL;").unwrap();

        self.out.push_str(&body_buf);
        self.out.push_str("}\n\n");
    }

    fn closure_fn_signature(&self, cl: &crate::mono::MonoClosure) -> String {
        let ret = c_type_name(&cl.ret_type);
        let mut params = vec!["void* __raw_env".to_string()];
        for p in &cl.params {
            let cty = c_type_name(&p.ty);
            params.push(match p.mode {
                ParamMode::Owned => format!("{} v_{}", cty, p.id.0),
                ParamMode::Ref => format!("const {}* v_{}", cty, p.id.0),
                ParamMode::Mut => format!("{}* v_{}", cty, p.id.0),
            });
        }
        format!("static {} {}({})", ret, cl.c_name, params.join(", "))
    }

    fn emit_closure_drop_uncalled(&mut self, cl: &crate::mono::MonoClosure) {
        if !cl
            .captures
            .iter()
            .any(|c| c.capture_mode == ClosureCaptureMode::Move)
        {
            return;
        }
        writeln!(
            self.out,
            "static inline void {}_drop_uncalled(void* __raw_env) {{",
            cl.c_name
        )
        .unwrap();
        writeln!(
            self.out,
            "    {}_env* __env = ({}_env*)__raw_env;\n    (void)__env;",
            cl.c_name, cl.c_name
        )
        .unwrap();
        for (i, cap) in cl.captures.iter().enumerate().rev() {
            if cap.capture_mode == ClosureCaptureMode::Move {
                let dstmt = self.c_drop_stmt(&cap.ty, &format!("&__env->cap_{}", i));
                if !dstmt.is_empty() {
                    writeln!(self.out, "    {};", dstmt).unwrap();
                }
            }
        }
        writeln!(self.out, "}}\n").unwrap();
    }

    fn emit_closure_fn(&mut self, cl: &crate::mono::MonoClosure) {
        self.last_line = None;
        let mut head = String::new();
        self.emit_line_directive(cl.body.span, &mut head);
        self.out.push_str(&head);
        writeln!(self.out, "{} {{", self.closure_fn_signature(cl)).unwrap();
        let mut body_buf = String::new();

        if cl.captures.is_empty() {
            writeln!(body_buf, "    (void)__raw_env;").unwrap();
        } else {
            writeln!(body_buf, "    {}_env* __env = ({}_env*)__raw_env;", cl.c_name, cl.c_name)
                .unwrap();
            for (i, cap) in cl.captures.iter().enumerate() {
                let cty = c_type_name(&cap.ty);
                match cap.capture_mode {
                    ClosureCaptureMode::Ref => {
                        writeln!(
                            body_buf,
                            "    const {}* v_{} = __env->cap_{};",
                            cty, cap.inner_id.0, i
                        )
                        .unwrap();
                    }
                    ClosureCaptureMode::Mut => {
                        writeln!(
                            body_buf,
                            "    {}* v_{} = __env->cap_{};",
                            cty, cap.inner_id.0, i
                        )
                        .unwrap();
                    }
                    ClosureCaptureMode::Move => {
                        writeln!(
                            body_buf,
                            "    {} v_{} = __env->cap_{};",
                            cty, cap.inner_id.0, i
                        )
                        .unwrap();
                        if cl.drop_flag_vars.contains(&cap.inner_id) {
                            writeln!(body_buf, "    bool v_{}__moved = false;", cap.inner_id.0)
                                .unwrap();
                        }
                    }
                }
            }
        }

        for p in &cl.params {
            if p.mode == ParamMode::Owned && cl.drop_flag_vars.contains(&p.id) {
                writeln!(body_buf, "    bool v_{}__moved = false;", p.id.0).unwrap();
            }
        }

        let tail_expr =
            self.emit_block_contents(&cl.body, &cl.drop_flag_vars, None, &mut body_buf, 1);

        if block_diverges(&cl.body) {
            if cl.ret_type == Type::Nil || cl.ret_type == Type::Never {
                writeln!(body_buf, "    return el_nil();").unwrap();
            } else {
                writeln!(
                    body_buf,
                    "    {} __fn_ret = {{0}};\n    return __fn_ret;",
                    c_type_name(&cl.ret_type)
                )
                .unwrap();
            }
        } else if cl.ret_type != Type::Nil && cl.ret_type != Type::Never {
            writeln!(
                body_buf,
                "    {} __fn_ret = {};",
                c_type_name(&cl.ret_type),
                tail_expr
            )
            .unwrap();
            self.emit_drops(&cl.param_end_drops, &cl.drop_flag_vars, None, &mut body_buf, 1);
            writeln!(body_buf, "    return __fn_ret;").unwrap();
        } else {
            let _ = tail_expr;
            self.emit_drops(&cl.param_end_drops, &cl.drop_flag_vars, None, &mut body_buf, 1);
            writeln!(body_buf, "    return el_nil();").unwrap();
        }

        self.out.push_str(&body_buf);
        self.out.push_str("}\n\n");
    }

    fn owned_closure_fn_signature(&self, oc: &crate::mono::MonoOwnedClosure) -> String {
        let ret = c_type_name(&oc.ret_type);
        let mut params = vec!["void* __raw_env".to_string()];
        for p in &oc.params {
            let cty = c_type_name(&p.ty);
            params.push(match p.mode {
                ParamMode::Owned => format!("{} v_{}", cty, p.id.0),
                ParamMode::Ref => format!("const {}* v_{}", cty, p.id.0),
                ParamMode::Mut => format!("{}* v_{}", cty, p.id.0),
            });
        }
        format!("static {} {}({})", ret, oc.c_name, params.join(", "))
    }

    fn emit_owned_closure_drop_env(&mut self, oc: &crate::mono::MonoOwnedClosure) {
        if oc.captures.is_empty() {
            return;
        }
        writeln!(
            self.out,
            "static void {}_drop_env(void* __raw_env) {{",
            oc.c_name
        )
        .unwrap();
        writeln!(
            self.out,
            "    {}_env* __env = ({}_env*)__raw_env;\n    (void)__env;",
            oc.c_name, oc.c_name
        )
        .unwrap();
        for (i, cap) in oc.captures.iter().enumerate().rev() {
            let dstmt = self.c_drop_stmt(&cap.ty, &format!("&__env->cap_{}", i));
            if !dstmt.is_empty() {
                writeln!(self.out, "    {};", dstmt).unwrap();
            }
        }
        writeln!(self.out, "    free(__env);\n}}\n").unwrap();
    }

    fn emit_owned_closure_clone_env(&mut self, oc: &crate::mono::MonoOwnedClosure) {
        if oc.captures.is_empty() || !oc.clonable {
            return;
        }
        writeln!(
            self.out,
            "static void* {}_clone_env(const void* __raw_env) {{",
            oc.c_name
        )
        .unwrap();
        writeln!(
            self.out,
            "    const {}_env* __src = (const {}_env*)__raw_env;\n    (void)__src;",
            oc.c_name, oc.c_name
        )
        .unwrap();
        writeln!(
            self.out,
            "    {}_env* __dst = ({}_env*)malloc(sizeof({}_env));",
            oc.c_name, oc.c_name, oc.c_name
        )
        .unwrap();
        writeln!(self.out, "    if (!__dst) el_panic(\"out of memory\");").unwrap();
        for (i, cap) in oc.captures.iter().enumerate() {
            let cexpr = self.c_clone_expr(&cap.ty, &format!("&__src->cap_{}", i));
            writeln!(self.out, "    __dst->cap_{} = {};", i, cexpr).unwrap();
        }
        writeln!(self.out, "    return __dst;\n}}\n").unwrap();
    }

    fn emit_owned_closure_fn(&mut self, oc: &crate::mono::MonoOwnedClosure) {
        self.last_line = None;
        let mut head = String::new();
        self.emit_line_directive(oc.body.span, &mut head);
        self.out.push_str(&head);
        writeln!(self.out, "{} {{", self.owned_closure_fn_signature(oc)).unwrap();
        let mut body_buf = String::new();

        if oc.captures.is_empty() {
            writeln!(body_buf, "    (void)__raw_env;").unwrap();
        } else {
            writeln!(
                body_buf,
                "    {}_env* __env = ({}_env*)__raw_env;",
                oc.c_name, oc.c_name
            )
            .unwrap();
            for (i, cap) in oc.captures.iter().enumerate() {
                let cty = c_type_name(&cap.ty);
                if cap.mutable {
                    writeln!(
                        body_buf,
                        "    {}* v_{} = &__env->cap_{};",
                        cty, cap.inner_id.0, i
                    )
                    .unwrap();
                } else {
                    writeln!(
                        body_buf,
                        "    const {}* v_{} = &__env->cap_{};",
                        cty, cap.inner_id.0, i
                    )
                    .unwrap();
                }
                writeln!(body_buf, "    (void)v_{};", cap.inner_id.0).unwrap();
            }
        }

        for p in &oc.params {
            if p.mode == ParamMode::Owned && oc.drop_flag_vars.contains(&p.id) {
                writeln!(body_buf, "    bool v_{}__moved = false;", p.id.0).unwrap();
            }
        }

        let tail_expr =
            self.emit_block_contents(&oc.body, &oc.drop_flag_vars, None, &mut body_buf, 1);

        if block_diverges(&oc.body) {
            if oc.ret_type == Type::Nil || oc.ret_type == Type::Never {
                writeln!(body_buf, "    return el_nil();").unwrap();
            } else {
                writeln!(
                    body_buf,
                    "    {} __fn_ret = {{0}};\n    return __fn_ret;",
                    c_type_name(&oc.ret_type)
                )
                .unwrap();
            }
        } else if oc.ret_type != Type::Nil && oc.ret_type != Type::Never {
            writeln!(
                body_buf,
                "    {} __fn_ret = {};",
                c_type_name(&oc.ret_type),
                tail_expr
            )
            .unwrap();
            self.emit_drops(&oc.param_end_drops, &oc.drop_flag_vars, None, &mut body_buf, 1);
            writeln!(body_buf, "    return __fn_ret;").unwrap();
        } else {
            let _ = tail_expr;
            self.emit_drops(&oc.param_end_drops, &oc.drop_flag_vars, None, &mut body_buf, 1);
            writeln!(body_buf, "    return el_nil();").unwrap();
        }

        self.out.push_str(&body_buf);
        self.out.push_str("}\n\n");
    }

    fn emit_fn(&mut self, f: &MonoFn) {
        self.last_line = None;
        let mut head = String::new();
        self.emit_line_directive(f.span, &mut head);
        self.out.push_str(&head);
        writeln!(self.out, "{} {{", self.fn_signature(f)).unwrap();
        let mut body_buf = String::new();

        for p in &f.params {
            if p.mode == ParamMode::Owned && f.drop_flag_vars.contains(&p.id) {
                writeln!(body_buf, "    bool v_{}__moved = false;", p.id.0).unwrap();
            }
        }

        let tail_expr =
            self.emit_block_contents(&f.body, &f.drop_flag_vars, None, &mut body_buf, 1);

        if block_diverges(&f.body) {
            if f.ret_type == Type::Nil || f.ret_type == Type::Never {
                writeln!(body_buf, "    return el_nil();").unwrap();
            } else {
                writeln!(
                    body_buf,
                    "    {} __fn_ret = {{0}};\n    return __fn_ret;",
                    c_type_name(&f.ret_type)
                )
                .unwrap();
            }
        } else if f.ret_type != Type::Nil && f.ret_type != Type::Never {
            writeln!(body_buf, "    {} __fn_ret = {};", c_type_name(&f.ret_type), tail_expr)
                .unwrap();
            self.emit_drops(&f.param_end_drops, &f.drop_flag_vars, None, &mut body_buf, 1);
            writeln!(body_buf, "    return __fn_ret;").unwrap();
        } else {
            let _ = tail_expr;
            self.emit_drops(&f.param_end_drops, &f.drop_flag_vars, None, &mut body_buf, 1);
            writeln!(body_buf, "    return el_nil();").unwrap();
        }

        self.out.push_str(&body_buf);
        self.out.push_str("}\n\n");
    }

    fn indent(buf: &mut String, depth: usize) {
        for _ in 0..depth {
            buf.push_str("    ");
        }
    }

    fn emit_active_temp_drops(&self, buf: &mut String, depth: usize) {
        for (tname, tty) in self.active_temps.iter().rev() {
            let d = self.c_drop_stmt(tty, &format!("&{}", tname));
            if !d.is_empty() {
                Self::indent(buf, depth);
                writeln!(buf, "{};", d).unwrap();
            }
        }
    }

    fn emit_drops(
        &mut self,
        drops: &[DropTarget],
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
    ) {
        for d in drops {
            match &d.kind {
                DropKind::Var => {
                    if self.prog.env.is_copy(&d.ty) {
                        continue;
                    }
                    let stmt = self.c_drop_stmt(&d.ty, &format!("&v_{}", d.id.0));
                    if stmt.is_empty() {
                        continue;
                    }
                    Self::indent(buf, depth);
                    if drop_flags.contains(&d.id) {
                        writeln!(buf, "if (!v_{}__moved) {{ {}; }}", d.id.0, stmt).unwrap();
                    } else {
                        writeln!(buf, "{};", stmt).unwrap();
                    }
                }
                DropKind::OwnedVecSlice { idx_id, elem_ty } => {
                    if self.prog.env.is_copy(&d.ty) {
                        continue;
                    }
                    let elem_drop = if self.prog.env.is_copy(elem_ty) {
                        String::new()
                    } else {
                        self.c_drop_stmt(elem_ty, &format!("&v_{}.data[__el_k]", d.id.0))
                    };
                    Self::indent(buf, depth);
                    if elem_drop.is_empty() {
                        writeln!(
                            buf,
                            "free(v_{}.data); v_{}.data = NULL; v_{}.len = 0; v_{}.cap = 0;",
                            d.id.0, d.id.0, d.id.0, d.id.0
                        )
                        .unwrap();
                    } else {
                        writeln!(
                            buf,
                            "{{ for (size_t __el_k = v_{}; __el_k < v_{}.len; __el_k++) {{ {}; }} free(v_{}.data); v_{}.data = NULL; v_{}.len = 0; v_{}.cap = 0; }}",
                            idx_id.0, d.id.0, elem_drop, d.id.0, d.id.0, d.id.0, d.id.0
                        )
                        .unwrap();
                    }
                }
                DropKind::Defer { expr, drop_result } => {
                    Self::indent(buf, depth);
                    writeln!(buf, "{{").unwrap();
                    let val = self.emit_expr(expr, drop_flags, ret_sink, buf, depth + 1);
                    if !expr_diverges(expr) {
                        let should_drop = (*drop_result || !self.prog.env.is_copy(&expr.ty))
                            && !self.prog.env.is_copy(&expr.ty);
                        if should_drop {
                            let tmp = self.fresh_tmp();
                            Self::indent(buf, depth + 1);
                            writeln!(buf, "{} {} = {};", c_type_name(&expr.ty), tmp, val).unwrap();
                            let dstmt = self.c_drop_stmt(&expr.ty, &format!("&{}", tmp));
                            if !dstmt.is_empty() {
                                Self::indent(buf, depth + 1);
                                writeln!(buf, "{};", dstmt).unwrap();
                            }
                        } else {
                            Self::indent(buf, depth + 1);
                            writeln!(buf, "(void)({});", val).unwrap();
                        }
                    }
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                }
            }
        }
    }

    fn int_op_suffix(ty: &Type) -> Option<&'static str> {
        match ty {
            Type::I8 => Some("i8"),
            Type::I16 => Some("i16"),
            Type::I32 => Some("i32"),
            Type::Int => Some("i64"),
            Type::U8 => Some("u8"),
            Type::U16 => Some("u16"),
            Type::U32 => Some("u32"),
            Type::U64 => Some("u64"),
            _ => None,
        }
    }

    fn expr_int_range(&self, expr: &CheckedExpr) -> Option<(i128, i128)> {
        match &expr.kind {
            CheckedExprKind::Int(v) => Some((*v, *v)),
            CheckedExprKind::Var { id, .. } => self.proven_ranges.get(id).copied(),
            CheckedExprKind::Unary {
                op: UnaryOp::Neg,
                expr: inner,
            } => {
                let (lo, hi) = self.expr_int_range(inner)?;
                let nlo = hi.checked_neg()?;
                let nhi = lo.checked_neg()?;
                let (tmin, tmax) = expr.ty.int_range()?;
                if nlo >= tmin && nhi <= tmax {
                    Some((nlo, nhi))
                } else {
                    None
                }
            }
            CheckedExprKind::Binary { op, lhs, rhs, .. } if expr.ty.is_int() => {
                let (l_lo, l_hi) = self.expr_int_range(lhs)?;
                let (r_lo, r_hi) = self.expr_int_range(rhs)?;
                let (res_lo, res_hi) = match op {
                    BinaryOp::Add => (l_lo.checked_add(r_lo)?, l_hi.checked_add(r_hi)?),
                    BinaryOp::Sub => (l_lo.checked_sub(r_hi)?, l_hi.checked_sub(r_lo)?),
                    BinaryOp::Mul => {
                        let products = [
                            l_lo.checked_mul(r_lo)?,
                            l_lo.checked_mul(r_hi)?,
                            l_hi.checked_mul(r_lo)?,
                            l_hi.checked_mul(r_hi)?,
                        ];
                        (*products.iter().min()?, *products.iter().max()?)
                    }
                    _ => return None,
                };
                let (tmin, tmax) = expr.ty.int_range()?;
                if res_lo >= tmin && res_hi <= tmax {
                    Some((res_lo, res_hi))
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn is_arith_provably_safe(
        &self,
        op: BinaryOp,
        lhs: &CheckedExpr,
        rhs: &CheckedExpr,
        res_ty: &Type,
    ) -> bool {
        if self.mode != BuildMode::Release || !res_ty.is_int() {
            return false;
        }
        let Some((tmin, tmax)) = res_ty.int_range() else {
            return false;
        };
        let (Some((l_lo, l_hi)), Some((r_lo, r_hi))) =
            (self.expr_int_range(lhs), self.expr_int_range(rhs))
        else {
            return false;
        };
        match op {
            BinaryOp::Add => l_lo
                .checked_add(r_lo)
                .zip(l_hi.checked_add(r_hi))
                .is_some_and(|(lo, hi)| lo >= tmin && hi <= tmax),
            BinaryOp::Sub => l_lo
                .checked_sub(r_hi)
                .zip(l_hi.checked_sub(r_lo))
                .is_some_and(|(lo, hi)| lo >= tmin && hi <= tmax),
            BinaryOp::Mul => {
                let Some(p1) = l_lo.checked_mul(r_lo) else {
                    return false;
                };
                let Some(p2) = l_lo.checked_mul(r_hi) else {
                    return false;
                };
                let Some(p3) = l_hi.checked_mul(r_lo) else {
                    return false;
                };
                let Some(p4) = l_hi.checked_mul(r_hi) else {
                    return false;
                };
                let lo = p1.min(p2).min(p3).min(p4);
                let hi = p1.max(p2).max(p3).max(p4);
                lo >= tmin && hi <= tmax
            }
            BinaryOp::Div | BinaryOp::Mod => {
                let no_zero = r_lo > 0 || r_hi < 0;
                let no_min_neg1 = !(res_ty.is_signed_int() && l_lo <= tmin && r_lo <= -1 && r_hi >= -1);
                no_zero && no_min_neg1
            }
            _ => false,
        }
    }

    fn is_neg_provably_safe(&self, inner: &CheckedExpr, res_ty: &Type) -> bool {
        if self.mode != BuildMode::Release || !res_ty.is_signed_int() {
            return false;
        }
        let Some((tmin, _)) = res_ty.int_range() else {
            return false;
        };
        self.expr_int_range(inner).is_some_and(|(lo, _)| lo > tmin)
    }

    fn is_index_provably_in_bounds(
        &self,
        target: &CheckedExpr,
        index: &CheckedExpr,
        kind: IndexKind,
    ) -> bool {
        if self.mode != BuildMode::Release {
            return false;
        }
        match kind {
            IndexKind::Array(n) => self
                .expr_int_range(index)
                .is_some_and(|(lo, hi)| lo >= 0 && hi < n as i128),
            IndexKind::Vec
            | IndexKind::Slice
            | IndexKind::StringByte
            | IndexKind::StrViewByte => {
                if let (
                    CheckedExprKind::Var { id: cont_id, .. },
                    CheckedExprKind::Var { id: idx_id, .. },
                ) = (&target.kind, &index.kind)
                {
                    self.proven_len_bounds.get(idx_id) == Some(cont_id)
                } else {
                    false
                }
            }
            IndexKind::Map | IndexKind::Arena | IndexKind::Pool => false,
        }
    }

    fn emit_block_contents(
        &mut self,
        block: &CheckedBlock,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
    ) -> String {
        let saved_ranges = self.proven_ranges.clone();
        let mut diverged = false;
        for s in &block.stmts {
            if self.emit_stmt(s, drop_flags, ret_sink, buf, depth) {
                diverged = true;
            }
        }
        let res_var = self.fresh_tmp();
        if diverged {
            Self::indent(buf, depth);
            writeln!(buf, "{} {} = {{0}};", c_type_name(&block.ty), res_var).unwrap();
            self.proven_ranges = saved_ranges;
            return res_var;
        }
        let out = if let Some(tail) = &block.tail {
            self.emit_line_directive(tail.span, buf);
            let val = self.emit_expr(tail, drop_flags, ret_sink, buf, depth);
            if expr_diverges(tail) {
                "el_nil()".to_string()
            } else {
                Self::indent(buf, depth);
                writeln!(buf, "{} {} = {};", c_type_name(&block.ty), res_var, val).unwrap();
                self.emit_drops(&block.end_drops, drop_flags, ret_sink, buf, depth);
                res_var
            }
        } else {
            self.emit_drops(&block.end_drops, drop_flags, ret_sink, buf, depth);
            "el_nil()".to_string()
        };
        self.proven_ranges = saved_ranges;
        out
    }

    fn emit_stmt(
        &mut self,
        stmt: &CheckedStmt,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
    ) -> bool {
        let stmt_span = match stmt {
            CheckedStmt::Let { span, .. }
            | CheckedStmt::Assign { span, .. }
            | CheckedStmt::While { span, .. }
            | CheckedStmt::ForRange { span, .. }
            | CheckedStmt::ForVec { span, .. } => *span,
            CheckedStmt::Expr { expr, .. } => expr.span,
        };
        self.emit_line_directive(stmt_span, buf);
        match stmt {
            CheckedStmt::Let {
                id,
                mutable,
                ty,
                value,
                ..
            } => {
                let val = self.emit_expr(value, drop_flags, ret_sink, buf, depth);
                if expr_diverges(value) {
                    Self::indent(buf, depth);
                    writeln!(buf, "{} v_{} = {{0}};", c_type_name(ty), id.0).unwrap();
                    if drop_flags.contains(id) {
                        Self::indent(buf, depth);
                        writeln!(buf, "bool v_{}__moved = false;", id.0).unwrap();
                    }
                    return true;
                }
                if !*mutable && ty.is_int() {
                    if let Some(r) = self.expr_int_range(value) {
                        self.proven_ranges.insert(*id, r);
                    }
                }
                Self::indent(buf, depth);
                writeln!(buf, "{} v_{} = {};", c_type_name(ty), id.0, val).unwrap();
                if drop_flags.contains(id) {
                    Self::indent(buf, depth);
                    writeln!(buf, "bool v_{}__moved = false;", id.0).unwrap();
                }
                false
            }
            CheckedStmt::Assign {
                target_id,
                root_mode,
                steps,
                value,
                pre_drop,
                pre_drop_field,
                map_assign,
                ..
            } => {
                let val = self.emit_expr(value, drop_flags, ret_sink, buf, depth);
                if expr_diverges(value) {
                    return true;
                }
                let tmp = self.fresh_tmp();
                Self::indent(buf, depth);
                writeln!(buf, "{} {} = {};", c_type_name(&value.ty), tmp, val).unwrap();

                if steps.is_empty() {
                    let target_val = if *root_mode == ParamMode::Owned {
                        format!("v_{}", target_id.0)
                    } else {
                        format!("(*v_{})", target_id.0)
                    };
                    let target_ptr = if *root_mode != ParamMode::Owned {
                        format!("v_{}", target_id.0)
                    } else {
                        format!("&v_{}", target_id.0)
                    };
                    if let Some(d) = pre_drop {
                        self.emit_drops(std::slice::from_ref(d), drop_flags, ret_sink, buf, depth);
                    }
                    if let Some(fty) = pre_drop_field {
                        let dstmt = self.c_drop_stmt(fty, &target_ptr);
                        if !dstmt.is_empty() {
                            Self::indent(buf, depth);
                            writeln!(buf, "{};", dstmt).unwrap();
                        }
                    }
                    Self::indent(buf, depth);
                    writeln!(buf, "{} = {};", target_val, tmp).unwrap();
                    if *root_mode == ParamMode::Owned && drop_flags.contains(target_id) {
                        Self::indent(buf, depth);
                        writeln!(buf, "v_{}__moved = false;", target_id.0).unwrap();
                    }
                    return false;
                }

                let temp_mark = self.active_temps.len();
                if !self.prog.env.is_copy(&value.ty) {
                    self.active_temps.push((tmp.clone(), value.ty.clone()));
                }
                let mut post_drops: Vec<(String, Type)> = Vec::new();
                let mut cur_ptr = if *root_mode == ParamMode::Owned {
                    format!("&v_{}", target_id.0)
                } else {
                    format!("v_{}", target_id.0)
                };
                let step_end = if *map_assign { steps.len() - 1 } else { steps.len() };
                for step in &steps[..step_end] {
                    match step {
                        CheckedPlaceStep::Field { field_idx, .. } => {
                            cur_ptr = format!("(&(({})->f{}))", cur_ptr, field_idx);
                        }
                        CheckedPlaceStep::Index {
                            index,
                            index_borrow,
                            index_drop_temp,
                            kind,
                            container_ty,
                            ..
                        } => {
                            let idx_arg = if *kind == IndexKind::Map {
                                let kptr = self.emit_borrowed_operand(
                                    index,
                                    *index_borrow,
                                    *index_drop_temp,
                                    drop_flags,
                                    ret_sink,
                                    buf,
                                    depth,
                                    &mut post_drops,
                                );
                                if expr_diverges(index) {
                                    self.active_temps.truncate(temp_mark);
                                    return true;
                                }
                                if *index_drop_temp && !self.prog.env.is_copy(&index.ty) {
                                    if let Some(pair) = post_drops.last() {
                                        self.active_temps.push(pair.clone());
                                    }
                                }
                                kptr
                            } else {
                                let iv = self.emit_expr(index, drop_flags, ret_sink, buf, depth);
                                if expr_diverges(index) {
                                    self.active_temps.truncate(temp_mark);
                                    return true;
                                }
                                iv
                            };
                            let fn_prefix = if *kind == IndexKind::Arena {
                                c_type_name(&index.ty)
                            } else {
                                c_type_name(container_ty)
                            };
                            cur_ptr = format!("{}_ptr_mut({}, {})", fn_prefix, cur_ptr, idx_arg);
                        }
                    }
                }

                if *map_assign {
                    let CheckedPlaceStep::Index {
                        index,
                        index_borrow,
                        index_drop_temp,
                        container_ty,
                        ..
                    } = &steps[steps.len() - 1]
                    else {
                        unreachable!();
                    };
                    let Type::Map(k_ty, _) = container_ty else {
                        unreachable!();
                    };
                    let key_ptr = self.emit_borrowed_operand(
                        index,
                        *index_borrow,
                        *index_drop_temp,
                        drop_flags,
                        ret_sink,
                        buf,
                        depth,
                        &mut post_drops,
                    );
                    self.active_temps.truncate(temp_mark);
                    if expr_diverges(index) {
                        return true;
                    }
                    let owned_key = self.c_clone_expr(k_ty, &key_ptr);
                    Self::indent(buf, depth);
                    writeln!(
                        buf,
                        "{}_set({}, {}, {});",
                        c_type_name(container_ty),
                        cur_ptr,
                        owned_key,
                        tmp
                    )
                    .unwrap();
                } else {
                    self.active_temps.truncate(temp_mark);
                    let slot_ptr = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{}* {} = {};", c_type_name(&value.ty), slot_ptr, cur_ptr).unwrap();
                    if let Some(fty) = pre_drop_field {
                        let dstmt = self.c_drop_stmt(fty, &slot_ptr);
                        if !dstmt.is_empty() {
                            Self::indent(buf, depth);
                            writeln!(buf, "{};", dstmt).unwrap();
                        }
                    }
                    Self::indent(buf, depth);
                    writeln!(buf, "*{} = {};", slot_ptr, tmp).unwrap();
                }

                for (tname, tty) in post_drops {
                    let d = self.c_drop_stmt(&tty, &format!("&{}", tname));
                    if !d.is_empty() {
                        Self::indent(buf, depth);
                        writeln!(buf, "{};", d).unwrap();
                    }
                }
                false
            }
            CheckedStmt::While { cond, body, .. } => {
                Self::indent(buf, depth);
                writeln!(buf, "while (1) {{").unwrap();
                let cval = self.emit_expr(cond, drop_flags, ret_sink, buf, depth + 1);
                if !expr_diverges(cond) {
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "if (!({})) break;", cval).unwrap();
                    let _ = self.emit_block_contents(body, drop_flags, ret_sink, buf, depth + 1);
                }
                Self::indent(buf, depth);
                writeln!(buf, "}}").unwrap();
                false
            }
            CheckedStmt::ForRange {
                var_id,
                start,
                end,
                inclusive,
                body,
                ..
            } => {
                let sval = self.emit_expr(start, drop_flags, ret_sink, buf, depth);
                if expr_diverges(start) {
                    return true;
                }
                let stmp = self.fresh_tmp();
                Self::indent(buf, depth);
                writeln!(buf, "int64_t {} = {};", stmp, sval).unwrap();
                let eval = self.emit_expr(end, drop_flags, ret_sink, buf, depth);
                if expr_diverges(end) {
                    return true;
                }
                let etmp = self.fresh_tmp();
                Self::indent(buf, depth);
                writeln!(buf, "int64_t {} = {};", etmp, eval).unwrap();
                if *inclusive {
                    let gotmp = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "bool {} = ({} <= {});", gotmp, stmp, etmp).unwrap();
                    Self::indent(buf, depth);
                    writeln!(
                        buf,
                        "for (int64_t v_{} = {}; {}; {} = (v_{} < {}), v_{} = {} ? (v_{} + 1) : v_{}) {{",
                        var_id.0, stmp, gotmp, gotmp, var_id.0, etmp, var_id.0, gotmp, var_id.0, var_id.0
                    )
                    .unwrap();
                } else {
                    Self::indent(buf, depth);
                    writeln!(
                        buf,
                        "for (int64_t v_{} = {}; v_{} < {}; v_{}++) {{",
                        var_id.0, stmp, var_id.0, etmp, var_id.0
                    )
                    .unwrap();
                }
                let saved_ranges = self.proven_ranges.clone();
                let saved_len_bounds = self.proven_len_bounds.clone();
                if let (Some((s_lo, s_hi)), Some((e_lo, e_hi))) =
                    (self.expr_int_range(start), self.expr_int_range(end))
                {
                    let hi = if *inclusive { e_hi } else { e_hi - 1 };
                    let lo = s_lo.min(s_hi).min(e_lo);
                    if s_lo <= hi {
                        self.proven_ranges.insert(*var_id, (s_lo.max(lo), hi));
                    }
                }
                if !*inclusive && matches!(start.kind, CheckedExprKind::Int(0)) {
                    if let CheckedExprKind::Call {
                        callee:
                            Callee::Builtin {
                                kind: BuiltinFn::VecLen | BuiltinFn::SliceLen | BuiltinFn::StrLen,
                                ..
                            },
                        args,
                    } = &end.kind
                    {
                        if let Some(CheckedExprKind::Var { id: cont_id, .. }) =
                            args.first().map(|a| &a.expr.kind)
                        {
                            if !block_mutates_var(body, *cont_id) {
                                self.proven_len_bounds.insert(*var_id, *cont_id);
                            }
                        }
                    }
                }
                let _ = self.emit_block_contents(body, drop_flags, ret_sink, buf, depth + 1);
                self.proven_ranges = saved_ranges;
                self.proven_len_bounds = saved_len_bounds;
                Self::indent(buf, depth);
                writeln!(buf, "}}").unwrap();
                false
            }
            CheckedStmt::ForVec {
                var_id,
                var_mode,
                elem_ty,
                iter,
                borrowed,
                iter_kind,
                iter_id,
                idx_id,
                body,
                item_end_drops,
                outer_drops,
                ..
            } => {
                let elem_cty = c_type_name(elem_ty);
                if *borrowed {
                    let mut place_drops = Vec::new();
                    let vec_ptr = if let Some(tid) = iter_id {
                        let ival = self.emit_expr(iter, drop_flags, ret_sink, buf, depth);
                        if expr_diverges(iter) {
                            return true;
                        }
                        Self::indent(buf, depth);
                        writeln!(buf, "{} v_{} = {};", c_type_name(&iter.ty), tid.0, ival).unwrap();
                        format!("&v_{}", tid.0)
                    } else {
                        let mut diverged = false;
                        let ptr = self
                            .emit_place_ptr(
                                iter,
                                false,
                                drop_flags,
                                ret_sink,
                                buf,
                                depth,
                                &mut place_drops,
                                &mut diverged,
                            )
                            .expect("borrowed for place");
                        if diverged {
                            return true;
                        }
                        ptr
                    };
                    let vp = self.fresh_tmp();
                    let iv = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "const {}* {} = {};", c_type_name(&iter.ty), vp, vec_ptr)
                        .unwrap();
                    for (tname, tty) in place_drops {
                        let d = self.c_drop_stmt(&tty, &format!("&{}", tname));
                        if !d.is_empty() {
                            Self::indent(buf, depth);
                            writeln!(buf, "{};", d).unwrap();
                        }
                    }
                    Self::indent(buf, depth);
                    match iter_kind {
                        ForIterKind::Array(alen) => {
                            writeln!(
                                buf,
                                "for (size_t {} = 0; {} < {}; {}++) {{",
                                iv, iv, alen, iv
                            )
                            .unwrap();
                        }
                        ForIterKind::Slice => {
                            writeln!(
                                buf,
                                "for (int64_t {} = 0; {} < {}->len; {}++) {{",
                                iv, iv, vp, iv
                            )
                            .unwrap();
                        }
                        ForIterKind::Vec => {
                            writeln!(
                                buf,
                                "for (size_t {} = 0; {} < {}->len; {}++) {{",
                                iv, iv, vp, iv
                            )
                            .unwrap();
                        }
                        ForIterKind::Pool => {
                            writeln!(
                                buf,
                                "for (size_t {} = 0; {} < {}->slot_len; {}++) {{",
                                iv, iv, vp, iv
                            )
                            .unwrap();
                            Self::indent(buf, depth + 1);
                            writeln!(buf, "if (!{}->occupied[{}]) continue;", vp, iv).unwrap();
                        }
                    }
                    Self::indent(buf, depth + 1);
                    if *var_mode == ParamMode::Ref {
                        writeln!(
                            buf,
                            "const {}* v_{} = &{}->data[{}];",
                            elem_cty, var_id.0, vp, iv
                        )
                        .unwrap();
                    } else {
                        writeln!(
                            buf,
                            "{} v_{} = {}->data[{}];",
                            elem_cty, var_id.0, vp, iv
                        )
                        .unwrap();
                    }
                    let _ = self.emit_block_contents(body, drop_flags, ret_sink, buf, depth + 1);
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    self.emit_drops(outer_drops, drop_flags, ret_sink, buf, depth);
                } else {
                    let it_id = iter_id.expect("owned for iter_id");
                    let ix_id = idx_id.expect("owned for idx_id");
                    let ival = self.emit_expr(iter, drop_flags, ret_sink, buf, depth);
                    if expr_diverges(iter) {
                        return true;
                    }
                    Self::indent(buf, depth);
                    writeln!(buf, "{} v_{} = {};", c_type_name(&iter.ty), it_id.0, ival)
                        .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "size_t v_{} = 0;", ix_id.0).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "while (v_{} < v_{}.len) {{", ix_id.0, it_id.0).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} v_{} = v_{}.data[v_{}];",
                        elem_cty, var_id.0, it_id.0, ix_id.0
                    )
                    .unwrap();
                    if drop_flags.contains(var_id) {
                        Self::indent(buf, depth + 1);
                        writeln!(buf, "bool v_{}__moved = false;", var_id.0).unwrap();
                    }
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "v_{}++;", ix_id.0).unwrap();
                    let _ = self.emit_block_contents(body, drop_flags, ret_sink, buf, depth + 1);
                    if !block_diverges(body) {
                        self.emit_drops(item_end_drops, drop_flags, ret_sink, buf, depth + 1);
                    }
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    self.emit_drops(outer_drops, drop_flags, ret_sink, buf, depth);
                }
                false
            }
            CheckedStmt::Expr { expr, drop_result } => {
                let val = self.emit_expr(expr, drop_flags, ret_sink, buf, depth);
                if expr_diverges(expr) {
                    return true;
                }
                if *drop_result && !self.prog.env.is_copy(&expr.ty) {
                    let tmp = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", c_type_name(&expr.ty), tmp, val).unwrap();
                    let dstmt = self.c_drop_stmt(&expr.ty, &format!("&{}", tmp));
                    if !dstmt.is_empty() {
                        Self::indent(buf, depth);
                        writeln!(buf, "{};", dstmt).unwrap();
                    }
                } else {
                    Self::indent(buf, depth);
                    writeln!(buf, "(void)({});", val).unwrap();
                }
                false
            }
        }
    }

    fn emit_int_literal(v: i128, ty: &Type) -> String {
        match ty {
            Type::I8 => format!("((int8_t)({}))", v),
            Type::I16 => format!("((int16_t)({}))", v),
            Type::I32 => {
                if v == i32::MIN as i128 {
                    "((int32_t)(-2147483647 - 1))".into()
                } else {
                    format!("((int32_t)({}))", v)
                }
            }
            Type::U8 => format!("((uint8_t){}U)", v),
            Type::U16 => format!("((uint16_t){}U)", v),
            Type::U32 => format!("((uint32_t){}UL)", v),
            Type::U64 => format!("((uint64_t){}ULL)", v),
            Type::Int | _ => {
                if v == i64::MIN as i128 {
                    "(-9223372036854775807LL - 1)".into()
                } else {
                    format!("((int64_t){}LL)", v)
                }
            }
        }
    }

    fn emit_expr(
        &mut self,
        expr: &CheckedExpr,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
    ) -> String {
        match &expr.kind {
            CheckedExprKind::Int(v) => Self::emit_int_literal(*v, &expr.ty),
            CheckedExprKind::Float(v) => {
                if expr.ty == Type::F32 {
                    format!("((float){:?})", v)
                } else {
                    format!("((double){:?})", v)
                }
            }
            CheckedExprKind::Bool(v) => if *v { "true" } else { "false" }.into(),
            CheckedExprKind::Nil => "el_nil()".into(),
            CheckedExprKind::String(s) => {
                if s.len() > 256 || s.as_bytes().contains(&0) {
                    let blob = self.intern_str_blob(s);
                    format!("el_string_from_bytes((const char*){}, (size_t){})", blob, s.len())
                } else {
                    format!("el_string_from_cstr({})", c_string_literal(s))
                }
            }
            CheckedExprKind::StrViewLit(s) => {
                if s.len() > 256 || s.as_bytes().contains(&0) {
                    let blob = self.intern_str_blob(s);
                    format!(
                        "((ElStrView){{ .data = (const char*){}, .len = (int64_t){} }})",
                        blob,
                        s.len()
                    )
                } else {
                    format!(
                        "((ElStrView){{ .data = {}, .len = (int64_t){} }})",
                        c_string_literal(s),
                        s.len()
                    )
                }
            }
            CheckedExprKind::Var {
                id,
                mode,
                moves_var,
                ..
            } => {
                if *mode != ParamMode::Owned {
                    format!("(*v_{})", id.0)
                } else if *moves_var && drop_flags.contains(id) {
                    let tmp = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = v_{};", c_type_name(&expr.ty), tmp, id.0).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "v_{}__moved = true;", id.0).unwrap();
                    tmp
                } else {
                    format!("v_{}", id.0)
                }
            }
            CheckedExprKind::Unary { op, expr: inner } => {
                let iv = self.emit_expr(inner, drop_flags, ret_sink, buf, depth);
                if expr_diverges(inner) {
                    return "el_nil()".into();
                }
                match op {
                    UnaryOp::Neg => {
                        if expr.ty.is_signed_int()
                            && !self.is_neg_provably_safe(inner, &expr.ty)
                        {
                            let sfx = Self::int_op_suffix(&expr.ty).unwrap();
                            format!("el_neg_{}({})", sfx, iv)
                        } else {
                            format!("(({})(-({})))", c_type_name(&expr.ty), iv)
                        }
                    }
                    UnaryOp::Not => format!("(!({}))", iv),
                }
            }
            CheckedExprKind::Try {
                expr: inner,
                kind,
                ret_type,
                early_drops,
            } => {
                let val = self.emit_expr(inner, drop_flags, ret_sink, buf, depth);
                if expr_diverges(inner) {
                    return "el_nil()".into();
                }
                let tmp = self.fresh_tmp();
                let ok_tmp = self.fresh_tmp();
                Self::indent(buf, depth);
                writeln!(buf, "{} {} = {};", c_type_name(&inner.ty), tmp, val).unwrap();
                Self::indent(buf, depth);
                writeln!(buf, "if ({}.tag != 0) {{", tmp).unwrap();
                let ret_tmp = self.fresh_tmp();
                let rcty = c_type_name(ret_type);
                Self::indent(buf, depth + 1);
                match kind {
                    TryKind::Result => {
                        writeln!(
                            buf,
                            "{} {} = ({}){{ .tag = 1, .data = {{ .v1 = {{ .f0 = {}.data.v1.f0 }} }} }};",
                            rcty, ret_tmp, rcty, tmp
                        )
                        .unwrap();
                    }
                    TryKind::Option => {
                        writeln!(buf, "{} {} = ({}){{ .tag = 1 }};", rcty, ret_tmp, rcty).unwrap();
                    }
                }
                self.emit_active_temp_drops(buf, depth + 1);
                self.emit_drops(early_drops, drop_flags, ret_sink, buf, depth + 1);
                if let Some(sink) = ret_sink {
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {};", sink, ret_tmp).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "return NULL;").unwrap();
                } else {
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "return {};", ret_tmp).unwrap();
                }
                Self::indent(buf, depth);
                writeln!(buf, "}}").unwrap();
                Self::indent(buf, depth);
                writeln!(buf, "{} {} = {}.data.v0.f0;", c_type_name(&expr.ty), ok_tmp, tmp).unwrap();
                ok_tmp
            }
            CheckedExprKind::Binary {
                op,
                lhs,
                rhs,
                lhs_borrow,
                rhs_borrow,
                lhs_drop_temp,
                rhs_drop_temp,
            } => {
                if matches!(op, BinaryOp::And | BinaryOp::Or) {
                    let res = self.fresh_tmp();
                    let lv = self.emit_expr(lhs, drop_flags, ret_sink, buf, depth);
                    if expr_diverges(lhs) {
                        return "el_nil()".into();
                    }
                    Self::indent(buf, depth);
                    if *op == BinaryOp::And {
                        writeln!(buf, "bool {} = false;\n{}if ({}) {{", res, "    ".repeat(depth), lv).unwrap();
                        let rv = self.emit_expr(rhs, drop_flags, ret_sink, buf, depth + 1);
                        if !expr_diverges(rhs) {
                            Self::indent(buf, depth + 1);
                            writeln!(buf, "{} = {};", res, rv).unwrap();
                        }
                        Self::indent(buf, depth);
                        writeln!(buf, "}}").unwrap();
                    } else {
                        writeln!(buf, "bool {} = true;\n{}if (!({})) {{", res, "    ".repeat(depth), lv).unwrap();
                        let rv = self.emit_expr(rhs, drop_flags, ret_sink, buf, depth + 1);
                        if !expr_diverges(rhs) {
                            Self::indent(buf, depth + 1);
                            writeln!(buf, "{} = {};", res, rv).unwrap();
                        }
                        Self::indent(buf, depth);
                        writeln!(buf, "}}").unwrap();
                    }
                    return res;
                }

                if *op == BinaryOp::Concat
                    || (matches!(op, BinaryOp::Eq | BinaryOp::NotEq)
                        && (lhs.ty == Type::StrView || rhs.ty == Type::StrView))
                    || (matches!(
                        op,
                        BinaryOp::Lt | BinaryOp::LtEq | BinaryOp::Gt | BinaryOp::GtEq
                    ) && matches!(lhs.ty, Type::String | Type::StrView))
                {
                    let temp_mark = self.active_temps.len();
                    let mut post_drops = Vec::new();
                    let lv = self.emit_str_view_operand(
                        lhs,
                        *lhs_borrow,
                        *lhs_drop_temp,
                        drop_flags,
                        ret_sink,
                        buf,
                        depth,
                        &mut post_drops,
                    );
                    if expr_diverges(lhs) {
                        self.active_temps.truncate(temp_mark);
                        return "el_nil()".into();
                    }
                    let rv = self.emit_str_view_operand(
                        rhs,
                        *rhs_borrow,
                        *rhs_drop_temp,
                        drop_flags,
                        ret_sink,
                        buf,
                        depth,
                        &mut post_drops,
                    );
                    self.active_temps.truncate(temp_mark);
                    if expr_diverges(rhs) {
                        return "el_nil()".into();
                    }
                    let res = self.fresh_tmp();
                    Self::indent(buf, depth);
                    match op {
                        BinaryOp::Concat => writeln!(buf, "ElString {} = el_str_view_concat({}, {});", res, lv, rv).unwrap(),
                        BinaryOp::Eq => writeln!(buf, "bool {} = el_str_view_eq({}, {});", res, lv, rv).unwrap(),
                        BinaryOp::NotEq => writeln!(buf, "bool {} = (!el_str_view_eq({}, {}));", res, lv, rv).unwrap(),
                        BinaryOp::Lt => writeln!(buf, "bool {} = (el_str_view_cmp({}, {}) < 0);", res, lv, rv).unwrap(),
                        BinaryOp::LtEq => writeln!(buf, "bool {} = (el_str_view_cmp({}, {}) <= 0);", res, lv, rv).unwrap(),
                        BinaryOp::Gt => writeln!(buf, "bool {} = (el_str_view_cmp({}, {}) > 0);", res, lv, rv).unwrap(),
                        BinaryOp::GtEq => writeln!(buf, "bool {} = (el_str_view_cmp({}, {}) >= 0);", res, lv, rv).unwrap(),
                        _ => unreachable!(),
                    }
                    for (tname, tty) in post_drops {
                        let d = self.c_drop_stmt(&tty, &format!("&{}", tname));
                        if !d.is_empty() {
                            Self::indent(buf, depth);
                            writeln!(buf, "{};", d).unwrap();
                        }
                    }
                    return res;
                }

                if matches!(op, BinaryOp::Eq | BinaryOp::NotEq)
                    && (lhs_borrow.is_some()
                        || rhs_borrow.is_some()
                        || (!lhs.ty.is_numeric()
                            && !matches!(lhs.ty, Type::Bool | Type::StrView | Type::Never)))
                {
                    let temp_mark = self.active_temps.len();
                    let mut post_drops = Vec::new();
                    let lptr = self.emit_borrowed_operand(lhs, *lhs_borrow, *lhs_drop_temp, drop_flags, ret_sink, buf, depth, &mut post_drops);
                    if expr_diverges(lhs) {
                        self.active_temps.truncate(temp_mark);
                        return "el_nil()".into();
                    }
                    if *lhs_drop_temp && !self.prog.env.is_copy(&lhs.ty) {
                        if let Some((tname, tty)) = post_drops.last() {
                            self.active_temps.push((tname.clone(), tty.clone()));
                        }
                    }
                    let rptr = self.emit_borrowed_operand(rhs, *rhs_borrow, *rhs_drop_temp, drop_flags, ret_sink, buf, depth, &mut post_drops);
                    self.active_temps.truncate(temp_mark);
                    if expr_diverges(rhs) {
                        return "el_nil()".into();
                    }
                    let res = self.fresh_tmp();
                    Self::indent(buf, depth);
                    match op {
                        BinaryOp::Concat => writeln!(buf, "ElString {} = el_string_concat({}, {});", res, lptr, rptr).unwrap(),
                        BinaryOp::Eq => writeln!(buf, "bool {} = {};", res, self.c_eq_expr(&lhs.ty, &lptr, &rptr)).unwrap(),
                        BinaryOp::NotEq => writeln!(buf, "bool {} = !({});", res, self.c_eq_expr(&lhs.ty, &lptr, &rptr)).unwrap(),
                        _ => unreachable!(),
                    }
                    for (tname, tty) in post_drops {
                        let d = self.c_drop_stmt(&tty, &format!("&{}", tname));
                        if !d.is_empty() {
                            Self::indent(buf, depth);
                            writeln!(buf, "{};", d).unwrap();
                        }
                    }
                    return res;
                }

                let lv = self.emit_expr(lhs, drop_flags, ret_sink, buf, depth);
                if expr_diverges(lhs) {
                    return "el_nil()".into();
                }
                let rv = self.emit_expr(rhs, drop_flags, ret_sink, buf, depth);
                if expr_diverges(rhs) {
                    return "el_nil()".into();
                }
                if lhs.ty == Type::StrView && matches!(op, BinaryOp::Eq | BinaryOp::NotEq) {
                    if *op == BinaryOp::Eq {
                        return format!("el_str_view_eq({}, {})", lv, rv);
                    } else {
                        return format!("(!el_str_view_eq({}, {}))", lv, rv);
                    }
                }
                let cop = match op {
                    BinaryOp::Add => "+",
                    BinaryOp::Sub => "-",
                    BinaryOp::Mul => "*",
                    BinaryOp::Div => "/",
                    BinaryOp::Mod => "%",
                    BinaryOp::Eq => "==",
                    BinaryOp::NotEq => "!=",
                    BinaryOp::Lt => "<",
                    BinaryOp::LtEq => "<=",
                    BinaryOp::Gt => ">",
                    BinaryOp::GtEq => ">=",
                    BinaryOp::And | BinaryOp::Or | BinaryOp::Concat => {
                        unreachable!()
                    }
                };
                if matches!(
                    op,
                    BinaryOp::Eq
                        | BinaryOp::NotEq
                        | BinaryOp::Lt
                        | BinaryOp::LtEq
                        | BinaryOp::Gt
                        | BinaryOp::GtEq
                ) {
                    format!("(({}) {} ({}))", lv, cop, rv)
                } else if matches!(
                    op,
                    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod
                ) && expr.ty.is_int()
                    && !self.is_arith_provably_safe(*op, lhs, rhs, &expr.ty)
                {
                    let op_name = match op {
                        BinaryOp::Add => "add",
                        BinaryOp::Sub => "sub",
                        BinaryOp::Mul => "mul",
                        BinaryOp::Div => "div",
                        BinaryOp::Mod => "mod",
                        _ => unreachable!(),
                    };
                    let sfx = Self::int_op_suffix(&expr.ty).unwrap();
                    format!("el_{}_{}({}, {})", op_name, sfx, lv, rv)
                } else {
                    format!("(({})(({}) {} ({})))", c_type_name(&expr.ty), lv, cop, rv)
                }
            }
            CheckedExprKind::Call { callee, args } => {
                self.emit_call(callee, args, &expr.ty, expr.span, drop_flags, ret_sink, buf, depth)
            }
            CheckedExprKind::OwnedClosureCall {
                callee,
                is_place,
                drop_temp_callee,
                args,
            } => self.emit_owned_closure_call(
                callee,
                *is_place,
                *drop_temp_callee,
                args,
                &expr.ty,
                drop_flags,
                ret_sink,
                buf,
                depth,
            ),
            CheckedExprKind::FieldAccess {
                target,
                field_idx,
                drop_temp_target,
                ..
            } => self.emit_field_access_expr(
                expr,
                target,
                *field_idx,
                *drop_temp_target,
                drop_flags,
                ret_sink,
                buf,
                depth,
            ),
            CheckedExprKind::Constructor {
                type_name,
                type_args,
                variant_idx,
                args,
                ..
            } => {
                let temp_mark = self.active_temps.len();
                let mut arg_vals = Vec::with_capacity(args.len());
                for a in args {
                    let val = self.emit_expr(a, drop_flags, ret_sink, buf, depth);
                    if expr_diverges(a) {
                        self.active_temps.truncate(temp_mark);
                        return "el_nil()".into();
                    }
                    if !self.prog.env.is_copy(&a.ty) {
                        let tmp = self.fresh_tmp();
                        Self::indent(buf, depth);
                        writeln!(buf, "{} {} = {};", c_type_name(&a.ty), tmp, val).unwrap();
                        self.active_temps.push((tmp.clone(), a.ty.clone()));
                        arg_vals.push(tmp);
                    } else {
                        arg_vals.push(val);
                    }
                }
                self.active_temps.truncate(temp_mark);
                let adt_ty = Type::Adt {
                    name: type_name.clone(),
                    args: type_args.clone(),
                };
                let cname = c_type_name(&adt_ty);
                let sig = self.prog.env.types.get(type_name).unwrap();
                if sig.variants.len() == 1 {
                    if arg_vals.is_empty() {
                        format!("(({}){{ 0 }})", cname)
                    } else {
                        let fields: Vec<String> = arg_vals
                            .iter()
                            .enumerate()
                            .map(|(i, v)| format!(".f{} = {}", i, v))
                            .collect();
                        format!("(({}){{ {} }})", cname, fields.join(", "))
                    }
                } else if arg_vals.is_empty() {
                    format!("(({}){{ .tag = {} }})", cname, variant_idx)
                } else {
                    let fields: Vec<String> = arg_vals
                        .iter()
                        .enumerate()
                        .map(|(i, v)| format!(".f{} = {}", i, v))
                        .collect();
                    format!(
                        "(({}){{ .tag = {}, .data = {{ .v{} = {{ {} }} }} }})",
                        cname,
                        variant_idx,
                        variant_idx,
                        fields.join(", ")
                    )
                }
            }
            CheckedExprKind::Case {
                scrutinee,
                scrutinee_borrowed,
                arms,
                ..
            } => self.emit_case(
                scrutinee,
                *scrutinee_borrowed,
                arms,
                &expr.ty,
                drop_flags,
                ret_sink,
                buf,
                depth,
            ),
            CheckedExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let cval = self.emit_expr(cond, drop_flags, ret_sink, buf, depth);
                if expr_diverges(cond) {
                    return "el_nil()".into();
                }
                let res = self.fresh_tmp();
                Self::indent(buf, depth);
                writeln!(buf, "{} {} = {{0}};", c_type_name(&expr.ty), res).unwrap();
                Self::indent(buf, depth);
                writeln!(buf, "if ({}) {{", cval).unwrap();
                let then_val =
                    self.emit_block_contents(then_branch, drop_flags, ret_sink, buf, depth + 1);
                if !block_diverges(then_branch) {
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {};", res, then_val).unwrap();
                }
                Self::indent(buf, depth);
                if let Some(eb) = else_branch {
                    writeln!(buf, "}} else {{").unwrap();
                    let else_val = self.emit_expr(eb, drop_flags, ret_sink, buf, depth + 1);
                    if !expr_diverges(eb) {
                        Self::indent(buf, depth + 1);
                        writeln!(buf, "{} = {};", res, else_val).unwrap();
                    }
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                } else {
                    writeln!(buf, "}}").unwrap();
                }
                res
            }
            CheckedExprKind::Block(b) | CheckedExprKind::ThreadScope { body: b } => {
                let res = self.fresh_tmp();
                Self::indent(buf, depth);
                writeln!(buf, "{} {} = {{0}};", c_type_name(&expr.ty), res).unwrap();
                Self::indent(buf, depth);
                writeln!(buf, "{{").unwrap();
                let val = self.emit_block_contents(b, drop_flags, ret_sink, buf, depth + 1);
                if !block_diverges(b) {
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {};", res, val).unwrap();
                }
                Self::indent(buf, depth);
                writeln!(buf, "}}").unwrap();
                res
            }
            CheckedExprKind::Break { drops } => {
                self.emit_active_temp_drops(buf, depth);
                self.emit_drops(drops, drop_flags, ret_sink, buf, depth);
                Self::indent(buf, depth);
                writeln!(buf, "break;").unwrap();
                "el_nil()".into()
            }
            CheckedExprKind::Continue { drops } => {
                self.emit_active_temp_drops(buf, depth);
                self.emit_drops(drops, drop_flags, ret_sink, buf, depth);
                Self::indent(buf, depth);
                writeln!(buf, "continue;").unwrap();
                "el_nil()".into()
            }
            CheckedExprKind::Return { value, drops } => {
                if let Some(v) = value {
                    let rval = self.emit_expr(v, drop_flags, ret_sink, buf, depth);
                    if expr_diverges(v) {
                        return "el_nil()".into();
                    }
                    let rtmp = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", c_type_name(&v.ty), rtmp, rval).unwrap();
                    self.emit_active_temp_drops(buf, depth);
                    self.emit_drops(drops, drop_flags, ret_sink, buf, depth);
                    if let Some(sink) = ret_sink {
                        Self::indent(buf, depth);
                        writeln!(buf, "{} = {};", sink, rtmp).unwrap();
                        Self::indent(buf, depth);
                        writeln!(buf, "return NULL;").unwrap();
                    } else {
                        Self::indent(buf, depth);
                        writeln!(buf, "return {};", rtmp).unwrap();
                    }
                } else {
                    self.emit_active_temp_drops(buf, depth);
                    self.emit_drops(drops, drop_flags, ret_sink, buf, depth);
                    if let Some(sink) = ret_sink {
                        Self::indent(buf, depth);
                        writeln!(buf, "{} = el_nil();", sink).unwrap();
                        Self::indent(buf, depth);
                        writeln!(buf, "return NULL;").unwrap();
                    } else {
                        Self::indent(buf, depth);
                        writeln!(buf, "return el_nil();").unwrap();
                    }
                }
                "el_nil()".into()
            }
            CheckedExprKind::Spawn {
                mono_id, captures, ..
            } => {
                let tname = c_type_name(&expr.ty);
                let sp_name = format!("el_spawn_{}", mono_id);
                let st_var = self.fresh_tmp();
                let arg_var = self.fresh_tmp();
                let res_var = self.fresh_tmp();
                Self::indent(buf, depth);
                writeln!(
                    buf,
                    "{}_State* {} = ({}_State*)calloc(1, sizeof({}_State));",
                    tname, st_var, tname, tname
                )
                .unwrap();
                Self::indent(buf, depth);
                writeln!(buf, "if (!{}) el_panic(\"out of memory\");", st_var).unwrap();
                Self::indent(buf, depth);
                writeln!(
                    buf,
                    "{}_arg* {} = ({}_arg*)malloc(sizeof({}_arg));",
                    sp_name, arg_var, sp_name, sp_name
                )
                .unwrap();
                Self::indent(buf, depth);
                writeln!(buf, "if (!{}) el_panic(\"out of memory\");", arg_var).unwrap();
                Self::indent(buf, depth);
                writeln!(buf, "{}->state = {};", arg_var, st_var).unwrap();
                for (i, cap) in captures.iter().enumerate() {
                    let expr_str = match cap.capture_mode {
                        CaptureMode::Copy | CaptureMode::Move => {
                            if cap.outer_mode == ParamMode::Owned {
                                format!("v_{}", cap.outer_id.0)
                            } else {
                                format!("(*v_{})", cap.outer_id.0)
                            }
                        }
                        CaptureMode::Ref => {
                            if cap.outer_mode == ParamMode::Owned {
                                format!("&v_{}", cap.outer_id.0)
                            } else {
                                format!("v_{}", cap.outer_id.0)
                            }
                        }
                    };
                    Self::indent(buf, depth);
                    writeln!(buf, "{}->cap_{} = {};", arg_var, i, expr_str).unwrap();
                    if cap.moves_outer && drop_flags.contains(&cap.outer_id) {
                        Self::indent(buf, depth);
                        writeln!(buf, "v_{}__moved = true;", cap.outer_id.0).unwrap();
                    }
                }
                Self::indent(buf, depth);
                writeln!(
                    buf,
                    "if (pthread_create(&{}->handle, NULL, {}_entry, {}) != 0) el_panic(\"pthread_create failed\");",
                    st_var, sp_name, arg_var
                )
                .unwrap();
                Self::indent(buf, depth);
                writeln!(buf, "{} {} = {{ {} }};", tname, res_var, st_var).unwrap();
                res_var
            }
            CheckedExprKind::Closure {
                mono_id, captures, ..
            } => self.emit_closure_expr(*mono_id, captures, &expr.ty, drop_flags, buf, depth),
            CheckedExprKind::OwnedClosure {
                mono_id, captures, ..
            } => self.emit_owned_closure_expr(*mono_id, captures, &expr.ty, drop_flags, buf, depth),
            CheckedExprKind::ArrayLit { elems, .. } => {
                self.emit_array_lit_expr(&expr.ty, elems, drop_flags, ret_sink, buf, depth)
            }
            CheckedExprKind::ArrayRepeat { value, len, .. } => {
                self.emit_array_repeat_expr(&expr.ty, value, *len, drop_flags, ret_sink, buf, depth)
            }
            CheckedExprKind::Index {
                target,
                index,
                index_borrow,
                index_drop_temp,
                kind,
                drop_temp_target,
            } => self.emit_index_expr(
                expr,
                target,
                index,
                *index_borrow,
                *index_drop_temp,
                *kind,
                *drop_temp_target,
                drop_flags,
                ret_sink,
                buf,
                depth,
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_field_access_expr(
        &mut self,
        expr: &CheckedExpr,
        target: &CheckedExpr,
        field_idx: usize,
        drop_temp_target: bool,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
    ) -> String {
        if !drop_temp_target {
            let temp_mark = self.active_temps.len();
            let mut post_drops = Vec::new();
            let mut diverged = false;
            if let Some(ptr) = self.emit_place_ptr(
                expr,
                false,
                drop_flags,
                ret_sink,
                buf,
                depth,
                &mut post_drops,
                &mut diverged,
            ) {
                self.active_temps.truncate(temp_mark);
                if post_drops.is_empty() {
                    return format!("(*({}))", ptr);
                }
                let res = self.fresh_tmp();
                Self::indent(buf, depth);
                writeln!(buf, "{} {} = *({});", c_type_name(&expr.ty), res, ptr).unwrap();
                for (tmp, ty) in post_drops.into_iter().rev() {
                    let dstmt = self.c_drop_stmt(&ty, &format!("&{}", tmp));
                    if !dstmt.is_empty() {
                        Self::indent(buf, depth);
                        writeln!(buf, "{};", dstmt).unwrap();
                    }
                }
                return res;
            }
            self.active_temps.truncate(temp_mark);
            if diverged {
                return "el_nil()".into();
            }
        }
        let tval = self.emit_expr(target, drop_flags, ret_sink, buf, depth);
        if expr_diverges(target) {
            return "el_nil()".into();
        }
        let ttmp = self.fresh_tmp();
        Self::indent(buf, depth);
        writeln!(buf, "{} {} = {};", c_type_name(&target.ty), ttmp, tval).unwrap();
        let res = self.fresh_tmp();
        Self::indent(buf, depth);
        writeln!(buf, "{} {} = {}.f{};", c_type_name(&expr.ty), res, ttmp, field_idx).unwrap();
        if drop_temp_target && !self.prog.env.is_copy(&target.ty) {
            let dstmt = self.c_drop_stmt(&target.ty, &format!("&{}", ttmp));
            if !dstmt.is_empty() {
                Self::indent(buf, depth);
                writeln!(buf, "{};", dstmt).unwrap();
            }
        }
        res
    }

    fn emit_closure_expr(
        &mut self,
        mono_id: u32,
        captures: &[CheckedClosureCapture],
        fn_ty: &Type,
        drop_flags: &HashSet<VarId>,
        buf: &mut String,
        depth: usize,
    ) -> String {
        let cname = format!("el_clos_{}", mono_id);
        let fn_cty = c_type_name(fn_ty);
        let res_var = self.fresh_tmp();
        if captures.is_empty() {
            Self::indent(buf, depth);
            writeln!(buf, "{} {} = {{ NULL, {} }};", fn_cty, res_var, cname).unwrap();
        } else {
            let env_var = self.fresh_tmp();
            let mut fields = Vec::with_capacity(captures.len());
            let mut moved_outer = Vec::new();
            for (i, cap) in captures.iter().enumerate() {
                let field_val = match cap.capture_mode {
                    ClosureCaptureMode::Move => {
                        if drop_flags.contains(&cap.outer_id) {
                            moved_outer.push(cap.outer_id);
                        }
                        format!("v_{}", cap.outer_id.0)
                    }
                    ClosureCaptureMode::Ref | ClosureCaptureMode::Mut => {
                        if cap.outer_mode == ParamMode::Owned {
                            format!("&v_{}", cap.outer_id.0)
                        } else {
                            format!("v_{}", cap.outer_id.0)
                        }
                    }
                };
                fields.push(format!(".cap_{} = {}", i, field_val));
            }
            Self::indent(buf, depth);
            writeln!(buf, "{}_env {} = {{ {} }};", cname, env_var, fields.join(", ")).unwrap();
            for oid in moved_outer {
                Self::indent(buf, depth);
                writeln!(buf, "v_{}__moved = true;", oid.0).unwrap();
            }
            Self::indent(buf, depth);
            writeln!(buf, "{} {} = {{ &{}, {} }};", fn_cty, res_var, env_var, cname).unwrap();
        }
        res_var
    }

    fn emit_owned_closure_expr(
        &mut self,
        mono_id: u32,
        captures: &[CheckedOwnedClosureCapture],
        fn_ty: &Type,
        drop_flags: &HashSet<VarId>,
        buf: &mut String,
        depth: usize,
    ) -> String {
        let cname = format!("el_owned_closure_{}", mono_id);
        let fn_cty = c_type_name(fn_ty);
        let res_var = self.fresh_tmp();
        if captures.is_empty() {
            Self::indent(buf, depth);
            writeln!(
                buf,
                "{} {} = {{ NULL, {}, NULL, NULL }};",
                fn_cty, res_var, cname
            )
            .unwrap();
            return res_var;
        }
        let env_var = self.fresh_tmp();
        Self::indent(buf, depth);
        writeln!(
            buf,
            "{}_env* {} = ({}_env*)malloc(sizeof({}_env));",
            cname, env_var, cname, cname
        )
        .unwrap();
        Self::indent(buf, depth);
        writeln!(buf, "if (!{}) el_panic(\"out of memory\");", env_var).unwrap();
        for (i, cap) in captures.iter().enumerate() {
            let val_expr = if cap.outer_mode == ParamMode::Owned {
                format!("v_{}", cap.outer_id.0)
            } else {
                format!("(*v_{})", cap.outer_id.0)
            };
            Self::indent(buf, depth);
            writeln!(buf, "{}->cap_{} = {};", env_var, i, val_expr).unwrap();
            if cap.moves_outer && drop_flags.contains(&cap.outer_id) {
                Self::indent(buf, depth);
                writeln!(buf, "v_{}__moved = true;", cap.outer_id.0).unwrap();
            }
        }
        let clonable = self
            .prog
            .owned_closures
            .iter()
            .find(|c| c.id == mono_id)
            .is_some_and(|c| c.clonable);
        let clone_fn = if clonable {
            format!("{}_clone_env", cname)
        } else {
            "NULL".to_string()
        };
        Self::indent(buf, depth);
        writeln!(
            buf,
            "{} {} = {{ {}, {}, {}_drop_env, {} }};",
            fn_cty, res_var, env_var, cname, cname, clone_fn
        )
        .unwrap();
        res_var
    }

    fn emit_array_lit_expr(
        &mut self,
        ty: &Type,
        elems: &[CheckedExpr],
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
    ) -> String {
        let temp_mark = self.active_temps.len();
        let mut elem_vals = Vec::with_capacity(elems.len());
        for e in elems {
            let val = self.emit_expr(e, drop_flags, ret_sink, buf, depth);
            if expr_diverges(e) {
                self.active_temps.truncate(temp_mark);
                return "el_nil()".into();
            }
            if !self.prog.env.is_copy(&e.ty) {
                let tmp = self.fresh_tmp();
                Self::indent(buf, depth);
                writeln!(buf, "{} {} = {};", c_type_name(&e.ty), tmp, val).unwrap();
                self.active_temps.push((tmp.clone(), e.ty.clone()));
                elem_vals.push(tmp);
            } else {
                elem_vals.push(val);
            }
        }
        self.active_temps.truncate(temp_mark);
        let res = self.fresh_tmp();
        Self::indent(buf, depth);
        writeln!(
            buf,
            "{} {} = {{ .data = {{ {} }} }};",
            c_type_name(ty),
            res,
            elem_vals.join(", ")
        )
        .unwrap();
        res
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_array_repeat_expr(
        &mut self,
        ty: &Type,
        value: &CheckedExpr,
        len: usize,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
    ) -> String {
        let val = self.emit_expr(value, drop_flags, ret_sink, buf, depth);
        if expr_diverges(value) {
            return "el_nil()".into();
        }
        let val_tmp = self.fresh_tmp();
        Self::indent(buf, depth);
        writeln!(buf, "{} {} = {};", c_type_name(&value.ty), val_tmp, val).unwrap();
        let res = self.fresh_tmp();
        let idx = self.fresh_tmp();
        Self::indent(buf, depth);
        writeln!(buf, "{} {};", c_type_name(ty), res).unwrap();
        Self::indent(buf, depth);
        writeln!(buf, "for (size_t {} = 0; {} < {}; {}++) {{", idx, idx, len, idx).unwrap();
        Self::indent(buf, depth + 1);
        writeln!(buf, "{}.data[{}] = {};", res, idx, val_tmp).unwrap();
        Self::indent(buf, depth);
        writeln!(buf, "}}").unwrap();
        res
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_index_expr(
        &mut self,
        expr: &CheckedExpr,
        target: &CheckedExpr,
        index: &CheckedExpr,
        index_borrow: Option<ArgPassMode>,
        index_drop_temp: bool,
        kind: IndexKind,
        drop_temp_target: bool,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
    ) -> String {
        if kind == IndexKind::StrViewByte {
            let tval = self.emit_expr(target, drop_flags, ret_sink, buf, depth);
            if expr_diverges(target) {
                return "el_nil()".into();
            }
            let ival = self.emit_expr(index, drop_flags, ret_sink, buf, depth);
            if expr_diverges(index) {
                return "el_nil()".into();
            }
            if self.is_index_provably_in_bounds(target, index, kind) {
                return format!("((int64_t)((uint8_t)({}).data[{}]))", tval, ival);
            }
            return format!("el_str_view_byte_at_checked({}, {})", tval, ival);
        }
        if kind != IndexKind::StringByte && !drop_temp_target {
            let temp_mark = self.active_temps.len();
            let mut post_drops = Vec::new();
            let mut diverged = false;
            if let Some(ptr) = self.emit_place_ptr(
                expr,
                false,
                drop_flags,
                ret_sink,
                buf,
                depth,
                &mut post_drops,
                &mut diverged,
            ) {
                self.active_temps.truncate(temp_mark);
                if post_drops.is_empty() {
                    return format!("(*({}))", ptr);
                }
                let res = self.fresh_tmp();
                Self::indent(buf, depth);
                writeln!(buf, "{} {} = *({});", c_type_name(&expr.ty), res, ptr).unwrap();
                for (tmp, ty) in post_drops.into_iter().rev() {
                    let dstmt = self.c_drop_stmt(&ty, &format!("&{}", tmp));
                    if !dstmt.is_empty() {
                        Self::indent(buf, depth);
                        writeln!(buf, "{};", dstmt).unwrap();
                    }
                }
                return res;
            }
            self.active_temps.truncate(temp_mark);
            if diverged {
                return "el_nil()".into();
            }
        }
        let temp_mark = self.active_temps.len();
        let mut post_drops = Vec::new();
        let target_mode = if drop_temp_target {
            Some(ArgPassMode::TempBorrow)
        } else {
            Some(ArgPassMode::BorrowRef)
        };
        let tptr = self.emit_borrowed_operand(
            target,
            target_mode,
            drop_temp_target,
            drop_flags,
            ret_sink,
            buf,
            depth,
            &mut post_drops,
        );
        if expr_diverges(target) {
            self.active_temps.truncate(temp_mark);
            return "el_nil()".into();
        }
        if drop_temp_target && !self.prog.env.is_copy(&target.ty) {
            if let Some(pair) = post_drops.last() {
                self.active_temps.push(pair.clone());
            }
        }
        let res = self.fresh_tmp();
        if kind == IndexKind::StringByte {
            let ival = self.emit_expr(index, drop_flags, ret_sink, buf, depth);
            self.active_temps.truncate(temp_mark);
            if expr_diverges(index) {
                return "el_nil()".into();
            }
            Self::indent(buf, depth);
            if self.is_index_provably_in_bounds(target, index, kind) {
                writeln!(
                    buf,
                    "int64_t {} = ((int64_t)((uint8_t)(({})->data[{}])));",
                    res, tptr, ival
                )
                .unwrap();
            } else {
                writeln!(
                    buf,
                    "int64_t {} = el_string_byte_at_checked({}, {});",
                    res, tptr, ival
                )
                .unwrap();
            }
        } else {
            let idx_arg = if kind == IndexKind::Map {
                let kptr = self.emit_borrowed_operand(
                    index,
                    index_borrow,
                    index_drop_temp,
                    drop_flags,
                    ret_sink,
                    buf,
                    depth,
                    &mut post_drops,
                );
                if expr_diverges(index) {
                    self.active_temps.truncate(temp_mark);
                    return "el_nil()".into();
                }
                kptr
            } else {
                let iv = self.emit_expr(index, drop_flags, ret_sink, buf, depth);
                if expr_diverges(index) {
                    self.active_temps.truncate(temp_mark);
                    return "el_nil()".into();
                }
                iv
            };
            self.active_temps.truncate(temp_mark);
            let fn_prefix = if kind == IndexKind::Arena {
                c_type_name(&index.ty)
            } else {
                c_type_name(&target.ty)
            };
            Self::indent(buf, depth);
            writeln!(
                buf,
                "{} {} = *({}_ptr_const({}, {}));",
                c_type_name(&expr.ty),
                res,
                fn_prefix,
                tptr,
                idx_arg
            )
            .unwrap();
        }
        for (tmp, ty) in post_drops.into_iter().rev() {
            let dstmt = self.c_drop_stmt(&ty, &format!("&{}", tmp));
            if !dstmt.is_empty() {
                Self::indent(buf, depth);
                writeln!(buf, "{};", dstmt).unwrap();
            }
        }
        res
    }

    fn emit_place_ptr(
        &mut self,
        expr: &CheckedExpr,
        mutable: bool,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
        post_drops: &mut Vec<(String, Type)>,
        diverged: &mut bool,
    ) -> Option<String> {
        match &expr.kind {
            CheckedExprKind::Var { id, mode, .. } => Some(match mode {
                ParamMode::Owned => format!("&v_{}", id.0),
                ParamMode::Ref | ParamMode::Mut => format!("v_{}", id.0),
            }),
            CheckedExprKind::FieldAccess {
                target, field_idx, ..
            } => {
                let base = self.emit_place_ptr(
                    target,
                    mutable,
                    drop_flags,
                    ret_sink,
                    buf,
                    depth,
                    post_drops,
                    diverged,
                )?;
                Some(format!("(&(({})->f{}))", base, field_idx))
            }
            CheckedExprKind::Index {
                target,
                index,
                index_borrow,
                index_drop_temp,
                kind,
                ..
            } => {
                if matches!(kind, IndexKind::StringByte | IndexKind::StrViewByte) {
                    return None;
                }
                let base = self.emit_place_ptr(
                    target,
                    mutable,
                    drop_flags,
                    ret_sink,
                    buf,
                    depth,
                    post_drops,
                    diverged,
                )?;
                let idx_arg = if *kind == IndexKind::Map {
                    let kptr = self.emit_borrowed_operand(
                        index,
                        *index_borrow,
                        *index_drop_temp,
                        drop_flags,
                        ret_sink,
                        buf,
                        depth,
                        post_drops,
                    );
                    if expr_diverges(index) {
                        *diverged = true;
                        return None;
                    }
                    if *index_drop_temp && !self.prog.env.is_copy(&index.ty) {
                        if let Some(pair) = post_drops.last() {
                            self.active_temps.push(pair.clone());
                        }
                    }
                    kptr
                } else {
                    let iv = self.emit_expr(index, drop_flags, ret_sink, buf, depth);
                    if expr_diverges(index) {
                        *diverged = true;
                        return None;
                    }
                    iv
                };
                if self.is_index_provably_in_bounds(target, index, *kind) {
                    Some(format!("(&(({})->data[{}]))", base, idx_arg))
                } else {
                    let fn_prefix = if *kind == IndexKind::Arena {
                        c_type_name(&index.ty)
                    } else {
                        c_type_name(&target.ty)
                    };
                    let suffix = if mutable { "ptr_mut" } else { "ptr_const" };
                    Some(format!("{}_{}({}, {})", fn_prefix, suffix, base, idx_arg))
                }
            }
            _ => None,
        }
    }

    fn emit_borrowed_operand(
        &mut self,
        expr: &CheckedExpr,
        borrow: Option<ArgPassMode>,
        drop_temp: bool,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
        post_drops: &mut Vec<(String, Type)>,
    ) -> String {
        if borrow == Some(ArgPassMode::BorrowRef) {
            let mut diverged = false;
            if let Some(ptr) = self.emit_place_ptr(
                expr,
                false,
                drop_flags,
                ret_sink,
                buf,
                depth,
                post_drops,
                &mut diverged,
            ) {
                return ptr;
            }
            if diverged {
                return "NULL".into();
            }
        }
        let val = self.emit_expr(expr, drop_flags, ret_sink, buf, depth);
        if expr_diverges(expr) {
            return "NULL".into();
        }
        let tmp = self.fresh_tmp();
        Self::indent(buf, depth);
        writeln!(buf, "{} {} = {};", c_type_name(&expr.ty), tmp, val).unwrap();
        if drop_temp {
            post_drops.push((tmp.clone(), expr.ty.clone()));
        }
        format!("&{}", tmp)
    }

    fn emit_str_view_operand(
        &mut self,
        expr: &CheckedExpr,
        borrow: Option<ArgPassMode>,
        drop_temp: bool,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
        post_drops: &mut Vec<(String, Type)>,
    ) -> String {
        if expr.ty == Type::StrView {
            self.emit_expr(expr, drop_flags, ret_sink, buf, depth)
        } else {
            let ptr = self.emit_borrowed_operand(
                expr,
                borrow,
                drop_temp,
                drop_flags,
                ret_sink,
                buf,
                depth,
                post_drops,
            );
            if expr_diverges(expr) {
                return "((ElStrView){ .data = NULL, .len = 0 })".into();
            }
            if drop_temp && !self.prog.env.is_copy(&expr.ty) {
                if let Some((tname, tty)) = post_drops.last() {
                    self.active_temps.push((tname.clone(), tty.clone()));
                }
            }
            format!("el_str_as_view({})", ptr)
        }
    }

    fn emit_drop_uncalled_closure(
        &self,
        arg: &CheckedCallArg,
        fp_var: &str,
        buf: &mut String,
        depth: usize,
    ) {
        if let CheckedExprKind::Closure {
            mono_id, captures, ..
        } = &arg.expr.kind
        {
            if captures
                .iter()
                .any(|c| c.capture_mode == ClosureCaptureMode::Move)
            {
                Self::indent(buf, depth);
                writeln!(buf, "el_clos_{}_drop_uncalled({}.env);", mono_id, fp_var).unwrap();
            }
        }
    }

    fn emit_call_args_c(
        &mut self,
        args: &[CheckedCallArg],
        temp_mark: usize,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
        post_drops: &mut Vec<(String, Type)>,
    ) -> Option<Vec<String>> {
        let mut c_args: Vec<String> = Vec::with_capacity(args.len());

        for a in args {
            let carg = match a.pass_mode {
                ArgPassMode::Move => {
                    let val = self.emit_expr(&a.expr, drop_flags, ret_sink, buf, depth);
                    if expr_diverges(&a.expr) {
                        self.active_temps.truncate(temp_mark);
                        return None;
                    }
                    if !self.prog.env.is_copy(&a.expr.ty) {
                        let tmp = self.fresh_tmp();
                        Self::indent(buf, depth);
                        writeln!(buf, "{} {} = {};", c_type_name(&a.expr.ty), tmp, val).unwrap();
                        self.active_temps.push((tmp.clone(), a.expr.ty.clone()));
                        tmp
                    } else {
                        val
                    }
                }
                ArgPassMode::TempBorrow => {
                    let val = self.emit_expr(&a.expr, drop_flags, ret_sink, buf, depth);
                    if expr_diverges(&a.expr) {
                        self.active_temps.truncate(temp_mark);
                        return None;
                    }
                    let tmp = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", c_type_name(&a.expr.ty), tmp, val).unwrap();
                    if a.drop_temp {
                        post_drops.push((tmp.clone(), a.expr.ty.clone()));
                        self.active_temps.push((tmp.clone(), a.expr.ty.clone()));
                    }
                    if a.deref_box {
                        if let Type::Box(inner) = &a.expr.ty {
                            format!("(const {}*){}", c_type_name(inner), tmp)
                        } else {
                            format!("&{}", tmp)
                        }
                    } else {
                        format!("&{}", tmp)
                    }
                }
                ArgPassMode::BorrowRef => {
                    let mut diverged = false;
                    let ptr = self.emit_place_ptr(
                        &a.expr,
                        false,
                        drop_flags,
                        ret_sink,
                        buf,
                        depth,
                        post_drops,
                        &mut diverged,
                    );
                    if diverged {
                        self.active_temps.truncate(temp_mark);
                        return None;
                    }
                    let ptr = ptr.expect("BorrowRef must be place");
                    if a.deref_box {
                        let Type::Box(inner) = &a.expr.ty else {
                            unreachable!();
                        };
                        format!("(const {}*)(*({}))", c_type_name(inner), ptr)
                    } else {
                        ptr
                    }
                }
                ArgPassMode::BorrowMut => {
                    let mut diverged = false;
                    let ptr = self.emit_place_ptr(
                        &a.expr,
                        true,
                        drop_flags,
                        ret_sink,
                        buf,
                        depth,
                        post_drops,
                        &mut diverged,
                    );
                    if diverged {
                        self.active_temps.truncate(temp_mark);
                        return None;
                    }
                    let ptr = ptr.expect("BorrowMut must be place");
                    if a.deref_box {
                        let Type::Box(inner) = &a.expr.ty else {
                            unreachable!();
                        };
                        format!("({}*)(*({}))", c_type_name(inner), ptr)
                    } else {
                        ptr
                    }
                }
            };
            let carg = match a.view_coercion {
                ViewCoercion::None => carg,
                ViewCoercion::StrToView => format!("el_str_as_view({})", carg),
                ViewCoercion::VecToSlice => {
                    let inner = match &a.expr.ty {
                        Type::Box(b) if a.deref_box => b.as_ref(),
                        other => other,
                    };
                    let Type::Vec(elem) = inner else {
                        unreachable!();
                    };
                    let vp = self.fresh_tmp();
                    let vname = c_type_name(inner);
                    let sname = c_type_name(&Type::Slice(elem.clone()));
                    Self::indent(buf, depth);
                    writeln!(buf, "const {}* {} = {};", vname, vp, carg).unwrap();
                    format!(
                        "{}_from_ptr({}->data, (int64_t){}->len, 0, (int64_t){}->len)",
                        sname, vp, vp, vp
                    )
                }
                ViewCoercion::ArrToSlice(len) => {
                    let inner = match &a.expr.ty {
                        Type::Box(b) if a.deref_box => b.as_ref(),
                        other => other,
                    };
                    let Type::Array(elem, _) = inner else {
                        unreachable!();
                    };
                    let sname = c_type_name(&Type::Slice(elem.clone()));
                    format!(
                        "{}_from_ptr(({})->data, (int64_t){}, 0, (int64_t){})",
                        sname, carg, len, len
                    )
                }
            };
            c_args.push(carg);
        }
        Some(c_args)
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_owned_closure_call(
        &mut self,
        callee: &CheckedExpr,
        is_place: bool,
        drop_temp_callee: bool,
        args: &[CheckedCallArg],
        ret_ty: &Type,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
    ) -> String {
        let temp_mark = self.active_temps.len();
        let mut post_drops: Vec<(String, Type)> = Vec::new();
        let fcty = c_type_name(&callee.ty);
        let callee_access = if is_place {
            let mut diverged = false;
            let ptr = self.emit_place_ptr(
                callee,
                true,
                drop_flags,
                ret_sink,
                buf,
                depth,
                &mut post_drops,
                &mut diverged,
            );
            if diverged {
                self.active_temps.truncate(temp_mark);
                return "el_nil()".into();
            }
            let ptr = ptr.expect("owned closure call place");
            let fp = self.fresh_tmp();
            Self::indent(buf, depth);
            writeln!(buf, "{}* {} = {};", fcty, fp, ptr).unwrap();
            (fp, true)
        } else {
            let cal_val = self.emit_expr(callee, drop_flags, ret_sink, buf, depth);
            if expr_diverges(callee) {
                self.active_temps.truncate(temp_mark);
                return "el_nil()".into();
            }
            let fv = self.fresh_tmp();
            Self::indent(buf, depth);
            writeln!(buf, "{} {} = {};", fcty, fv, cal_val).unwrap();
            if drop_temp_callee && !self.prog.env.is_copy(&callee.ty) {
                post_drops.push((fv.clone(), callee.ty.clone()));
                self.active_temps.push((fv.clone(), callee.ty.clone()));
            }
            (fv, false)
        };

        let Some(c_args) = self.emit_call_args_c(
            args,
            temp_mark,
            drop_flags,
            ret_sink,
            buf,
            depth,
            &mut post_drops,
        ) else {
            return "el_nil()".into();
        };
        self.active_temps.truncate(temp_mark);

        let (cal_var, via_ptr) = callee_access;
        let call_str = if via_ptr {
            if c_args.is_empty() {
                format!("{}->call({}->env)", cal_var, cal_var)
            } else {
                format!(
                    "{}->call({}->env, {})",
                    cal_var,
                    cal_var,
                    c_args.join(", ")
                )
            }
        } else if c_args.is_empty() {
            format!("{}.call({}.env)", cal_var, cal_var)
        } else {
            format!("{}.call({}.env, {})", cal_var, cal_var, c_args.join(", "))
        };

        let res = self.fresh_tmp();
        Self::indent(buf, depth);
        writeln!(buf, "{} {} = {};", c_type_name(ret_ty), res, call_str).unwrap();

        for (tname, tty) in post_drops.into_iter().rev() {
            let d = self.c_drop_stmt(&tty, &format!("&{}", tname));
            if !d.is_empty() {
                Self::indent(buf, depth);
                writeln!(buf, "{};", d).unwrap();
            }
        }
        res
    }

    fn emit_call(
        &mut self,
        callee: &Callee,
        args: &[CheckedCallArg],
        ret_ty: &Type,
        call_span: Span,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
    ) -> String {
        let temp_mark = self.active_temps.len();
        let mut post_drops: Vec<(String, Type)> = Vec::new();
        let Some(c_args) = self.emit_call_args_c(
            args,
            temp_mark,
            drop_flags,
            ret_sink,
            buf,
            depth,
            &mut post_drops,
        ) else {
            return "el_nil()".into();
        };
        self.active_temps.truncate(temp_mark);

        let call_str = match callee {
            Callee::User { name, type_args } => {
                format!("{}({})", mangle_fn_name(name, type_args), c_args.join(", "))
            }
            Callee::ClosureVar { id, mode, .. } => {
                let fexpr = if *mode == ParamMode::Owned {
                    format!("v_{}", id.0)
                } else {
                    format!("(*v_{})", id.0)
                };
                if c_args.is_empty() {
                    format!("{}.call({}.env)", fexpr, fexpr)
                } else {
                    format!("{}.call({}.env, {})", fexpr, fexpr, c_args.join(", "))
                }
            }
            Callee::Builtin { kind, type_args } => match kind {
                BuiltinFn::Clone => self.c_clone_expr(&type_args[0], &c_args[0]),
                BuiltinFn::VecNew => {
                    format!("{}_new()", c_type_name(&Type::Vec(Box::new(type_args[0].clone()))))
                }
                BuiltinFn::VecWithCapacity => {
                    format!(
                        "{}_with_capacity({})",
                        c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                        c_args[0]
                    )
                }
                BuiltinFn::VecPush => format!(
                    "{}_push({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::VecWith => format!(
                    "{}_with({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::VecPop => format!(
                    "{}_pop({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::VecLen => format!(
                    "{}_len({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::VecGet => format!(
                    "{}_get({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::VecGetClone => format!(
                    "{}_get_clone({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::VecSet => format!(
                    "{}_set({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::VecClear => format!(
                    "{}_clear({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::VecReserve => format!(
                    "{}_reserve({}, {})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1]
                ),
                BuiltinFn::VecCapacity => format!(
                    "{}_capacity({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::VecIsEmpty => format!(
                    "{}_is_empty({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::VecExtendSlice => {
                    let vp = self.fresh_tmp();
                    let sl = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    let vname = c_type_name(&Type::Vec(Box::new(type_args[0].clone())));
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    Self::indent(buf, depth);
                    writeln!(buf, "{}* {} = {};", vname, vp, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", sname, sl, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.len > 0) {}_reserve({}, {}.len);", sl, vname, vp, sl)
                        .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "for (int64_t {} = 0; {} < {}.len; {}++) {{", idx, idx, sl, idx)
                        .unwrap();
                    let item_expr = self.c_clone_expr(&type_args[0], &format!("&{}.data[{}]", sl, idx));
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{}_push({}, {});", vname, vp, item_expr).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    "el_nil()".into()
                }
                BuiltinFn::VecAppend => format!(
                    "{}_append({}, {})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1]
                ),
                BuiltinFn::VecReverse => format!(
                    "{}_reverse({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::VecTruncate => format!(
                    "{}_truncate({}, {})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1]
                ),
                BuiltinFn::VecRemove => format!(
                    "{}_remove({}, {})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1]
                ),
                BuiltinFn::VecSwapRemove => format!(
                    "{}_swap_remove({}, {})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1]
                ),
                BuiltinFn::VecInsert => format!(
                    "{}_insert({}, {}, {})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1],
                    c_args[2]
                ),
                BuiltinFn::VecContains => {
                    let sl = self.fresh_tmp();
                    let np = self.fresh_tmp();
                    let found = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    let cty = c_type_name(&type_args[0]);
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", sname, sl, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "const {}* {} = {};", cty, np, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "bool {} = false;", found).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "for (int64_t {} = 0; {} < {}.len; {}++) {{", idx, idx, sl, idx)
                        .unwrap();
                    let eq_expr = if type_args[0] == Type::StrView {
                        format!("el_str_view_eq({}.data[{}], *({}))", sl, idx, np)
                    } else {
                        self.c_eq_expr(&type_args[0], &format!("&{}.data[{}]", sl, idx), &np)
                    };
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "if ({}) {{ {} = true; break; }}", eq_expr, found).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    found
                }
                BuiltinFn::VecSortBy => format!(
                    "{}_sort_by({})",
                    c_type_name(&Type::Vec(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::VecEach => {
                    let sl = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Ref, type_args[0].clone())],
                        ret: Box::new(Type::Nil),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", sname, sl, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "for (int64_t {} = 0; {} < {}.len; {}++) {{", idx, idx, sl, idx).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{}.call({}.env, &{}.data[{}]);", fp, fp, sl, idx).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    "el_nil()".into()
                }
                BuiltinFn::VecMap => {
                    let sl = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Ref, type_args[0].clone())],
                        ret: Box::new(type_args[1].clone()),
                    });
                    let vname = c_type_name(&Type::Vec(Box::new(type_args[1].clone())));
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", sname, sl, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {}_with_capacity({}.len);", vname, out, vname, sl).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "for (int64_t {} = 0; {} < {}.len; {}++) {{", idx, idx, sl, idx).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{}_push(&{}, {}.call({}.env, &{}.data[{}]));",
                        vname, out, fp, fp, sl, idx
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::VecFilter => {
                    let sl = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Ref, type_args[0].clone())],
                        ret: Box::new(Type::Bool),
                    });
                    let vname = c_type_name(&Type::Vec(Box::new(type_args[0].clone())));
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", sname, sl, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {}_new();", vname, out, vname).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "for (int64_t {} = 0; {} < {}.len; {}++) {{", idx, idx, sl, idx).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "if ({}.call({}.env, &{}.data[{}])) {{", fp, fp, sl, idx).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(
                        buf,
                        "{}_push(&{}, {});",
                        vname,
                        out,
                        self.c_clone_expr(&type_args[0], &format!("&{}.data[{}]", sl, idx))
                    )
                    .unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "}}").unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::VecFold => {
                    let sl = self.fresh_tmp();
                    let acc = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    let bname = c_type_name(&type_args[1]);
                    let fname = c_type_name(&Type::Fn {
                        params: vec![
                            (ParamMode::Owned, type_args[1].clone()),
                            (ParamMode::Ref, type_args[0].clone()),
                        ],
                        ret: Box::new(type_args[1].clone()),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", sname, sl, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", bname, acc, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[2]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "for (int64_t {} = 0; {} < {}.len; {}++) {{", idx, idx, sl, idx).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = {}.call({}.env, {}, &{}.data[{}]);",
                        acc, fp, fp, acc, sl, idx
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    acc
                }
                BuiltinFn::VecAny => {
                    let sl = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Ref, type_args[0].clone())],
                        ret: Box::new(Type::Bool),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", sname, sl, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "bool {} = false;", out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "for (int64_t {} = 0; {} < {}.len; {}++) {{", idx, idx, sl, idx).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "if ({}.call({}.env, &{}.data[{}])) {{", fp, fp, sl, idx).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "{} = true;", out).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "break;").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "}}").unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::VecAll => {
                    let sl = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Ref, type_args[0].clone())],
                        ret: Box::new(Type::Bool),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", sname, sl, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "bool {} = true;", out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "for (int64_t {} = 0; {} < {}.len; {}++) {{", idx, idx, sl, idx).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "if (!{}.call({}.env, &{}.data[{}])) {{", fp, fp, sl, idx).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "{} = false;", out).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "break;").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "}}").unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::VecFind => {
                    let sl = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Ref, type_args[0].clone())],
                        ret: Box::new(Type::Bool),
                    });
                    let opt_name = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[0].clone()],
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", sname, sl, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = ({}){{ .tag = 1 }};", opt_name, out, opt_name).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "for (int64_t {} = 0; {} < {}.len; {}++) {{", idx, idx, sl, idx).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "if ({}.call({}.env, &{}.data[{}])) {{", fp, fp, sl, idx).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};",
                        out,
                        opt_name,
                        self.c_clone_expr(&type_args[0], &format!("&{}.data[{}]", sl, idx))
                    )
                    .unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "break;").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "}}").unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::VecFindIndex => {
                    let sl = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Ref, type_args[0].clone())],
                        ret: Box::new(Type::Bool),
                    });
                    let opt_name = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![Type::Int],
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", sname, sl, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = ({}){{ .tag = 1 }};", opt_name, out, opt_name).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "for (int64_t {} = 0; {} < {}.len; {}++) {{", idx, idx, sl, idx).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "if ({}.call({}.env, &{}.data[{}])) {{", fp, fp, sl, idx).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};",
                        out, opt_name, idx
                    )
                    .unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "break;").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "}}").unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::VecAsSlice => {
                    let vp = self.fresh_tmp();
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    let vname = c_type_name(&Type::Vec(Box::new(type_args[0].clone())));
                    Self::indent(buf, depth);
                    writeln!(buf, "const {}* {} = {};", vname, vp, c_args[0]).unwrap();
                    format!(
                        "{}_from_ptr({}->data, (int64_t){}->len, 0, (int64_t){}->len)",
                        sname, vp, vp, vp
                    )
                }
                BuiltinFn::VecSlice => {
                    let vp = self.fresh_tmp();
                    let sname = c_type_name(&Type::Slice(Box::new(type_args[0].clone())));
                    let vname = c_type_name(&Type::Vec(Box::new(type_args[0].clone())));
                    Self::indent(buf, depth);
                    writeln!(buf, "const {}* {} = {};", vname, vp, c_args[0]).unwrap();
                    format!(
                        "{}_from_ptr({}->data, (int64_t){}->len, {}, {})",
                        sname, vp, vp, c_args[1], c_args[2]
                    )
                }
                BuiltinFn::ArrAsSlice => {
                    let Type::Array(elem, len) = &type_args[0] else {
                        unreachable!();
                    };
                    let sname = c_type_name(&Type::Slice(elem.clone()));
                    format!(
                        "{}_from_ptr(({})->data, (int64_t){}, 0, (int64_t){})",
                        sname, c_args[0], len, len
                    )
                }
                BuiltinFn::ArrSlice => {
                    let Type::Array(elem, len) = &type_args[0] else {
                        unreachable!();
                    };
                    let sname = c_type_name(&Type::Slice(elem.clone()));
                    format!(
                        "{}_from_ptr(({})->data, (int64_t){}, {}, {})",
                        sname, c_args[0], len, c_args[1], c_args[2]
                    )
                }
                BuiltinFn::SliceLen => format!(
                    "{}_len({})",
                    c_type_name(&Type::Slice(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::SliceIsEmpty => format!(
                    "{}_is_empty({})",
                    c_type_name(&Type::Slice(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::SliceSub => format!(
                    "{}_sub({}, {}, {})",
                    c_type_name(&Type::Slice(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1],
                    c_args[2]
                ),
                BuiltinFn::SliceGet => format!(
                    "{}_get({}, {})",
                    c_type_name(&Type::Slice(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1]
                ),
                BuiltinFn::SliceGetClone => format!(
                    "{}_get_clone({}, {})",
                    c_type_name(&Type::Slice(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1]
                ),
                BuiltinFn::SliceToVec => format!(
                    "{}_to_vec({})",
                    c_type_name(&Type::Slice(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::BoxNew => format!(
                    "{}_new({})",
                    c_type_name(&Type::Box(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::BoxUnbox => format!(
                    "{}_unbox({})",
                    c_type_name(&Type::Box(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::StrLen => format!("el_str_view_len({})", c_args[0]),
                BuiltinFn::StrIsEmpty => format!("el_str_view_is_empty({})", c_args[0]),
                BuiltinFn::StrConcat => format!("el_str_view_concat({}, {})", c_args[0], c_args[1]),
                BuiltinFn::StrEq => format!("el_str_view_eq({}, {})", c_args[0], c_args[1]),
                BuiltinFn::StrStartsWith => {
                    format!("el_str_view_starts_with({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::StrEndsWith => {
                    format!("el_str_view_ends_with({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::StrPush => format!("el_string_push({}, {})", c_args[0], c_args[1]),
                BuiltinFn::StrByteAt => {
                    format!("el_rt_str_byte_at({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::StrPushByte => {
                    format!("el_string_push_byte({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::StrCountByte => {
                    format!("el_str_view_count_byte({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::StrFindByte => format!(
                    "el_rt_str_find_byte({}, {}, {})",
                    c_args[0], c_args[1], c_args[2]
                ),
                BuiltinFn::StrFindSub => format!(
                    "el_rt_str_find_sub({}, {}, {})",
                    c_args[0], c_args[1], c_args[2]
                ),
                BuiltinFn::StrRfindByte => format!(
                    "el_rt_str_rfind_byte({}, {})",
                    c_args[0], c_args[1]
                ),
                BuiltinFn::StrRfindSub => format!(
                    "el_rt_str_rfind_sub({}, {})",
                    c_args[0], c_args[1]
                ),
                BuiltinFn::StrCmp => format!("el_str_view_cmp({}, {})", c_args[0], c_args[1]),
                BuiltinFn::StrTrim => format!("el_str_view_trim({})", c_args[0]),
                BuiltinFn::StrSplit => format!("el_rt_str_split({}, {})", c_args[0], c_args[1]),
                BuiltinFn::StrLines => format!("el_rt_str_lines({})", c_args[0]),
                BuiltinFn::StrEachSplit => {
                    let sv = self.fresh_tmp();
                    let sepv = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let pos = self.fresh_tmp();
                    let hit = self.fresh_tmp();
                    let part = self.fresh_tmp();
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Owned, Type::StrView)],
                        ret: Box::new(Type::Nil),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "ElStrView {} = {};", sv, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "ElStrView {} = {};", sepv, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[2]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.len == 0) {{", sepv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{}.call({}.env, {});", fp, fp, sv).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "int64_t {} = 0;", pos).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "while (true) {{").unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "int64_t {} = el_str_view_find_sub_raw({}, {}, {});", hit, sv, sepv, pos).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "if ({} < 0) {{", hit).unwrap();
                    Self::indent(buf, depth + 3);
                    writeln!(
                        buf,
                        "ElStrView {} = {{ ({}.data && {} < {}.len) ? ({}.data + {}) : NULL, {}.len - {} }};",
                        part, sv, pos, sv, sv, pos, sv, pos
                    )
                    .unwrap();
                    Self::indent(buf, depth + 3);
                    writeln!(buf, "{}.call({}.env, {});", fp, fp, part).unwrap();
                    Self::indent(buf, depth + 3);
                    writeln!(buf, "break;").unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "}}").unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(
                        buf,
                        "ElStrView {} = {{ ({}.data && {} > {}) ? ({}.data + {}) : NULL, {} - {} }};",
                        part, sv, hit, pos, sv, pos, hit, pos
                    )
                    .unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "{}.call({}.env, {});", fp, fp, part).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "{} = {} + {}.len;", pos, hit, sepv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "}}").unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    "el_nil()".into()
                }
                BuiltinFn::StrEachLine => {
                    let sv = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let pos = self.fresh_tmp();
                    let hit = self.fresh_tmp();
                    let end = self.fresh_tmp();
                    let tend = self.fresh_tmp();
                    let line = self.fresh_tmp();
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Owned, Type::StrView)],
                        ret: Box::new(Type::Nil),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "ElStrView {} = {};", sv, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "int64_t {} = 0;", pos).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "while ({} < {}.len) {{", pos, sv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "int64_t {} = el_str_view_find_byte_raw({}, '\\n', {});", hit, sv, pos).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "int64_t {} = {} >= 0 ? {} : {}.len;", end, hit, hit, sv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "int64_t {} = ({} > {} && {}.data[{} - 1] == '\\r') ? ({} - 1) : {};",
                        tend, end, pos, sv, end, end, end
                    )
                    .unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "ElStrView {} = {{ {} > {} ? ({}.data + {}) : NULL, {} - {} }};",
                        line, tend, pos, sv, pos, tend, pos
                    )
                    .unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{}.call({}.env, {});", fp, fp, line).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "if ({} < 0) break;", hit).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {} + 1;", pos, hit).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    "el_nil()".into()
                }
                BuiltinFn::StrToLower => format!("el_str_view_to_lower({})", c_args[0]),
                BuiltinFn::StrToUpper => format!("el_str_view_to_upper({})", c_args[0]),
                BuiltinFn::StrContains => {
                    format!("el_str_view_contains({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::StrReplace => {
                    format!("el_str_view_replace({}, {}, {})", c_args[0], c_args[1], c_args[2])
                }
                BuiltinFn::StrTrimStart => format!("el_str_view_trim_start({})", c_args[0]),
                BuiltinFn::StrTrimEnd => format!("el_str_view_trim_end({})", c_args[0]),
                BuiltinFn::StrStripPrefix => {
                    format!("el_str_view_strip_prefix({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::StrStripSuffix => {
                    format!("el_str_view_strip_suffix({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::StrRepeat => format!("el_str_view_repeat({}, {})", c_args[0], c_args[1]),
                BuiltinFn::StrJoin => format!("el_rt_str_join({}, {})", c_args[0], c_args[1]),
                BuiltinFn::StrPushInt => format!("el_str_push_int({}, {})", c_args[0], c_args[1]),
                BuiltinFn::StrPushU64 => format!("el_str_push_u64({}, {})", c_args[0], c_args[1]),
                BuiltinFn::StrPushFloat => {
                    format!("el_str_push_float({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::StrPushRepeat => {
                    format!("el_str_push_repeat({}, {}, {})", c_args[0], c_args[1], c_args[2])
                }
                BuiltinFn::CharIsAlpha => format!("el_char_is_alpha({})", c_args[0]),
                BuiltinFn::CharIsDigit => format!("el_char_is_digit({})", c_args[0]),
                BuiltinFn::CharIsAlnum => format!("el_char_is_alnum({})", c_args[0]),
                BuiltinFn::CharIsHexDigit => format!("el_char_is_hex_digit({})", c_args[0]),
                BuiltinFn::CharIsWhitespace => format!("el_char_is_whitespace({})", c_args[0]),
                BuiltinFn::CharIsUpper => format!("el_char_is_upper({})", c_args[0]),
                BuiltinFn::CharIsLower => format!("el_char_is_lower({})", c_args[0]),
                BuiltinFn::CharToLower => format!("el_char_to_lower({})", c_args[0]),
                BuiltinFn::CharToUpper => format!("el_char_to_upper({})", c_args[0]),
                BuiltinFn::StrWithCapacity => format!("el_string_with_capacity({})", c_args[0]),
                BuiltinFn::StrAsView => format!("el_str_as_view({})", c_args[0]),
                BuiltinFn::StrView => {
                    format!("el_str_view_slice({}, {}, {})", c_args[0], c_args[1], c_args[2])
                }
                BuiltinFn::StrToString => format!("el_str_view_to_string({})", c_args[0]),
                BuiltinFn::StrClear => format!("el_string_clear({})", c_args[0]),
                BuiltinFn::StrReserve => format!("el_string_reserve({}, {})", c_args[0], c_args[1]),
                BuiltinFn::StrCapacity => format!("el_string_capacity({})", c_args[0]),
                BuiltinFn::IoPrintln => format!("el_io_println({})", c_args[0]),
                BuiltinFn::IoPrint => format!("el_io_print({})", c_args[0]),
                BuiltinFn::IoEprint => format!("el_io_eprint({})", c_args[0]),
                BuiltinFn::IoEprintln => format!("el_io_eprintln({})", c_args[0]),
                BuiltinFn::IoReadLine => "el_rt_io_read_line()".into(),
                BuiltinFn::IoReadAllStdin => "el_rt_io_read_all_stdin()".into(),
                BuiltinFn::IoPrintlnInt => format!("el_io_println_int({})", c_args[0]),
                BuiltinFn::IntToString => format!("el_int_to_string({})", c_args[0]),
                BuiltinFn::IntToFloat => format!("el_int_to_float({})", c_args[0]),
                BuiltinFn::IntMin => format!("el_int_min({}, {})", c_args[0], c_args[1]),
                BuiltinFn::IntMax => format!("el_int_max({}, {})", c_args[0], c_args[1]),
                BuiltinFn::IntAbs => format!("el_int_abs({})", c_args[0]),
                BuiltinFn::IntClamp => {
                    format!("el_int_clamp({}, {}, {})", c_args[0], c_args[1], c_args[2])
                }
                BuiltinFn::IntParseHex => format!("el_rt_int_parse_hex({})", c_args[0]),
                BuiltinFn::IntParseRadix => {
                    format!("el_rt_int_parse_radix({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::U64ToString => format!("el_u64_to_string({})", c_args[0]),
                BuiltinFn::U64Parse => format!("el_rt_u64_parse({})", c_args[0]),
                BuiltinFn::U64ParseHex => format!("el_rt_u64_parse_hex({})", c_args[0]),
                BuiltinFn::U64ParseRadix => {
                    format!("el_rt_u64_parse_radix({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::FloatToString => format!("el_float_to_string({})", c_args[0]),
                BuiltinFn::FloatFormat => format!("el_float_format({}, {})", c_args[0], c_args[1]),
                BuiltinFn::FloatMin => format!("el_float_min({}, {})", c_args[0], c_args[1]),
                BuiltinFn::FloatMax => format!("el_float_max({}, {})", c_args[0], c_args[1]),
                BuiltinFn::FloatAbs => format!("el_float_abs({})", c_args[0]),
                BuiltinFn::FloatClamp => {
                    format!("el_float_clamp({}, {}, {})", c_args[0], c_args[1], c_args[2])
                }
                BuiltinFn::BoolToString => format!("el_bool_to_string({})", c_args[0]),
                BuiltinFn::IntParse => format!("el_rt_int_parse({})", c_args[0]),
                BuiltinFn::FloatParse => format!("el_rt_float_parse({})", c_args[0]),
                BuiltinFn::FsReadFile => format!("el_rt_fs_read_file({})", c_args[0]),
                BuiltinFn::FsReadFileInto => {
                    format!("el_rt_fs_read_file_into({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::FsWriteFile => {
                    format!("el_rt_fs_write_file({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::FsExists => format!("el_fs_exists({})", c_args[0]),
                BuiltinFn::FsIsDir => format!("el_fs_is_dir({})", c_args[0]),
                BuiltinFn::FsIsFile => format!("el_fs_is_file({})", c_args[0]),
                BuiltinFn::FsIsRealDir => format!("el_fs_is_real_dir({})", c_args[0]),
                BuiltinFn::FsListDir => format!("el_rt_fs_list_dir({})", c_args[0]),
                BuiltinFn::FsReadDir => format!("el_rt_fs_read_dir({})", c_args[0]),
                BuiltinFn::FsMkdir => format!("el_rt_fs_mkdir({})", c_args[0]),
                BuiltinFn::FsMkdirAll => format!("el_rt_fs_mkdir_all({})", c_args[0]),
                BuiltinFn::FsRemove => format!("el_rt_fs_remove({})", c_args[0]),
                BuiltinFn::FsRemoveAll => format!("el_rt_fs_remove_all({})", c_args[0]),
                BuiltinFn::FsRename => format!("el_rt_fs_rename({}, {})", c_args[0], c_args[1]),
                BuiltinFn::FsAppendFile => {
                    format!("el_rt_fs_append_file({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::FsCanonicalize => format!("el_rt_fs_canonicalize({})", c_args[0]),
                BuiltinFn::TimeNowSecs => "el_time_now_secs()".into(),
                BuiltinFn::TimeSleepMs => format!("el_time_sleep_ms({})", c_args[0]),
                BuiltinFn::PathJoin => format!("el_path_join({}, {})", c_args[0], c_args[1]),
                BuiltinFn::PathDirname => format!("el_path_dirname({})", c_args[0]),
                BuiltinFn::PathBasename => format!("el_path_basename({})", c_args[0]),
                BuiltinFn::PathStem => format!("el_path_stem({})", c_args[0]),
                BuiltinFn::PathExt => format!("el_path_ext({})", c_args[0]),
                BuiltinFn::PathIsAbs => format!("el_path_is_abs({})", c_args[0]),
                BuiltinFn::PathNormalize => format!("el_path_normalize({})", c_args[0]),
                BuiltinFn::OsArgs => "el_rt_os_args()".into(),
                BuiltinFn::OsExec => format!("el_rt_os_exec({}, {})", c_args[0], c_args[1]),
                BuiltinFn::OsExecCapture => {
                    format!("el_rt_os_exec_capture({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::OsEnvGet => format!("el_rt_os_env_get({})", c_args[0]),
                BuiltinFn::OsCwd => "el_rt_os_cwd()".into(),
                BuiltinFn::OsTempDir => "el_os_temp_dir()".into(),
                BuiltinFn::OsPid => "el_os_pid()".into(),
                BuiltinFn::OsExit => format!("el_os_exit({})", c_args[0]),
                BuiltinFn::OptionIsSome => format!("(({})->tag == 0)", c_args[0]),
                BuiltinFn::OptionIsNone => format!("(({})->tag == 1)", c_args[0]),
                BuiltinFn::OptionTake => {
                    let opt_name = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[0].clone()],
                    });
                    let op = self.fresh_tmp();
                    let old = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{}* {} = {};", opt_name, op, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = *{};", opt_name, old, op).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "*{} = ({}){{ .tag = 1 }};", op, opt_name).unwrap();
                    old
                }
                BuiltinFn::OptionUnwrapOr => {
                    let opt_name = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[0].clone()],
                    });
                    let tname = c_type_name(&type_args[0]);
                    let ov = self.fresh_tmp();
                    let dv = self.fresh_tmp();
                    let res = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", opt_name, ov, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", tname, dv, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", tname, res).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", ov).unwrap();
                    if !self.prog.env.is_copy(&type_args[0]) {
                        let dd = self.c_drop_stmt(&type_args[0], &format!("&{}", dv));
                        if !dd.is_empty() {
                            Self::indent(buf, depth + 1);
                            writeln!(buf, "{};", dd).unwrap();
                        }
                    }
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {}.data.v0.f0;", res, ov).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {};", res, dv).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    res
                }
                BuiltinFn::OptionMap => {
                    let ov = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let r = self.fresh_tmp();
                    let opt_in = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[0].clone()],
                    });
                    let opt_out = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[1].clone()],
                    });
                    let bname = c_type_name(&type_args[1]);
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Owned, type_args[0].clone())],
                        ret: Box::new(type_args[1].clone()),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", opt_in, ov, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", opt_out, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", ov).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} {} = {}.call({}.env, {}.data.v0.f0);", bname, r, fp, fp, ov).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};",
                        out, opt_out, r
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    self.emit_drop_uncalled_closure(&args[1], &fp, buf, depth + 1);
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = ({}){{ .tag = 1 }};", out, opt_out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::OptionAndThen => {
                    let ov = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let opt_in = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[0].clone()],
                    });
                    let opt_out_ty = Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[1].clone()],
                    };
                    let opt_out = c_type_name(&opt_out_ty);
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Owned, type_args[0].clone())],
                        ret: Box::new(opt_out_ty),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", opt_in, ov, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", opt_out, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", ov).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {}.call({}.env, {}.data.v0.f0);", out, fp, fp, ov).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    self.emit_drop_uncalled_closure(&args[1], &fp, buf, depth + 1);
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = ({}){{ .tag = 1 }};", out, opt_out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::OptionOrElse => {
                    let ov = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let opt_ty = Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[0].clone()],
                    };
                    let opt_name = c_type_name(&opt_ty);
                    let fname = c_type_name(&Type::Fn {
                        params: vec![],
                        ret: Box::new(opt_ty),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", opt_name, ov, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", opt_name, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", ov).unwrap();
                    self.emit_drop_uncalled_closure(&args[1], &fp, buf, depth + 1);
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {};", out, ov).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {}.call({}.env);", out, fp, fp).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::OptionUnwrapOrElse => {
                    let ov = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let opt_name = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[0].clone()],
                    });
                    let tname = c_type_name(&type_args[0]);
                    let fname = c_type_name(&Type::Fn {
                        params: vec![],
                        ret: Box::new(type_args[0].clone()),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", opt_name, ov, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", tname, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", ov).unwrap();
                    self.emit_drop_uncalled_closure(&args[1], &fp, buf, depth + 1);
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {}.data.v0.f0;", out, ov).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {}.call({}.env);", out, fp, fp).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::OptionOkOr => {
                    let ov = self.fresh_tmp();
                    let ev = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let opt_name = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[0].clone()],
                    });
                    let res_name = c_type_name(&Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[0].clone(), type_args[1].clone()],
                    });
                    let ename = c_type_name(&type_args[1]);
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", opt_name, ov, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", ename, ev, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", res_name, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", ov).unwrap();
                    if !self.prog.env.is_copy(&type_args[1]) {
                        let de = self.c_drop_stmt(&type_args[1], &format!("&{}", ev));
                        if !de.is_empty() {
                            Self::indent(buf, depth + 1);
                            writeln!(buf, "{};", de).unwrap();
                        }
                    }
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {}.data.v0.f0 }} }} }};",
                        out, res_name, ov
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 1, .data = {{ .v1 = {{ .f0 = {} }} }} }};",
                        out, res_name, ev
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::OptionOkOrElse => {
                    let ov = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let er = self.fresh_tmp();
                    let opt_name = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[0].clone()],
                    });
                    let res_name = c_type_name(&Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[0].clone(), type_args[1].clone()],
                    });
                    let ename = c_type_name(&type_args[1]);
                    let fname = c_type_name(&Type::Fn {
                        params: vec![],
                        ret: Box::new(type_args[1].clone()),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", opt_name, ov, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", res_name, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", ov).unwrap();
                    self.emit_drop_uncalled_closure(&args[1], &fp, buf, depth + 1);
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {}.data.v0.f0 }} }} }};",
                        out, res_name, ov
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} {} = {}.call({}.env);", ename, er, fp, fp).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 1, .data = {{ .v1 = {{ .f0 = {} }} }} }};",
                        out, res_name, er
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::ResultIsOk => format!("(({})->tag == 0)", c_args[0]),
                BuiltinFn::ResultIsErr => format!("(({})->tag == 1)", c_args[0]),
                BuiltinFn::ResultUnwrapOr => {
                    let res_name = c_type_name(&Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[0].clone(), type_args[1].clone()],
                    });
                    let ok_name = c_type_name(&type_args[0]);
                    let rv = self.fresh_tmp();
                    let dv = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", res_name, rv, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", ok_name, dv, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", ok_name, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", rv).unwrap();
                    if !self.prog.env.is_copy(&type_args[0]) {
                        let dd = self.c_drop_stmt(&type_args[0], &format!("&{}", dv));
                        if !dd.is_empty() {
                            Self::indent(buf, depth + 1);
                            writeln!(buf, "{};", dd).unwrap();
                        }
                    }
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {}.data.v0.f0;", out, rv).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    if !self.prog.env.is_copy(&type_args[1]) {
                        let de = self.c_drop_stmt(&type_args[1], &format!("&{}.data.v1.f0", rv));
                        if !de.is_empty() {
                            Self::indent(buf, depth + 1);
                            writeln!(buf, "{};", de).unwrap();
                        }
                    }
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {};", out, dv).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::ResultOk => {
                    let res_name = c_type_name(&Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[0].clone(), type_args[1].clone()],
                    });
                    let opt_name = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[0].clone()],
                    });
                    let rv = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", res_name, rv, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", opt_name, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", rv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {}.data.v0.f0 }} }} }};",
                        out, opt_name, rv
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    if !self.prog.env.is_copy(&type_args[1]) {
                        let de = self.c_drop_stmt(&type_args[1], &format!("&{}.data.v1.f0", rv));
                        if !de.is_empty() {
                            Self::indent(buf, depth + 1);
                            writeln!(buf, "{};", de).unwrap();
                        }
                    }
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = ({}){{ .tag = 1 }};", out, opt_name).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::ResultErr => {
                    let res_name = c_type_name(&Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[0].clone(), type_args[1].clone()],
                    });
                    let opt_name = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[1].clone()],
                    });
                    let rv = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", res_name, rv, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", opt_name, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 1) {{", rv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {}.data.v1.f0 }} }} }};",
                        out, opt_name, rv
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    if !self.prog.env.is_copy(&type_args[0]) {
                        let dok = self.c_drop_stmt(&type_args[0], &format!("&{}.data.v0.f0", rv));
                        if !dok.is_empty() {
                            Self::indent(buf, depth + 1);
                            writeln!(buf, "{};", dok).unwrap();
                        }
                    }
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = ({}){{ .tag = 1 }};", out, opt_name).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::ResultMap => {
                    let rv = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let r = self.fresh_tmp();
                    let res_in = c_type_name(&Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[0].clone(), type_args[1].clone()],
                    });
                    let res_out = c_type_name(&Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[2].clone(), type_args[1].clone()],
                    });
                    let bname = c_type_name(&type_args[2]);
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Owned, type_args[0].clone())],
                        ret: Box::new(type_args[2].clone()),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", res_in, rv, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", res_out, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", rv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} {} = {}.call({}.env, {}.data.v0.f0);", bname, r, fp, fp, rv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};",
                        out, res_out, r
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    self.emit_drop_uncalled_closure(&args[1], &fp, buf, depth + 1);
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 1, .data = {{ .v1 = {{ .f0 = {}.data.v1.f0 }} }} }};",
                        out, res_out, rv
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::ResultMapErr => {
                    let rv = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let er = self.fresh_tmp();
                    let res_in = c_type_name(&Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[0].clone(), type_args[1].clone()],
                    });
                    let res_out = c_type_name(&Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[0].clone(), type_args[2].clone()],
                    });
                    let e2name = c_type_name(&type_args[2]);
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Owned, type_args[1].clone())],
                        ret: Box::new(type_args[2].clone()),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", res_in, rv, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", res_out, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", rv).unwrap();
                    self.emit_drop_uncalled_closure(&args[1], &fp, buf, depth + 1);
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {}.data.v0.f0 }} }} }};",
                        out, res_out, rv
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} {} = {}.call({}.env, {}.data.v1.f0);", e2name, er, fp, fp, rv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 1, .data = {{ .v1 = {{ .f0 = {} }} }} }};",
                        out, res_out, er
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::ResultAndThen => {
                    let rv = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let res_in = c_type_name(&Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[0].clone(), type_args[1].clone()],
                    });
                    let res_out_ty = Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[2].clone(), type_args[1].clone()],
                    };
                    let res_out = c_type_name(&res_out_ty);
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Owned, type_args[0].clone())],
                        ret: Box::new(res_out_ty),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", res_in, rv, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", res_out, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", rv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {}.call({}.env, {}.data.v0.f0);", out, fp, fp, rv).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    self.emit_drop_uncalled_closure(&args[1], &fp, buf, depth + 1);
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 1, .data = {{ .v1 = {{ .f0 = {}.data.v1.f0 }} }} }};",
                        out, res_out, rv
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::ResultUnwrapOrElse => {
                    let rv = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let out = self.fresh_tmp();
                    let res_name = c_type_name(&Type::Adt {
                        name: "Result".into(),
                        args: vec![type_args[0].clone(), type_args[1].clone()],
                    });
                    let ok_name = c_type_name(&type_args[0]);
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Owned, type_args[1].clone())],
                        ret: Box::new(type_args[0].clone()),
                    });
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", res_name, rv, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", ok_name, out).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if ({}.tag == 0) {{", rv).unwrap();
                    self.emit_drop_uncalled_closure(&args[1], &fp, buf, depth + 1);
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {}.data.v0.f0;", out, rv).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = {}.call({}.env, {}.data.v1.f0);", out, fp, fp, rv).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    out
                }
                BuiltinFn::MapNew => format!(
                    "{}_new()",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    ))
                ),
                BuiltinFn::MapWithCapacity => format!(
                    "{}_with_capacity({})",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    )),
                    c_args[0]
                ),
                BuiltinFn::MapSet => format!(
                    "{}_set({})",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    )),
                    c_args.join(", ")
                ),
                BuiltinFn::MapHas => format!(
                    "{}_has({})",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    )),
                    c_args.join(", ")
                ),
                BuiltinFn::MapGet => format!(
                    "{}_get({})",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    )),
                    c_args.join(", ")
                ),
                BuiltinFn::MapGetClone => format!(
                    "{}_get_clone({})",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    )),
                    c_args.join(", ")
                ),
                BuiltinFn::MapRemove => format!(
                    "{}_remove({})",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    )),
                    c_args.join(", ")
                ),
                BuiltinFn::MapClear => format!(
                    "{}_clear({})",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    )),
                    c_args[0]
                ),
                BuiltinFn::MapLen => format!(
                    "{}_len({})",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    )),
                    c_args.join(", ")
                ),
                BuiltinFn::MapIsEmpty => format!(
                    "{}_is_empty({})",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    )),
                    c_args[0]
                ),
                BuiltinFn::MapKeys => format!(
                    "{}_keys({})",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    )),
                    c_args.join(", ")
                ),
                BuiltinFn::MapValues => format!(
                    "{}_values({})",
                    c_type_name(&Type::Map(
                        Box::new(type_args[0].clone()),
                        Box::new(type_args[1].clone())
                    )),
                    c_args.join(", ")
                ),
                BuiltinFn::MapEach => {
                    let kty = &type_args[0];
                    let vty = &type_args[1];
                    let mname = c_type_name(&Type::Map(
                        Box::new(kty.clone()),
                        Box::new(vty.clone()),
                    ));
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Ref, kty.clone()), (ParamMode::Ref, vty.clone())],
                        ret: Box::new(Type::Nil),
                    });
                    let mp = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "const {}* {} = {};", mname, mp, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(
                        buf,
                        "for (size_t {} = 0; {} < {}->cap; {}++) {{",
                        idx, idx, mp, idx
                    )
                    .unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "if ({}->states[{}] == 1) {{", mp, idx).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(
                        buf,
                        "{}.call({}.env, &{}->keys[{}], &{}->vals[{}]);",
                        fp, fp, mp, idx, mp, idx
                    )
                    .unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "}}").unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    "el_nil()".into()
                }
                BuiltinFn::MapUpdate => {
                    let kty = &type_args[0];
                    let vty = &type_args[1];
                    let mname = c_type_name(&Type::Map(
                        Box::new(kty.clone()),
                        Box::new(vty.clone()),
                    ));
                    let ck = c_type_name(kty);
                    let cv = c_type_name(vty);
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Owned, vty.clone())],
                        ret: Box::new(vty.clone()),
                    });
                    let mp = self.fresh_tmp();
                    let kv = self.fresh_tmp();
                    let defv = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let ncap = self.fresh_tmp();
                    let mask = self.fresh_tmp();
                    let idx = self.fresh_tmp();
                    let first_tomb = self.fresh_tmp();
                    let found = self.fresh_tmp();
                    let oldv = self.fresh_tmp();
                    let slot = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{}* {} = {};", mname, mp, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", ck, kv, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", cv, defv, c_args[2]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[3]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(
                        buf,
                        "if ({}->cap == 0 || ({}->filled + 1) * 4 >= {}->cap * 3) {{",
                        mp, mp, mp
                    )
                    .unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "size_t {} = {}->cap == 0 ? 8 : (({}->len + 1) * 4 >= {}->cap * 3 ? {}->cap * 2 : {}->cap);",
                        ncap, mp, mp, mp, mp, mp
                    )
                    .unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{}_rehash({}, {});", mname, mp, ncap).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "size_t {} = {}->cap - 1;", mask, mp).unwrap();
                    Self::indent(buf, depth);
                    writeln!(
                        buf,
                        "size_t {} = (size_t)({} & {});",
                        idx,
                        self.c_hash_expr(kty, &format!("&{}", kv)),
                        mask
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "size_t {} = (size_t)-1;", first_tomb).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "bool {} = false;", found).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "while ({}->states[{}] != 0) {{", mp, idx).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "if ({}->states[{}] == 1 && {}) {{",
                        mp,
                        idx,
                        self.c_eq_expr(kty, &format!("&{}->keys[{}]", mp, idx), &format!("&{}", kv))
                    )
                    .unwrap();
                    if !self.prog.env.is_copy(kty) {
                        let dk = self.c_drop_stmt(kty, &format!("&{}", kv));
                        if !dk.is_empty() {
                            Self::indent(buf, depth + 2);
                            writeln!(buf, "{};", dk).unwrap();
                        }
                    }
                    if !self.prog.env.is_copy(vty) {
                        let dd = self.c_drop_stmt(vty, &format!("&{}", defv));
                        if !dd.is_empty() {
                            Self::indent(buf, depth + 2);
                            writeln!(buf, "{};", dd).unwrap();
                        }
                    }
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "{} {} = {}->vals[{}];", cv, oldv, mp, idx).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(
                        buf,
                        "{}->vals[{}] = {}.call({}.env, {});",
                        mp, idx, fp, fp, oldv
                    )
                    .unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "{} = true;", found).unwrap();
                    Self::indent(buf, depth + 2);
                    writeln!(buf, "break;").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "}}").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "if ({}->states[{}] == 2 && {} == (size_t)-1) {} = {};",
                        mp, idx, first_tomb, first_tomb, idx
                    )
                    .unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = ({} + 1) & {};", idx, idx, mask).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if (!{}) {{", found).unwrap();
                    self.emit_drop_uncalled_closure(&args[3], &fp, buf, depth + 1);
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "size_t {} = {} != (size_t)-1 ? {} : {};",
                        slot, first_tomb, first_tomb, idx
                    )
                    .unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "if ({}->states[{}] == 0) {}->filled++;", mp, slot, mp).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{}->states[{}] = 1;", mp, slot).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{}->keys[{}] = {};", mp, slot, kv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{}->vals[{}] = {};", mp, slot, defv).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{}->len++;", mp).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    "el_nil()".into()
                }
                BuiltinFn::PoolNew => format!(
                    "{}_new()",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone())))
                ),
                BuiltinFn::PoolWithCapacity => format!(
                    "{}_with_capacity({})",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::PoolInsert => format!(
                    "{}_insert({})",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::PoolRemove => format!(
                    "{}_remove({})",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::PoolContains => format!(
                    "{}_contains({})",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::PoolGet => format!(
                    "{}_get({})",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::PoolGetClone => format!(
                    "{}_get_clone({})",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::PoolSet => format!(
                    "{}_set({})",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::PoolLen => format!(
                    "{}_len({})",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::PoolIsEmpty => format!(
                    "{}_is_empty({})",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::PoolHandles => format!(
                    "{}_handles({})",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::PoolClear => format!(
                    "{}_clear({})",
                    c_type_name(&Type::Pool(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::ArenaNew => "el_arena_new()".into(),
                BuiltinFn::ArenaWithCapacity => {
                    format!("el_arena_with_capacity({})", c_args[0])
                }
                BuiltinFn::ArenaFixed => format!("el_arena_fixed({})", c_args[0]),
                BuiltinFn::ArenaAlloc => format!(
                    "{}_alloc({})",
                    c_type_name(&Type::ArenaRef(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaTryAlloc => format!(
                    "{}_try_alloc({})",
                    c_type_name(&Type::ArenaRef(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaGet => format!(
                    "{}_get({})",
                    c_type_name(&Type::ArenaRef(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaGetClone => format!(
                    "{}_get_clone({})",
                    c_type_name(&Type::ArenaRef(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaSet => format!(
                    "{}_set({})",
                    c_type_name(&Type::ArenaRef(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaContains => format!(
                    "{}_contains({})",
                    c_type_name(&Type::ArenaRef(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaAllocSlice => format!(
                    "{}_alloc_slice({})",
                    c_type_name(&Type::ArenaSlice(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaTryAllocSlice => format!(
                    "{}_try_alloc_slice({})",
                    c_type_name(&Type::ArenaSlice(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaAllocRepeat => format!(
                    "{}_alloc_repeat({})",
                    c_type_name(&Type::ArenaSlice(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaTryAllocRepeat => format!(
                    "{}_try_alloc_repeat({})",
                    c_type_name(&Type::ArenaSlice(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaSlice => format!(
                    "{}_view({})",
                    c_type_name(&Type::ArenaSlice(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaSliceLen => format!(
                    "{}_len({})",
                    c_type_name(&Type::ArenaSlice(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaSliceGet => format!(
                    "{}_get({})",
                    c_type_name(&Type::ArenaSlice(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaSliceGetClone => format!(
                    "{}_get_clone({})",
                    c_type_name(&Type::ArenaSlice(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaSliceSet => format!(
                    "{}_set({})",
                    c_type_name(&Type::ArenaSlice(Box::new(type_args[0].clone()))),
                    c_args.join(", ")
                ),
                BuiltinFn::ArenaAllocStr => {
                    format!("el_arena_alloc_str({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::ArenaTryAllocStr => {
                    let opt_name = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![Type::ArenaStr],
                    });
                    let ap = self.fresh_tmp();
                    let sv = self.fresh_tmp();
                    let raw = self.fresh_tmp();
                    let res = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "ElArena* {} = {};", ap, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "ElStrView {} = {};", sv, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "ElArenaStr {};", raw).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", opt_name, res).unwrap();
                    Self::indent(buf, depth);
                    writeln!(
                        buf,
                        "if (el_arena_try_alloc_str_raw({}, {}, &{})) {{",
                        ap, sv, raw
                    )
                    .unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};",
                        res, opt_name, raw
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = ({}){{ .tag = 1 }};", res, opt_name).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    res
                }
                BuiltinFn::ArenaConcatStr => format!(
                    "el_arena_concat_str({}, {}, {})",
                    c_args[0], c_args[1], c_args[2]
                ),
                BuiltinFn::ArenaStr => {
                    format!("el_arena_str_view({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::ArenaMark => format!("el_arena_mark({})", c_args[0]),
                BuiltinFn::ArenaRewind => {
                    format!("el_arena_rewind({}, {})", c_args[0], c_args[1])
                }
                BuiltinFn::ArenaScope => {
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Mut, Type::Arena)],
                        ret: Box::new(type_args[0].clone()),
                    });
                    let rname = c_type_name(&type_args[0]);
                    let ap = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let mk = self.fresh_tmp();
                    let res = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "ElArena* {} = {};", ap, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "ElArenaMark {} = el_arena_mark({});", mk, ap).unwrap();
                    Self::indent(buf, depth);
                    writeln!(
                        buf,
                        "{} {} = {}.call({}.env, {});",
                        rname, res, fp, fp, ap
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "el_arena_rewind({}, {});", ap, mk).unwrap();
                    res
                }
                BuiltinFn::ArenaReset => format!("el_arena_reset({})", c_args[0]),
                BuiltinFn::ArenaClear => format!("el_arena_clear({})", c_args[0]),
                BuiltinFn::ArenaBytesUsed => format!("el_arena_bytes_used({})", c_args[0]),
                BuiltinFn::ArenaBytesAllocated => {
                    format!("el_arena_bytes_allocated({})", c_args[0])
                }
                BuiltinFn::ArenaChunkCount => format!("el_arena_chunk_count({})", c_args[0]),
                BuiltinFn::MutexNew => format!(
                    "{}_new({})",
                    c_type_name(&Type::Mutex(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::MutexWith => {
                    let mname = c_type_name(&Type::Mutex(Box::new(type_args[0].clone())));
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Mut, type_args[0].clone())],
                        ret: Box::new(type_args[1].clone()),
                    });
                    let rname = c_type_name(&type_args[1]);
                    let mp = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let res = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "const {}* {} = {};", mname, mp, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "pthread_mutex_lock(&{}->inner->mu);", mp).unwrap();
                    Self::indent(buf, depth);
                    writeln!(
                        buf,
                        "{} {} = {}.call({}.env, &{}->inner->value);",
                        rname, res, fp, fp, mp
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "pthread_mutex_unlock(&{}->inner->mu);", mp).unwrap();
                    res
                }
                BuiltinFn::MutexTryWith => {
                    let mname = c_type_name(&Type::Mutex(Box::new(type_args[0].clone())));
                    let fname = c_type_name(&Type::Fn {
                        params: vec![(ParamMode::Mut, type_args[0].clone())],
                        ret: Box::new(type_args[1].clone()),
                    });
                    let rname = c_type_name(&type_args[1]);
                    let opt_name = c_type_name(&Type::Adt {
                        name: "Option".into(),
                        args: vec![type_args[1].clone()],
                    });
                    let mp = self.fresh_tmp();
                    let fp = self.fresh_tmp();
                    let res = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "const {}* {} = {};", mname, mp, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = {};", fname, fp, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {};", opt_name, res).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "if (pthread_mutex_trylock(&{}->inner->mu) == 0) {{", mp).unwrap();
                    let inner_res = self.fresh_tmp();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} {} = {}.call({}.env, &{}->inner->value);",
                        rname, inner_res, fp, fp, mp
                    )
                    .unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "pthread_mutex_unlock(&{}->inner->mu);", mp).unwrap();
                    Self::indent(buf, depth + 1);
                    writeln!(
                        buf,
                        "{} = ({}){{ .tag = 0, .data = {{ .v0 = {{ .f0 = {} }} }} }};",
                        res, opt_name, inner_res
                    )
                    .unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}} else {{").unwrap();
                    self.emit_drop_uncalled_closure(&args[1], &fp, buf, depth + 1);
                    Self::indent(buf, depth + 1);
                    writeln!(buf, "{} = ({}){{ .tag = 1 }};", res, opt_name).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                    res
                }
                BuiltinFn::MutexGet => format!(
                    "{}_get({})",
                    c_type_name(&Type::Mutex(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::MutexGetClone => format!(
                    "{}_get_clone({})",
                    c_type_name(&Type::Mutex(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::MutexSet => format!(
                    "{}_set({}, {})",
                    c_type_name(&Type::Mutex(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1]
                ),
                BuiltinFn::MutexReplace => format!(
                    "{}_replace({}, {})",
                    c_type_name(&Type::Mutex(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1]
                ),
                BuiltinFn::ThreadJoin => format!(
                    "{}_join({})",
                    c_type_name(&Type::Thread(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::ThreadCpuCount => "el_thread_cpu_count()".into(),
                BuiltinFn::ChanNew => format!(
                    "{}_new({})",
                    c_type_name(&Type::Chan(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::ChanUnbounded => format!(
                    "{}_unbounded()",
                    c_type_name(&Type::Chan(Box::new(type_args[0].clone())))
                ),
                BuiltinFn::ChanSend => format!(
                    "{}_send({}, {})",
                    c_type_name(&Type::Chan(Box::new(type_args[0].clone()))),
                    c_args[0],
                    c_args[1]
                ),
                BuiltinFn::ChanRecv => format!(
                    "{}_recv({})",
                    c_type_name(&Type::Chan(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::ChanClose => format!(
                    "{}_close({})",
                    c_type_name(&Type::Chan(Box::new(type_args[0].clone()))),
                    c_args[0]
                ),
                BuiltinFn::WgNew => "el_wg_new()".into(),
                BuiltinFn::WgAdd => format!("el_wg_add({}, {})", c_args[0], c_args[1]),
                BuiltinFn::WgDone => format!("el_wg_done({})", c_args[0]),
                BuiltinFn::WgWait => format!("el_wg_wait({})", c_args[0]),
                BuiltinFn::Debug => self.c_debug_expr(&type_args[0], &c_args[0]),
                BuiltinFn::Echo => format!("el_echo_finish({})", self.c_debug_expr(&type_args[0], &c_args[0])),
                BuiltinFn::Display => {
                    if type_args[0] == Type::String {
                        format!("el_string_clone({})", c_args[0])
                    } else if type_args[0] == Type::StrView {
                        format!("el_str_view_to_string(*({}))", c_args[0])
                    } else {
                        self.c_debug_expr(&type_args[0], &c_args[0])
                    }
                }
                BuiltinFn::MemSwap => {
                    let cty = c_type_name(&type_args[0]);
                    let p0 = self.fresh_tmp();
                    let p1 = self.fresh_tmp();
                    let sw = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{}* {} = {};", cty, p0, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{}* {} = {};", cty, p1, c_args[1]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = *{};", cty, sw, p0).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "*{} = *{};", p0, p1).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "*{} = {};", p1, sw).unwrap();
                    "el_nil()".into()
                }
                BuiltinFn::MemReplace => {
                    let cty = c_type_name(&type_args[0]);
                    let p0 = self.fresh_tmp();
                    let old = self.fresh_tmp();
                    Self::indent(buf, depth);
                    writeln!(buf, "{}* {} = {};", cty, p0, c_args[0]).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "{} {} = *{};", cty, old, p0).unwrap();
                    Self::indent(buf, depth);
                    writeln!(buf, "*{} = {};", p0, c_args[1]).unwrap();
                    old
                }
                BuiltinFn::NumCast => {
                    format!("(({})({}))", c_type_name(&type_args[0]), c_args[0])
                }
                BuiltinFn::BitNot => {
                    format!("(({})(~({})))", c_type_name(ret_ty), c_args[0])
                }
                BuiltinFn::BitAnd => {
                    format!("(({})(({}) & ({})))", c_type_name(ret_ty), c_args[0], c_args[1])
                }
                BuiltinFn::BitOr => {
                    format!("(({})(({}) | ({})))", c_type_name(ret_ty), c_args[0], c_args[1])
                }
                BuiltinFn::BitXor => {
                    format!("(({})(({}) ^ ({})))", c_type_name(ret_ty), c_args[0], c_args[1])
                }
                BuiltinFn::BitShl | BuiltinFn::BitShr => {
                    let width = ret_ty.int_bit_width().unwrap_or(64);
                    let shift_check = if args[1].expr.ty.is_unsigned_int() {
                        format!("el_check_shift_u((uint64_t)({}), {}ULL)", c_args[1], width)
                    } else {
                        format!("el_check_shift_s((int64_t)({}), {}ULL)", c_args[1], width)
                    };
                    if *kind == BuiltinFn::BitShl {
                        let u_cast = match ret_ty {
                            Type::Int | Type::U64 => "uint64_t",
                            _ => "uint32_t",
                        };
                        format!(
                            "(({})((({})({})) << ({})))",
                            c_type_name(ret_ty),
                            u_cast,
                            c_args[0],
                            shift_check
                        )
                    } else {
                        format!("(({})(({}) >> ({})))", c_type_name(ret_ty), c_args[0], shift_check)
                    }
                }
                BuiltinFn::Assert => {
                    let (file, line) = self
                        .source_map
                        .lookup(call_span.start)
                        .unwrap_or(("<unknown>", 0));
                    let file_lit = c_string_literal(file);
                    let msg_expr = if c_args.len() == 2 {
                        c_args[1].clone()
                    } else {
                        "((ElStrView){ .data = NULL, .len = 0 })".into()
                    };
                    Self::indent(buf, depth);
                    writeln!(
                        buf,
                        "if (!({})) el_assert_fail({}, (int64_t){}, {});",
                        c_args[0], file_lit, line, msg_expr
                    )
                    .unwrap();
                    "el_nil()".into()
                }
                BuiltinFn::AssertEq | BuiltinFn::AssertNe => {
                    let (file, line) = self
                        .source_map
                        .lookup(call_span.start)
                        .unwrap_or(("<unknown>", 0));
                    let file_lit = c_string_literal(file);
                    let expect_eq = *kind == BuiltinFn::AssertEq;
                    let eq_ty = &type_args[0];
                    if *eq_ty == Type::StrView {
                        let al = self.fresh_tmp();
                        let ar = self.fresh_tmp();
                        Self::indent(buf, depth);
                        writeln!(buf, "ElStrView {} = {};", al, c_args[0]).unwrap();
                        Self::indent(buf, depth);
                        writeln!(buf, "ElStrView {} = {};", ar, c_args[1]).unwrap();
                        let cond = if expect_eq {
                            format!("!el_str_view_eq({}, {})", al, ar)
                        } else {
                            format!("el_str_view_eq({}, {})", al, ar)
                        };
                        Self::indent(buf, depth);
                        writeln!(buf, "if ({}) {{", cond).unwrap();
                        let dl = self.fresh_tmp();
                        let dr = self.fresh_tmp();
                        Self::indent(buf, depth + 1);
                        writeln!(buf, "ElString {} = el_str_view_debug(&{});", dl, al).unwrap();
                        Self::indent(buf, depth + 1);
                        writeln!(buf, "ElString {} = el_str_view_debug(&{});", dr, ar).unwrap();
                        Self::indent(buf, depth + 1);
                        writeln!(
                            buf,
                            "el_assert_eq_fail({}, (int64_t){}, {}, el_str_as_view(&{}), el_str_as_view(&{}));",
                            file_lit, line, expect_eq, dl, dr
                        )
                        .unwrap();
                        Self::indent(buf, depth);
                        writeln!(buf, "}}").unwrap();
                    } else {
                        let cty = c_type_name(eq_ty);
                        let al = self.fresh_tmp();
                        let ar = self.fresh_tmp();
                        Self::indent(buf, depth);
                        writeln!(buf, "const {}* {} = {};", cty, al, c_args[0]).unwrap();
                        Self::indent(buf, depth);
                        writeln!(buf, "const {}* {} = {};", cty, ar, c_args[1]).unwrap();
                        let eq_expr = self.c_eq_expr(eq_ty, &al, &ar);
                        let cond = if expect_eq {
                            format!("!({})", eq_expr)
                        } else {
                            eq_expr
                        };
                        Self::indent(buf, depth);
                        writeln!(buf, "if ({}) {{", cond).unwrap();
                        let dl = self.fresh_tmp();
                        let dr = self.fresh_tmp();
                        Self::indent(buf, depth + 1);
                        writeln!(
                            buf,
                            "ElString {} = {};",
                            dl,
                            self.c_debug_expr(eq_ty, &al)
                        )
                        .unwrap();
                        Self::indent(buf, depth + 1);
                        writeln!(
                            buf,
                            "ElString {} = {};",
                            dr,
                            self.c_debug_expr(eq_ty, &ar)
                        )
                        .unwrap();
                        Self::indent(buf, depth + 1);
                        writeln!(
                            buf,
                            "el_assert_eq_fail({}, (int64_t){}, {}, el_str_as_view(&{}), el_str_as_view(&{}));",
                            file_lit, line, expect_eq, dl, dr
                        )
                        .unwrap();
                        Self::indent(buf, depth);
                        writeln!(buf, "}}").unwrap();
                    }
                    "el_nil()".into()
                }
            },
        };

        let res = self.fresh_tmp();
        Self::indent(buf, depth);
        writeln!(buf, "{} {} = {};", c_type_name(ret_ty), res, call_str).unwrap();

        for (tname, tty) in post_drops {
            let d = self.c_drop_stmt(&tty, &format!("&{}", tname));
            if !d.is_empty() {
                Self::indent(buf, depth);
                writeln!(buf, "{};", d).unwrap();
            }
        }
        res
    }

    fn emit_case(
        &mut self,
        scrutinee: &CheckedExpr,
        scrutinee_borrowed: bool,
        arms: &[CheckedCaseArm],
        res_ty: &Type,
        drop_flags: &HashSet<VarId>,
        ret_sink: Option<&str>,
        buf: &mut String,
        depth: usize,
    ) -> String {
        let mut place_drops: Vec<(String, Type)> = Vec::new();
        let mut temp_scrut_drop: Option<(String, Type)> = None;
        let temp_mark = self.active_temps.len();
        let scrut_expr = if scrutinee_borrowed {
            let mut diverged = false;
            if let Some(ptr) = self.emit_place_ptr(
                scrutinee,
                false,
                drop_flags,
                ret_sink,
                buf,
                depth,
                &mut place_drops,
                &mut diverged,
            ) {
                ptr
            } else if diverged {
                self.active_temps.truncate(temp_mark);
                return "el_nil()".into();
            } else {
                let val = self.emit_expr(scrutinee, drop_flags, ret_sink, buf, depth);
                if expr_diverges(scrutinee) {
                    self.active_temps.truncate(temp_mark);
                    return "el_nil()".into();
                }
                let tmp = self.fresh_tmp();
                Self::indent(buf, depth);
                writeln!(buf, "{} {} = {};", c_type_name(&scrutinee.ty), tmp, val).unwrap();
                if !self.prog.env.is_copy(&scrutinee.ty) {
                    temp_scrut_drop = Some((tmp.clone(), scrutinee.ty.clone()));
                }
                format!("&{}", tmp)
            }
        } else {
            let val = self.emit_expr(scrutinee, drop_flags, ret_sink, buf, depth);
            if expr_diverges(scrutinee) {
                return "el_nil()".into();
            }
            let tmp = self.fresh_tmp();
            Self::indent(buf, depth);
            writeln!(buf, "{} {} = {};", c_type_name(&scrutinee.ty), tmp, val).unwrap();
            tmp
        };

        if let Some((tname, tty)) = &temp_scrut_drop {
            self.active_temps.push((tname.clone(), tty.clone()));
        }

        let res = self.fresh_tmp();
        Self::indent(buf, depth);
        writeln!(buf, "{} {} = {{0}};", c_type_name(res_ty), res).unwrap();

        let last_idx = arms.len() - 1;
        for (idx, arm) in arms.iter().enumerate() {
            Self::indent(buf, depth);
            if idx == 0 && arms.len() == 1 {
                writeln!(buf, "{{").unwrap();
            } else if idx == 0 {
                let cond = self.pattern_cond(&arm.pattern, &scrut_expr, scrutinee_borrowed);
                writeln!(buf, "if ({}) {{", cond).unwrap();
            } else if idx == last_idx {
                writeln!(buf, "else {{").unwrap();
            } else {
                let cond = self.pattern_cond(&arm.pattern, &scrut_expr, scrutinee_borrowed);
                writeln!(buf, "else if ({}) {{", cond).unwrap();
            }

            self.emit_pattern_binds(
                &arm.pattern,
                &scrut_expr,
                scrutinee_borrowed,
                drop_flags,
                buf,
                depth + 1,
            );
            let body_val = self.emit_expr(&arm.body, drop_flags, ret_sink, buf, depth + 1);
            if !expr_diverges(&arm.body) {
                Self::indent(buf, depth + 1);
                writeln!(buf, "{} = {};", res, body_val).unwrap();
                self.emit_drops(&arm.end_drops, drop_flags, ret_sink, buf, depth + 1);
            }

            Self::indent(buf, depth);
            writeln!(buf, "}}").unwrap();
        }
        self.active_temps.truncate(temp_mark);

        if let Some((tname, tty)) = temp_scrut_drop {
            let d = self.c_drop_stmt(&tty, &format!("&{}", tname));
            if !d.is_empty() {
                Self::indent(buf, depth);
                writeln!(buf, "{};", d).unwrap();
            }
        }
        for (tname, tty) in place_drops {
            let d = self.c_drop_stmt(&tty, &format!("&{}", tname));
            if !d.is_empty() {
                Self::indent(buf, depth);
                writeln!(buf, "{};", d).unwrap();
            }
        }

        res
    }

    fn pattern_cond(&self, pat: &CheckedPattern, val_expr: &str, is_ptr: bool) -> String {
        match &pat.kind {
            CheckedPatternKind::Wildcard { .. } | CheckedPatternKind::Var { .. } => "true".into(),
            CheckedPatternKind::Int(v) => {
                let lhs = if is_ptr {
                    format!("(*({}))", val_expr)
                } else {
                    val_expr.to_string()
                };
                format!("({} == {})", lhs, Self::emit_int_literal(*v, &pat.ty))
            }
            CheckedPatternKind::IntRange {
                start,
                end,
                inclusive,
            } => {
                let lhs = if is_ptr {
                    format!("(*({}))", val_expr)
                } else {
                    val_expr.to_string()
                };
                let (ty_min, ty_max) = pat
                    .ty
                    .int_range()
                    .unwrap_or((i64::MIN as i128, i64::MAX as i128));
                let mut parts = Vec::new();
                if *start > ty_min {
                    parts.push(format!("({} >= {})", lhs, Self::emit_int_literal(*start, &pat.ty)));
                }
                if !*inclusive || *end < ty_max {
                    let op = if *inclusive { "<=" } else { "<" };
                    parts.push(format!(
                        "({} {} {})",
                        lhs,
                        op,
                        Self::emit_int_literal(*end, &pat.ty)
                    ));
                }
                if parts.is_empty() {
                    "true".into()
                } else {
                    format!("({})", parts.join(" && "))
                }
            }
            CheckedPatternKind::Bool(v) => {
                let lhs = if is_ptr {
                    format!("(*({}))", val_expr)
                } else {
                    val_expr.to_string()
                };
                format!("({} == {})", lhs, if *v { "true" } else { "false" })
            }
            CheckedPatternKind::Nil => "true".into(),
            CheckedPatternKind::Or(alts) => {
                let mut parts = Vec::with_capacity(alts.len());
                for alt in alts {
                    let c = self.pattern_cond(alt, val_expr, is_ptr);
                    if c == "true" {
                        return "true".into();
                    }
                    parts.push(c);
                }
                format!("({})", parts.join(" || "))
            }
            CheckedPatternKind::Constructor {
                type_name,
                variant_idx,
                args,
                ..
            } => {
                let sig = self.prog.env.types.get(type_name).unwrap();
                let mut conds = Vec::new();
                if sig.variants.len() > 1 {
                    if is_ptr {
                        conds.push(format!("(({})->tag == {})", val_expr, variant_idx));
                    } else {
                        conds.push(format!("(({}).tag == {})", val_expr, variant_idx));
                    }
                }
                for (fi, sub) in args.iter().enumerate() {
                    let field_expr = self.field_access_expr(
                        val_expr,
                        is_ptr,
                        sig.variants.len() > 1,
                        *variant_idx,
                        fi,
                    );
                    let sub_cond = self.pattern_cond(sub, &field_expr, is_ptr);
                    if sub_cond != "true" {
                        conds.push(sub_cond);
                    }
                }
                if conds.is_empty() {
                    "true".into()
                } else {
                    conds.join(" && ")
                }
            }
        }
    }

    fn pattern_needs_binds(&self, pat: &CheckedPattern) -> bool {
        match &pat.kind {
            CheckedPatternKind::Wildcard { drop_temp_id } => {
                drop_temp_id.is_some() && !self.prog.env.is_copy(&pat.ty)
            }
            CheckedPatternKind::Var { .. } => true,
            CheckedPatternKind::Int(_)
            | CheckedPatternKind::IntRange { .. }
            | CheckedPatternKind::Bool(_)
            | CheckedPatternKind::Nil => false,
            CheckedPatternKind::Constructor { args, .. } => {
                args.iter().any(|a| self.pattern_needs_binds(a))
            }
            CheckedPatternKind::Or(alts) => alts.iter().any(|a| self.pattern_needs_binds(a)),
        }
    }

    fn collect_pattern_vars(
        &self,
        pat: &CheckedPattern,
        vars: &mut Vec<(VarId, Type)>,
        seen: &mut HashSet<VarId>,
    ) {
        match &pat.kind {
            CheckedPatternKind::Var { id, .. } => {
                if seen.insert(*id) {
                    vars.push((*id, pat.ty.clone()));
                }
            }
            CheckedPatternKind::Constructor { args, .. } => {
                for a in args {
                    self.collect_pattern_vars(a, vars, seen);
                }
            }
            CheckedPatternKind::Or(alts) => {
                if let Some(first) = alts.first() {
                    self.collect_pattern_vars(first, vars, seen);
                }
            }
            _ => {}
        }
    }

    fn emit_pattern_binds(
        &self,
        pat: &CheckedPattern,
        val_expr: &str,
        is_ptr: bool,
        drop_flags: &HashSet<VarId>,
        buf: &mut String,
        depth: usize,
    ) {
        self.emit_pattern_binds_inner(pat, val_expr, is_ptr, drop_flags, buf, depth, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_pattern_binds_inner(
        &self,
        pat: &CheckedPattern,
        val_expr: &str,
        is_ptr: bool,
        drop_flags: &HashSet<VarId>,
        buf: &mut String,
        depth: usize,
        assign_only: bool,
    ) {
        match &pat.kind {
            CheckedPatternKind::Wildcard { drop_temp_id } => {
                if let Some(tid) = drop_temp_id {
                    if !self.prog.env.is_copy(&pat.ty) {
                        let wname = format!("__w_{}", tid.0);
                        Self::indent(buf, depth);
                        writeln!(buf, "{} {} = {};", c_type_name(&pat.ty), wname, val_expr).unwrap();
                        let d = self.c_drop_stmt(&pat.ty, &format!("&{}", wname));
                        if !d.is_empty() {
                            Self::indent(buf, depth);
                            writeln!(buf, "{};", d).unwrap();
                        }
                    }
                }
            }
            CheckedPatternKind::Var { id, .. } => {
                let cty = c_type_name(&pat.ty);
                Self::indent(buf, depth);
                if assign_only {
                    if is_ptr {
                        if self.prog.env.is_copy(&pat.ty) {
                            writeln!(buf, "v_{} = *({});", id.0, val_expr).unwrap();
                        } else {
                            writeln!(buf, "v_{} = {};", id.0, val_expr).unwrap();
                        }
                    } else {
                        writeln!(buf, "v_{} = {};", id.0, val_expr).unwrap();
                    }
                } else if is_ptr {
                    if self.prog.env.is_copy(&pat.ty) {
                        writeln!(buf, "{} v_{} = *({});", cty, id.0, val_expr).unwrap();
                    } else {
                        writeln!(buf, "const {}* v_{} = {};", cty, id.0, val_expr).unwrap();
                    }
                } else {
                    writeln!(buf, "{} v_{} = {};", cty, id.0, val_expr).unwrap();
                    if drop_flags.contains(id) {
                        Self::indent(buf, depth);
                        writeln!(buf, "bool v_{}__moved = false;", id.0).unwrap();
                    }
                }
            }
            CheckedPatternKind::Or(alts) => {
                if !alts.iter().any(|a| self.pattern_needs_binds(a)) {
                    return;
                }
                if !assign_only {
                    let mut vars = Vec::new();
                    let mut seen = HashSet::new();
                    if let Some(first) = alts.first() {
                        self.collect_pattern_vars(first, &mut vars, &mut seen);
                    }
                    for (id, ty) in vars {
                        let cty = c_type_name(&ty);
                        Self::indent(buf, depth);
                        if is_ptr && !self.prog.env.is_copy(&ty) {
                            writeln!(buf, "const {}* v_{} = NULL;", cty, id.0).unwrap();
                        } else {
                            writeln!(buf, "{} v_{} = {{0}};", cty, id.0).unwrap();
                            if !is_ptr && drop_flags.contains(&id) {
                                Self::indent(buf, depth);
                                writeln!(buf, "bool v_{}__moved = false;", id.0).unwrap();
                            }
                        }
                    }
                }
                for (i, alt) in alts.iter().enumerate() {
                    Self::indent(buf, depth);
                    if i == 0 {
                        let cond = self.pattern_cond(alt, val_expr, is_ptr);
                        writeln!(buf, "if ({}) {{", cond).unwrap();
                    } else if i == alts.len() - 1 {
                        writeln!(buf, "else {{").unwrap();
                    } else {
                        let cond = self.pattern_cond(alt, val_expr, is_ptr);
                        writeln!(buf, "else if ({}) {{", cond).unwrap();
                    }
                    self.emit_pattern_binds_inner(
                        alt,
                        val_expr,
                        is_ptr,
                        drop_flags,
                        buf,
                        depth + 1,
                        true,
                    );
                    Self::indent(buf, depth);
                    writeln!(buf, "}}").unwrap();
                }
            }
            CheckedPatternKind::Constructor {
                type_name,
                variant_idx,
                args,
                ..
            } => {
                let sig = self.prog.env.types.get(type_name).unwrap();
                for (fi, sub) in args.iter().enumerate() {
                    let field_expr = self.field_access_expr(
                        val_expr,
                        is_ptr,
                        sig.variants.len() > 1,
                        *variant_idx,
                        fi,
                    );
                    self.emit_pattern_binds_inner(
                        sub,
                        &field_expr,
                        is_ptr,
                        drop_flags,
                        buf,
                        depth,
                        assign_only,
                    );
                }
            }
            CheckedPatternKind::Int(_)
            | CheckedPatternKind::IntRange { .. }
            | CheckedPatternKind::Bool(_)
            | CheckedPatternKind::Nil => {}
        }
    }

    fn field_access_expr(
        &self,
        val_expr: &str,
        is_ptr: bool,
        multi_variant: bool,
        variant_idx: usize,
        field_idx: usize,
    ) -> String {
        if is_ptr {
            if multi_variant {
                format!("(&(({})->data.v{}.f{}))", val_expr, variant_idx, field_idx)
            } else {
                format!("(&(({})->f{}))", val_expr, field_idx)
            }
        } else if multi_variant {
            format!("(({}).data.v{}.f{})", val_expr, variant_idx, field_idx)
        } else {
            format!("(({}).f{})", val_expr, field_idx)
        }
    }
}

fn checked_expr_root_var(mut expr: &CheckedExpr) -> Option<VarId> {
    loop {
        match &expr.kind {
            CheckedExprKind::Var { id, .. } => return Some(*id),
            CheckedExprKind::FieldAccess { target, .. }
            | CheckedExprKind::Index { target, .. } => expr = target,
            _ => return None,
        }
    }
}

fn block_mutates_var(block: &CheckedBlock, var_id: VarId) -> bool {
    block.stmts.iter().any(|s| stmt_mutates_var(s, var_id))
        || block
            .tail
            .as_ref()
            .is_some_and(|e| expr_mutates_var(e, var_id))
}

fn stmt_mutates_var(stmt: &CheckedStmt, var_id: VarId) -> bool {
    match stmt {
        CheckedStmt::Let { value, .. } => expr_mutates_var(value, var_id),
        CheckedStmt::Assign {
            target_id,
            steps,
            value,
            ..
        } => {
            *target_id == var_id
                || steps.iter().any(|st| match st {
                    CheckedPlaceStep::Field { .. } => false,
                    CheckedPlaceStep::Index { index, .. } => expr_mutates_var(index, var_id),
                })
                || expr_mutates_var(value, var_id)
        }
        CheckedStmt::While { cond, body, .. } => {
            expr_mutates_var(cond, var_id) || block_mutates_var(body, var_id)
        }
        CheckedStmt::ForRange {
            start, end, body, ..
        } => {
            expr_mutates_var(start, var_id)
                || expr_mutates_var(end, var_id)
                || block_mutates_var(body, var_id)
        }
        CheckedStmt::ForVec { iter, body, .. } => {
            expr_mutates_var(iter, var_id) || block_mutates_var(body, var_id)
        }
        CheckedStmt::Expr { expr, .. } => expr_mutates_var(expr, var_id),
    }
}

fn expr_mutates_var(expr: &CheckedExpr, var_id: VarId) -> bool {
    match &expr.kind {
        CheckedExprKind::Var { id, moves_var, .. } => *id == var_id && *moves_var,
        CheckedExprKind::Unary { expr: inner, .. }
        | CheckedExprKind::Try { expr: inner, .. }
        | CheckedExprKind::FieldAccess { target: inner, .. }
        | CheckedExprKind::ArrayRepeat { value: inner, .. } => expr_mutates_var(inner, var_id),
        CheckedExprKind::Binary { lhs, rhs, .. } => {
            expr_mutates_var(lhs, var_id) || expr_mutates_var(rhs, var_id)
        }
        CheckedExprKind::ArrayLit { elems, .. } | CheckedExprKind::Constructor { args: elems, .. } => {
            elems.iter().any(|e| expr_mutates_var(e, var_id))
        }
        CheckedExprKind::Index { target, index, .. } => {
            expr_mutates_var(target, var_id) || expr_mutates_var(index, var_id)
        }
        CheckedExprKind::Call { callee, args } => {
            let cal_mut = matches!(callee, Callee::ClosureVar { id, .. } if *id == var_id);
            cal_mut
                || args.iter().any(|a| {
                    (a.pass_mode == ArgPassMode::BorrowMut
                        && checked_expr_root_var(&a.expr) == Some(var_id))
                        || expr_mutates_var(&a.expr, var_id)
                })
        }
        CheckedExprKind::Case { scrutinee, arms, .. } => {
            expr_mutates_var(scrutinee, var_id)
                || arms.iter().any(|a| expr_mutates_var(&a.body, var_id))
        }
        CheckedExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            expr_mutates_var(cond, var_id)
                || block_mutates_var(then_branch, var_id)
                || else_branch
                    .as_ref()
                    .is_some_and(|e| expr_mutates_var(e, var_id))
        }
        CheckedExprKind::Block(b) | CheckedExprKind::ThreadScope { body: b } => {
            block_mutates_var(b, var_id)
        }
        CheckedExprKind::Spawn { captures, .. } => captures.iter().any(|c| {
            c.outer_id == var_id && c.capture_mode == CaptureMode::Move
        }),
        CheckedExprKind::Closure { captures, .. } => captures.iter().any(|c| {
            c.outer_id == var_id
                && matches!(
                    c.capture_mode,
                    ClosureCaptureMode::Mut | ClosureCaptureMode::Move
                )
        }),
        CheckedExprKind::OwnedClosure { captures, .. } => captures
            .iter()
            .any(|c| c.outer_id == var_id && c.moves_outer),
        CheckedExprKind::OwnedClosureCall {
            callee,
            is_place,
            args,
            ..
        } => {
            (*is_place && checked_expr_root_var(callee) == Some(var_id))
                || expr_mutates_var(callee, var_id)
                || args.iter().any(|a| {
                    (a.pass_mode == ArgPassMode::BorrowMut
                        && checked_expr_root_var(&a.expr) == Some(var_id))
                        || expr_mutates_var(&a.expr, var_id)
                })
        }
        CheckedExprKind::Return { value: Some(v), .. } => expr_mutates_var(v, var_id),
        CheckedExprKind::Int(_)
        | CheckedExprKind::Float(_)
        | CheckedExprKind::Bool(_)
        | CheckedExprKind::Nil
        | CheckedExprKind::String(_)
        | CheckedExprKind::StrViewLit(_)
        | CheckedExprKind::Break { .. }
        | CheckedExprKind::Continue { .. }
        | CheckedExprKind::Return { value: None, .. } => false,
    }
}

fn c_string_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for b in s.bytes() {
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            other => {
                let _ = write!(out, "\\x{:02x}", other);
            }
        }
    }
    out.push('"');
    out
}
