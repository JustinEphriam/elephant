use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::*;
use crate::lexer;
use crate::parser::Parser;
use crate::span::{format_diagnostic, format_note, Diagnostic, Span};

#[derive(Debug, Clone)]
pub struct SourceUnit {
    pub filename: String,
    pub source: String,
    pub base_offset: usize,
}

#[derive(Debug, Clone)]
pub struct LoadedPackageProgram {
    pub module: Module,
    pub units: Vec<SourceUnit>,
}

pub fn format_package_diagnostic(units: &[SourceUnit], diag: &Diagnostic) -> String {
    let mut shifted = diag.clone();
    shifted.notes.clear();
    let unit = find_unit(units, diag.span.start);
    shifted.span = Span::new(
        diag.span.start.saturating_sub(unit.base_offset),
        diag.span.end.saturating_sub(unit.base_offset),
    );
    let mut extra_notes = Vec::new();
    for (msg, nspan) in &diag.notes {
        let nunit = find_unit(units, nspan.start);
        let local_span = Span::new(
            nspan.start.saturating_sub(nunit.base_offset),
            nspan.end.saturating_sub(nunit.base_offset),
        );
        if nunit.base_offset == unit.base_offset {
            shifted.notes.push((msg.clone(), local_span));
        } else {
            extra_notes.push((nunit, msg.clone(), local_span));
        }
    }
    if extra_notes.is_empty() {
        return format_diagnostic(&unit.source, &unit.filename, &shifted);
    }
    let helps = std::mem::take(&mut shifted.helps);
    let mut out = format_diagnostic(&unit.source, &unit.filename, &shifted);
    for (nunit, msg, local_span) in extra_notes {
        out.push_str(&format_note(&nunit.source, &nunit.filename, &msg, local_span));
    }
    for help_msg in helps {
        out.push_str(&format!("help: {}\n", help_msg));
    }
    out
}

fn find_unit(units: &[SourceUnit], offset: usize) -> &SourceUnit {
    for u in units.iter().rev() {
        if offset >= u.base_offset {
            return u;
        }
    }
    &units[0]
}

struct ParsedFile {
    module: Module,
}

struct RawPackage {
    dir: PathBuf,
    files: Vec<ParsedFile>,
    consts: HashMap<String, (bool, String)>,
    types: HashMap<String, (bool, String)>,
    ctors: HashMap<String, (bool, String)>,
    fns: HashMap<String, (bool, String)>,
}

struct Loader {
    units: Vec<SourceUnit>,
    next_offset: usize,
    dir_to_pkg: HashMap<PathBuf, usize>,
    visiting: HashSet<PathBuf>,
    packages: Vec<RawPackage>,
}

impl Loader {
    fn new() -> Self {
        Self {
            units: Vec::new(),
            next_offset: 0,
            dir_to_pkg: HashMap::new(),
            visiting: HashSet::new(),
            packages: Vec::new(),
        }
    }

    fn parse_file(&mut self, file_path: &Path) -> Result<ParsedFile, String> {
        let source = fs::read_to_string(file_path)
            .map_err(|e| format!("error: failed to read `{}`: {}", file_path.display(), e))?;
        let filename = file_path.to_string_lossy().to_string();
        let base_offset = self.next_offset;
        self.next_offset += source.len() + 1;

        let tokens = lexer::lex(&source).map_err(|d| format_diagnostic(&source, &filename, &d))?;
        let mut parser = Parser::new(tokens);
        let mut module = parser
            .parse_module()
            .map_err(|d| format_diagnostic(&source, &filename, &d))?;
        expand_embeds(&mut module, file_path).map_err(|d| format_diagnostic(&source, &filename, &d))?;
        shift_module_spans(&mut module, base_offset);

        self.units.push(SourceUnit {
            filename,
            source,
            base_offset,
        });
        Ok(ParsedFile { module })
    }

    fn load_package_dir(&mut self, dir: &Path, is_root: bool) -> Result<usize, String> {
        let canon = fs::canonicalize(dir)
            .map_err(|e| format!("error: failed to resolve package `{}`: {}", dir.display(), e))?;
        if let Some(&idx) = self.dir_to_pkg.get(&canon) {
            return Ok(idx);
        }
        if !self.visiting.insert(canon.clone()) {
            return Err(format!(
                "error: cyclic package import involving `{}`",
                canon.display()
            ));
        }

        let mut elph_files = collect_elph_files(&canon)?;
        if elph_files.is_empty() {
            self.visiting.remove(&canon);
            return Err(format!(
                "error: package directory `{}` contains no `.elph` files",
                canon.display()
            ));
        }
        elph_files.sort();

        let mut parsed_files = Vec::new();
        for f in elph_files {
            parsed_files.push(self.parse_file(&f)?);
        }

        let pkg_idx = self.alloc_package(canon.clone(), parsed_files, is_root)?;
        self.resolve_package_imports(pkg_idx)?;
        self.visiting.remove(&canon);
        Ok(pkg_idx)
    }

    fn load_single_file_root(&mut self, file_path: &Path) -> Result<usize, String> {
        let dir = file_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let canon_dir = fs::canonicalize(dir)
            .map_err(|e| format!("error: failed to resolve directory `{}`: {}", dir.display(), e))?;
        self.visiting.insert(canon_dir.clone());
        let parsed = self.parse_file(file_path)?;
        let pkg_idx = self.alloc_package(canon_dir.clone(), vec![parsed], true)?;
        self.resolve_package_imports(pkg_idx)?;
        self.visiting.remove(&canon_dir);
        Ok(pkg_idx)
    }

    fn alloc_package(
        &mut self,
        dir: PathBuf,
        files: Vec<ParsedFile>,
        is_root: bool,
    ) -> Result<usize, String> {
        let pkg_idx = self.packages.len();
        let mut consts = HashMap::new();
        let mut types = HashMap::new();
        let mut ctors = HashMap::new();
        let mut fns = HashMap::new();

        for pf in &files {
            for td in &pf.module.types {
                if types.contains_key(&td.name) {
                    return Err(format_package_diagnostic(
                        &self.units,
                        &Diagnostic::new(
                            format!("duplicate type `{}` in package", td.name),
                            td.span,
                        ),
                    ));
                }
                let mangled_ty = if is_root {
                    td.name.clone()
                } else {
                    format!("P{}_{}", pkg_idx, td.name)
                };
                types.insert(td.name.clone(), (td.is_pub, mangled_ty));
                for v in &td.variants {
                    if ctors.contains_key(&v.name) {
                        return Err(format_package_diagnostic(
                            &self.units,
                            &Diagnostic::new(
                                format!("duplicate constructor `{}` in package", v.name),
                                v.span,
                            ),
                        ));
                    }
                    let mangled_ctor = if is_root {
                        v.name.clone()
                    } else {
                        format!("P{}_{}", pkg_idx, v.name)
                    };
                    ctors.insert(v.name.clone(), (td.is_pub, mangled_ctor));
                }
            }
            for f in &pf.module.functions {
                if fns.contains_key(&f.name) {
                    return Err(format_package_diagnostic(
                        &self.units,
                        &Diagnostic::new(
                            format!("duplicate function `{}` in package", f.name),
                            f.span,
                        ),
                    ));
                }
                let mangled_fn = if is_root {
                    f.name.clone()
                } else {
                    format!("p{}_{}", pkg_idx, f.name)
                };
                fns.insert(f.name.clone(), (f.is_pub, mangled_fn));
            }
            for c in &pf.module.consts {
                if consts.contains_key(&c.name)
                    || ctors.contains_key(&c.name)
                    || fns.contains_key(&c.name)
                {
                    return Err(format_package_diagnostic(
                        &self.units,
                        &Diagnostic::new(
                            format!("duplicate constant `{}` in package", c.name),
                            c.span,
                        ),
                    ));
                }
                let mangled_const = if is_root {
                    c.name.clone()
                } else if c.name.as_bytes().first().is_some_and(|b| b.is_ascii_uppercase()) {
                    format!("P{}_{}", pkg_idx, c.name)
                } else {
                    format!("p{}_{}", pkg_idx, c.name)
                };
                consts.insert(c.name.clone(), (c.is_pub, mangled_const));
            }
        }

        self.dir_to_pkg.insert(dir.clone(), pkg_idx);
        self.packages.push(RawPackage {
            dir,
            files,
            consts,
            types,
            ctors,
            fns,
        });
        Ok(pkg_idx)
    }

    fn resolve_package_imports(&mut self, pkg_idx: usize) -> Result<(), String> {
        let dir = self.packages[pkg_idx].dir.clone();
        let imports: Vec<ImportDef> = self.packages[pkg_idx]
            .files
            .iter()
            .flat_map(|f| f.module.imports.clone())
            .collect();

        for imp in imports {
            let target = dir.join(&imp.path);
            if !target.is_dir() {
                return Err(format_package_diagnostic(
                    &self.units,
                    &Diagnostic::new(
                        format!("cannot find package directory `{}`", imp.path),
                        imp.span,
                    ),
                ));
            }
            let canon_target = fs::canonicalize(&target).map_err(|e| {
                format_package_diagnostic(
                    &self.units,
                    &Diagnostic::new(format!("invalid import `{}`: {}", imp.path, e), imp.span),
                )
            })?;
            if self.visiting.contains(&canon_target) {
                return Err(format_package_diagnostic(
                    &self.units,
                    &Diagnostic::new(
                        format!("cyclic package import `{}`", imp.path),
                        imp.span,
                    ),
                ));
            }
            self.load_package_dir(&canon_target, false)?;
        }
        Ok(())
    }
}

fn collect_elph_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("error: failed to read directory `{}`: {}", dir.display(), e))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("error: directory entry error: {}", e))?;
        let p = entry.path();
        if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("elph") {
            out.push(p);
        }
    }
    Ok(out)
}

pub fn load_package_from_path(path: &Path) -> Result<LoadedPackageProgram, String> {
    let mut loader = Loader::new();
    if path.is_dir() {
        loader.load_package_dir(path, true)?;
    } else if path.is_file() {
        loader.load_single_file_root(path)?;
    } else {
        return Err(format!("error: `{}` does not exist", path.display()));
    }

    let mut all_consts = Vec::new();
    let mut all_types = Vec::new();
    let mut all_functions = Vec::new();
    let mut all_tests = Vec::new();

    for pkg_idx in 0..loader.packages.len() {
        let pkg_dir = loader.packages[pkg_idx].dir.clone();
        let is_root = pkg_idx == 0;
        let pkg_prefix = if is_root {
            None
        } else {
            pkg_dir.file_name().and_then(|s| s.to_str())
        };
        let file_count = loader.packages[pkg_idx].files.len();
        for f_idx in 0..file_count {
            let module = loader.packages[pkg_idx].files[f_idx].module.clone();
            let mut file_imports: HashMap<String, usize> = HashMap::new();
            for imp in &module.imports {
                let alias = match &imp.alias {
                    Some(a) => a.clone(),
                    None => Path::new(&imp.path)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .ok_or_else(|| {
                            format_package_diagnostic(
                                &loader.units,
                                &Diagnostic::new("invalid import path", imp.span),
                            )
                        })?
                        .to_string(),
                };
                if file_imports.contains_key(&alias) {
                    return Err(format_package_diagnostic(
                        &loader.units,
                        &Diagnostic::new(
                            format!("duplicate import alias `{}`", alias),
                            imp.span,
                        ),
                    ));
                }
                let target_canon = fs::canonicalize(pkg_dir.join(&imp.path)).unwrap();
                let target_pkg_idx = loader.dir_to_pkg[&target_canon];
                file_imports.insert(alias, target_pkg_idx);
            }

            let mut const_rewriter = Rewriter {
                packages: &loader.packages,
                units: &loader.units,
                current_pkg: pkg_idx,
                imports: &file_imports,
                locals: Vec::new(),
            };
            for c in &module.consts {
                all_consts.push(const_rewriter.rewrite_const_def(c)?);
            }
            for td in &module.types {
                all_types.push(const_rewriter.rewrite_type_def(td)?);
            }
            let mut fn_rewriter = Rewriter {
                packages: &loader.packages,
                units: &loader.units,
                current_pkg: pkg_idx,
                imports: &file_imports,
                locals: Vec::new(),
            };
            for f in &module.functions {
                all_functions.push(fn_rewriter.rewrite_fn_def(f)?);
            }
            for t in &module.tests {
                all_tests.push(fn_rewriter.rewrite_test_def(t, is_root, pkg_prefix)?);
            }
        }
    }

    Ok(LoadedPackageProgram {
        module: Module {
            imports: Vec::new(),
            consts: all_consts,
            types: all_types,
            functions: all_functions,
            tests: all_tests,
        },
        units: loader.units,
    })
}

struct Rewriter<'a> {
    packages: &'a [RawPackage],
    units: &'a [SourceUnit],
    current_pkg: usize,
    imports: &'a HashMap<String, usize>,
    locals: Vec<HashSet<String>>,
}

impl<'a> Rewriter<'a> {
    fn err(&self, diag: Diagnostic) -> String {
        format_package_diagnostic(self.units, &diag)
    }

    fn push_scope(&mut self) {
        self.locals.push(HashSet::new());
    }

    fn pop_scope(&mut self) {
        self.locals.pop();
    }

    fn add_local(&mut self, name: &str) {
        if let Some(s) = self.locals.last_mut() {
            s.insert(name.to_string());
        }
    }

    fn is_local(&self, name: &str) -> bool {
        self.locals.iter().rev().any(|s| s.contains(name))
    }

    fn resolve_type_name(&self, te: &TypeExpr) -> Result<String, String> {
        if let Some(alias) = &te.module {
            let &target_idx = self.imports.get(alias).ok_or_else(|| {
                self.err(Diagnostic::new(
                    format!("unknown package `{}`", alias),
                    te.span,
                ))
            })?;
            let target = &self.packages[target_idx];
            let (is_pub, mangled) = target.types.get(&te.name).ok_or_else(|| {
                self.err(Diagnostic::new(
                    format!("package `{}` has no type `{}`", alias, te.name),
                    te.span,
                ))
            })?;
            if !is_pub {
                return Err(self.err(Diagnostic::new(
                    format!("type `{}.{}` is private", alias, te.name),
                    te.span,
                )));
            }
            Ok(mangled.clone())
        } else if let Some((_, mangled)) = self.packages[self.current_pkg].types.get(&te.name) {
            Ok(mangled.clone())
        } else {
            Ok(te.name.clone())
        }
    }

    fn resolve_const_name(
        &self,
        module: &Option<String>,
        name: &str,
        span: Span,
    ) -> Result<Option<String>, String> {
        if let Some(alias) = module {
            let Some(&target_idx) = self.imports.get(alias) else {
                return Ok(None);
            };
            let target = &self.packages[target_idx];
            let Some((is_pub, mangled)) = target.consts.get(name) else {
                return Ok(None);
            };
            if !is_pub {
                return Err(self.err(Diagnostic::new(
                    format!("constant `{}.{}` is private", alias, name),
                    span,
                )));
            }
            Ok(Some(mangled.clone()))
        } else if let Some((_, mangled)) = self.packages[self.current_pkg].consts.get(name) {
            Ok(Some(mangled.clone()))
        } else {
            Ok(None)
        }
    }

    fn resolve_ctor_name(
        &self,
        module: &Option<String>,
        name: &str,
        span: Span,
    ) -> Result<String, String> {
        if let Some(alias) = module {
            let &target_idx = self.imports.get(alias).ok_or_else(|| {
                self.err(Diagnostic::new(
                    format!("unknown package `{}`", alias),
                    span,
                ))
            })?;
            let target = &self.packages[target_idx];
            let (is_pub, mangled) = target.ctors.get(name).ok_or_else(|| {
                self.err(Diagnostic::new(
                    format!("package `{}` has no constructor `{}`", alias, name),
                    span,
                ))
            })?;
            if !is_pub {
                return Err(self.err(Diagnostic::new(
                    format!("constructor `{}.{}` is private", alias, name),
                    span,
                )));
            }
            Ok(mangled.clone())
        } else if let Some((_, mangled)) = self.packages[self.current_pkg].ctors.get(name) {
            Ok(mangled.clone())
        } else {
            Ok(name.to_string())
        }
    }

    fn rewrite_array_len(&self, len: &ArrayLen) -> Result<ArrayLen, String> {
        match len {
            ArrayLen::Int(n) => Ok(ArrayLen::Int(*n)),
            ArrayLen::Const { module, name, span } => {
                let resolved = self
                    .resolve_const_name(module, name, *span)?
                    .unwrap_or_else(|| name.clone());
                Ok(ArrayLen::Const {
                    module: None,
                    name: resolved,
                    span: *span,
                })
            }
        }
    }

    fn rewrite_type_expr(&self, te: &TypeExpr) -> Result<TypeExpr, String> {
        let mut args = Vec::with_capacity(te.args.len());
        for a in &te.args {
            args.push(self.rewrite_type_expr(a)?);
        }
        let fn_sig = if let Some((fparams, fret)) = &te.fn_sig {
            let mut rparams = Vec::with_capacity(fparams.len());
            for (pmode, pty) in fparams {
                rparams.push((*pmode, self.rewrite_type_expr(pty)?));
            }
            let rret = Box::new(self.rewrite_type_expr(fret)?);
            Some((rparams, rret))
        } else {
            None
        };
        let (name, array_len) = if let Some(alen) = &te.array_len {
            (te.name.clone(), Some(self.rewrite_array_len(alen)?))
        } else if fn_sig.is_some() {
            (te.name.clone(), None)
        } else {
            (self.resolve_type_name(te)?, None)
        };
        Ok(TypeExpr {
            module: None,
            name,
            args,
            array_len,
            fn_sig,
            span: te.span,
        })
    }

    fn rewrite_const_def(&mut self, c: &ConstDef) -> Result<ConstDef, String> {
        let (_, mangled_name) = &self.packages[self.current_pkg].consts[&c.name];
        self.locals.clear();
        let ty = match &c.ty {
            Some(te) => Some(self.rewrite_type_expr(te)?),
            None => None,
        };
        let value = self.rewrite_expr(&c.value)?;
        Ok(ConstDef {
            is_pub: c.is_pub,
            name: mangled_name.clone(),
            ty,
            value,
            span: c.span,
        })
    }

    fn rewrite_type_def(&self, td: &TypeDef) -> Result<TypeDef, String> {
        let (_, mangled_name) = &self.packages[self.current_pkg].types[&td.name];
        let mut variants = Vec::with_capacity(td.variants.len());
        for v in &td.variants {
            let (_, mangled_v) = &self.packages[self.current_pkg].ctors[&v.name];
            let mut fields = Vec::with_capacity(v.fields.len());
            for f in &v.fields {
                fields.push(FieldDef {
                    name: f.name.clone(),
                    ty: self.rewrite_type_expr(&f.ty)?,
                    span: f.span,
                });
            }
            variants.push(Variant {
                name: mangled_v.clone(),
                fields,
                span: v.span,
            });
        }
        Ok(TypeDef {
            is_pub: td.is_pub,
            name: mangled_name.clone(),
            type_params: td.type_params.clone(),
            variants,
            span: td.span,
        })
    }

    fn rewrite_fn_def(&mut self, f: &FnDef) -> Result<FnDef, String> {
        let (_, mangled_name) = &self.packages[self.current_pkg].fns[&f.name];
        self.locals.clear();
        self.push_scope();
        let mut params = Vec::with_capacity(f.params.len());
        for p in &f.params {
            self.add_local(&p.name);
            let rdef = match &p.default {
                Some(d) => {
                    let saved_locals = std::mem::take(&mut self.locals);
                    let res = self.rewrite_expr(d);
                    self.locals = saved_locals;
                    Some(res?)
                }
                None => None,
            };
            params.push(Param {
                name: p.name.clone(),
                mode: p.mode,
                ty: self.rewrite_type_expr(&p.ty)?,
                default: rdef,
                span: p.span,
            });
        }
        let ret_type = match &f.ret_type {
            Some(rt) => Some(self.rewrite_type_expr(rt)?),
            None => None,
        };
        let body = self.rewrite_block(&f.body)?;
        self.pop_scope();
        Ok(FnDef {
            is_pub: f.is_pub,
            name: mangled_name.clone(),
            params,
            ret_type,
            body,
            span: f.span,
        })
    }

    fn rewrite_test_def(
        &mut self,
        t: &TestDef,
        is_root: bool,
        pkg_prefix: Option<&str>,
    ) -> Result<TestDef, String> {
        self.locals.clear();
        let body = self.rewrite_block(&t.body)?;
        let name = match pkg_prefix {
            Some(p) => format!("{}::{}", p, t.name),
            None => t.name.clone(),
        };
        Ok(TestDef {
            name,
            is_root,
            body,
            span: t.span,
        })
    }

    fn rewrite_block(&mut self, block: &Block) -> Result<Block, String> {
        self.push_scope();
        let mut stmts = Vec::with_capacity(block.stmts.len());
        for s in &block.stmts {
            stmts.push(self.rewrite_stmt(s)?);
        }
        let tail = match &block.tail {
            Some(t) => Some(Box::new(self.rewrite_expr(t)?)),
            None => None,
        };
        self.pop_scope();
        Ok(Block {
            stmts,
            tail,
            span: block.span,
        })
    }

    fn rewrite_stmt(&mut self, stmt: &Stmt) -> Result<Stmt, String> {
        match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                span,
            } => {
                let rty = match ty {
                    Some(te) => Some(self.rewrite_type_expr(te)?),
                    None => None,
                };
                let rval = self.rewrite_expr(value)?;
                self.add_local(name);
                Ok(Stmt::Let {
                    name: name.clone(),
                    mutable: *mutable,
                    ty: rty,
                    value: rval,
                    span: *span,
                })
            }
            Stmt::LetElse {
                pattern,
                value,
                else_body,
                span,
            } => {
                let rval = self.rewrite_expr(value)?;
                let relse = self.rewrite_block(else_body)?;
                let rpat = self.rewrite_pattern(pattern)?;
                Ok(Stmt::LetElse {
                    pattern: rpat,
                    value: rval,
                    else_body: relse,
                    span: *span,
                })
            }
            Stmt::LetPat {
                pattern,
                value,
                span,
            } => {
                let rval = self.rewrite_expr(value)?;
                let rpat = self.rewrite_pattern(pattern)?;
                Ok(Stmt::LetPat {
                    pattern: rpat,
                    value: rval,
                    span: *span,
                })
            }
            Stmt::Assign {
                target,
                value,
                span,
            } => {
                let mut rsteps = Vec::with_capacity(target.steps.len());
                for step in &target.steps {
                    match step {
                        PlaceStep::Field(f) => rsteps.push(PlaceStep::Field(f.clone())),
                        PlaceStep::Index(idx) => {
                            rsteps.push(PlaceStep::Index(self.rewrite_expr(idx)?));
                        }
                    }
                }
                Ok(Stmt::Assign {
                    target: AssignTarget {
                        root: target.root.clone(),
                        steps: rsteps,
                        span: target.span,
                    },
                    value: self.rewrite_expr(value)?,
                    span: *span,
                })
            }
            Stmt::While { cond, body, span } => Ok(Stmt::While {
                cond: self.rewrite_expr(cond)?,
                body: self.rewrite_block(body)?,
                span: *span,
            }),
            Stmt::WhileLet {
                pattern,
                scrutinee,
                body,
                span,
            } => {
                let rscrut = self.rewrite_expr(scrutinee)?;
                self.push_scope();
                let rpat = self.rewrite_pattern(pattern)?;
                let rbody = self.rewrite_block(body)?;
                self.pop_scope();
                Ok(Stmt::WhileLet {
                    pattern: rpat,
                    scrutinee: rscrut,
                    body: rbody,
                    span: *span,
                })
            }
            Stmt::For {
                var,
                var_span,
                iter,
                body,
                span,
            } => {
                let riter = match iter {
                    ForIter::Range {
                        start,
                        end,
                        inclusive,
                    } => ForIter::Range {
                        start: self.rewrite_expr(start)?,
                        end: self.rewrite_expr(end)?,
                        inclusive: *inclusive,
                    },
                    ForIter::Collection(expr) => ForIter::Collection(self.rewrite_expr(expr)?),
                };
                self.push_scope();
                if var != "_" {
                    self.add_local(var);
                }
                let rbody = self.rewrite_block(body)?;
                self.pop_scope();
                Ok(Stmt::For {
                    var: var.clone(),
                    var_span: *var_span,
                    iter: riter,
                    body: rbody,
                    span: *span,
                })
            }
            Stmt::Defer { expr, span } => Ok(Stmt::Defer {
                expr: self.rewrite_expr(expr)?,
                span: *span,
            }),
            Stmt::Expr(e) => Ok(Stmt::Expr(self.rewrite_expr(e)?)),
        }
    }

    fn rewrite_expr(&mut self, expr: &Expr) -> Result<Expr, String> {
        let kind = match &expr.kind {
            ExprKind::Int(v, suffix) => ExprKind::Int(*v, *suffix),
            ExprKind::Float(v, suffix) => ExprKind::Float(*v, *suffix),
            ExprKind::Bool(v) => ExprKind::Bool(*v),
            ExprKind::Nil => ExprKind::Nil,
            ExprKind::String(s) => ExprKind::String(s.clone()),
            ExprKind::StringInterp(parts) => {
                let mut rparts = Vec::with_capacity(parts.len());
                for p in parts {
                    match p {
                        InterpPart::Lit(s) => rparts.push(InterpPart::Lit(s.clone())),
                        InterpPart::Expr(e) => rparts.push(InterpPart::Expr(self.rewrite_expr(e)?)),
                    }
                }
                ExprKind::StringInterp(rparts)
            }
            ExprKind::ArrayLit(elems) => {
                let mut relems = Vec::with_capacity(elems.len());
                for e in elems {
                    relems.push(self.rewrite_expr(e)?);
                }
                ExprKind::ArrayLit(relems)
            }
            ExprKind::ArrayRepeat { value, len } => ExprKind::ArrayRepeat {
                value: Box::new(self.rewrite_expr(value)?),
                len: self.rewrite_array_len(len)?,
            },
            ExprKind::Index { target, index } => ExprKind::Index {
                target: Box::new(self.rewrite_expr(target)?),
                index: Box::new(self.rewrite_expr(index)?),
            },
            ExprKind::Var(v) => {
                if !self.is_local(v) {
                    if let Some((_, mangled)) = self.packages[self.current_pkg].consts.get(v) {
                        ExprKind::Var(mangled.clone())
                    } else {
                        ExprKind::Var(v.clone())
                    }
                } else {
                    ExprKind::Var(v.clone())
                }
            }
            ExprKind::Borrow { mutable, inner } => ExprKind::Borrow {
                mutable: *mutable,
                inner: Box::new(self.rewrite_expr(inner)?),
            },
            ExprKind::Unary { op, expr: inner } => ExprKind::Unary {
                op: *op,
                expr: Box::new(self.rewrite_expr(inner)?),
            },
            ExprKind::Try(inner) => ExprKind::Try(Box::new(self.rewrite_expr(inner)?)),
            ExprKind::Binary { op, lhs, rhs } => ExprKind::Binary {
                op: *op,
                lhs: Box::new(self.rewrite_expr(lhs)?),
                rhs: Box::new(self.rewrite_expr(rhs)?),
            },
            ExprKind::FieldAccess { target, field } => {
                if let ExprKind::Var(alias) = &target.kind {
                    if !self.is_local(alias) {
                        if let Some(&target_idx) = self.imports.get(alias) {
                            let target_pkg = &self.packages[target_idx];
                            if let Some((is_pub, mangled)) = target_pkg.consts.get(field) {
                                if !is_pub {
                                    return Err(self.err(Diagnostic::new(
                                        format!("constant `{}.{}` is private", alias, field),
                                        expr.span,
                                    )));
                                }
                                return Ok(Expr {
                                    kind: ExprKind::Var(mangled.clone()),
                                    span: expr.span,
                                });
                            }
                        }
                    }
                }
                ExprKind::FieldAccess {
                    target: Box::new(self.rewrite_expr(target)?),
                    field: field.clone(),
                }
            }
            ExprKind::Call { callee, args } => {
                let mut rargs = Vec::with_capacity(args.len());
                for a in args {
                    rargs.push(CallArg {
                        label: a.label.clone(),
                        value: self.rewrite_expr(&a.value)?,
                    });
                }
                let rcallee = self.rewrite_callee(callee)?;
                ExprKind::Call {
                    callee: Box::new(rcallee),
                    args: rargs,
                }
            }
            ExprKind::Constructor { module, name, args } => {
                if args.is_empty() {
                    if let Some(mangled) = self.resolve_const_name(module, name, expr.span)? {
                        return Ok(Expr {
                            kind: ExprKind::Var(mangled),
                            span: expr.span,
                        });
                    }
                }
                let rname = self.resolve_ctor_name(module, name, expr.span)?;
                let mut rargs = Vec::with_capacity(args.len());
                for a in args {
                    rargs.push(ConstructorArg {
                        label: a.label.clone(),
                        value: self.rewrite_expr(&a.value)?,
                    });
                }
                ExprKind::Constructor {
                    module: None,
                    name: rname,
                    args: rargs,
                }
            }
            ExprKind::Case { scrutinee, arms } => {
                let rscrut = self.rewrite_expr(scrutinee)?;
                let mut rarms = Vec::with_capacity(arms.len());
                for arm in arms {
                    self.push_scope();
                    let rpat = self.rewrite_pattern(&arm.pattern)?;
                    let rbody = self.rewrite_expr(&arm.body)?;
                    self.pop_scope();
                    rarms.push(CaseArm {
                        pattern: rpat,
                        body: rbody,
                        span: arm.span,
                    });
                }
                ExprKind::Case {
                    scrutinee: Box::new(rscrut),
                    arms: rarms,
                }
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let rcond = self.rewrite_expr(cond)?;
                let rthen = self.rewrite_block(then_branch)?;
                let relse = match else_branch {
                    Some(eb) => Some(Box::new(self.rewrite_expr(eb)?)),
                    None => None,
                };
                ExprKind::If {
                    cond: Box::new(rcond),
                    then_branch: rthen,
                    else_branch: relse,
                }
            }
            ExprKind::Block(b) => ExprKind::Block(self.rewrite_block(b)?),
            ExprKind::Spawn(b) => ExprKind::Spawn(self.rewrite_block(b)?),
            ExprKind::ThreadScope(b) => ExprKind::ThreadScope(self.rewrite_block(b)?),
            ExprKind::Closure {
                params,
                ret_type,
                body,
            } => {
                let (rparams, rret, rbody) = self.rewrite_closure_parts(params, ret_type, body)?;
                ExprKind::Closure {
                    params: rparams,
                    ret_type: rret,
                    body: rbody,
                }
            }
            ExprKind::OwnedClosure {
                params,
                ret_type,
                body,
            } => {
                let (rparams, rret, rbody) = self.rewrite_closure_parts(params, ret_type, body)?;
                ExprKind::OwnedClosure {
                    params: rparams,
                    ret_type: rret,
                    body: rbody,
                }
            }
            ExprKind::Break => ExprKind::Break,
            ExprKind::Continue => ExprKind::Continue,
            ExprKind::Return(v) => ExprKind::Return(match v {
                Some(inner) => Some(Box::new(self.rewrite_expr(inner)?)),
                None => None,
            }),
        };
        Ok(Expr {
            kind,
            span: expr.span,
        })
    }

    fn rewrite_closure_parts(
        &mut self,
        params: &[ClosureParam],
        ret_type: &Option<TypeExpr>,
        body: &Block,
    ) -> Result<(Vec<ClosureParam>, Option<TypeExpr>, Block), String> {
        let mut rparams = Vec::with_capacity(params.len());
        self.locals.push(HashSet::new());
        for p in params {
            let rty = match &p.ty {
                Some(t) => Some(self.rewrite_type_expr(t)?),
                None => None,
            };
            self.add_local(&p.name);
            rparams.push(ClosureParam {
                name: p.name.clone(),
                mode: p.mode,
                ty: rty,
                span: p.span,
            });
        }
        let rret = match ret_type {
            Some(t) => Some(self.rewrite_type_expr(t)?),
            None => None,
        };
        let rbody = self.rewrite_block(body);
        self.locals.pop();
        Ok((rparams, rret, rbody?))
    }

    fn rewrite_callee(&self, callee: &Expr) -> Result<Expr, String> {
        match &callee.kind {
            ExprKind::Var(name) => {
                let resolved = if !self.is_local(name) {
                    if let Some((_, mangled)) = self.packages[self.current_pkg].fns.get(name) {
                        mangled.clone()
                    } else {
                        name.clone()
                    }
                } else {
                    name.clone()
                };
                Ok(Expr {
                    kind: ExprKind::Var(resolved),
                    span: callee.span,
                })
            }
            ExprKind::FieldAccess { target, field } => {
                if let ExprKind::Var(alias) = &target.kind {
                    if !self.is_local(alias) {
                        if let Some(&target_idx) = self.imports.get(alias) {
                            let target_pkg = &self.packages[target_idx];
                            let (is_pub, mangled) = target_pkg.fns.get(field).ok_or_else(|| {
                                self.err(Diagnostic::new(
                                    format!("package `{}` has no function `{}`", alias, field),
                                    callee.span,
                                ))
                            })?;
                            if !is_pub {
                                return Err(self.err(Diagnostic::new(
                                    format!("function `{}.{}` is private", alias, field),
                                    callee.span,
                                )));
                            }
                            return Ok(Expr {
                                kind: ExprKind::Var(mangled.clone()),
                                span: callee.span,
                            });
                        }
                    }
                }
                Ok(callee.clone())
            }
            _ => Ok(callee.clone()),
        }
    }

    fn rewrite_pattern(&mut self, pat: &Pattern) -> Result<Pattern, String> {
        let kind = match &pat.kind {
            PatternKind::Wildcard => PatternKind::Wildcard,
            PatternKind::Var(name) => {
                self.add_local(name);
                PatternKind::Var(name.clone())
            }
            PatternKind::Int(v, suffix) => PatternKind::Int(*v, *suffix),
            PatternKind::Bool(v) => PatternKind::Bool(*v),
            PatternKind::Nil => PatternKind::Nil,
            PatternKind::Const { module, name } => {
                if let Some(alias) = module {
                    if !self.imports.contains_key(alias) {
                        return Err(self.err(Diagnostic::new(
                            format!("unknown package `{}`", alias),
                            pat.span,
                        )));
                    }
                }
                match self.resolve_const_name(module, name, pat.span)? {
                    Some(mangled) => PatternKind::Const {
                        module: None,
                        name: mangled,
                    },
                    None => {
                        let msg = match module {
                            Some(alias) => format!("package `{}` has no constant `{}`", alias, name),
                            None => format!("unknown constant `{}` in pattern", name),
                        };
                        return Err(self.err(Diagnostic::new(msg, pat.span)));
                    }
                }
            }
            PatternKind::Range {
                start,
                end,
                inclusive,
            } => PatternKind::Range {
                start: Box::new(self.rewrite_pattern(start)?),
                end: Box::new(self.rewrite_pattern(end)?),
                inclusive: *inclusive,
            },
            PatternKind::Or(alts) => {
                let mut ralts = Vec::with_capacity(alts.len());
                for alt in alts {
                    ralts.push(self.rewrite_pattern(alt)?);
                }
                PatternKind::Or(ralts)
            }
            PatternKind::Constructor {
                module,
                name,
                args,
                has_rest,
            } => {
                if args.is_empty() && !has_rest {
                    if let Some(mangled) = self.resolve_const_name(module, name, pat.span)? {
                        return Ok(Pattern {
                            kind: PatternKind::Const {
                                module: None,
                                name: mangled,
                            },
                            span: pat.span,
                        });
                    }
                }
                let rname = self.resolve_ctor_name(module, name, pat.span)?;
                let mut rargs = Vec::with_capacity(args.len());
                for a in args {
                    rargs.push(PatternArg {
                        label: a.label.clone(),
                        pattern: self.rewrite_pattern(&a.pattern)?,
                    });
                }
                PatternKind::Constructor {
                    module: None,
                    name: rname,
                    args: rargs,
                    has_rest: *has_rest,
                }
            }
        };
        Ok(Pattern {
            kind,
            span: pat.span,
        })
    }
}

fn shift_span(s: &mut Span, off: usize) {
    s.start += off;
    s.end += off;
}

fn shift_module_spans(m: &mut Module, off: usize) {
    for imp in &mut m.imports {
        shift_span(&mut imp.span, off);
    }
    for c in &mut m.consts {
        shift_span(&mut c.span, off);
        if let Some(te) = &mut c.ty {
            shift_type_expr_spans(te, off);
        }
        shift_expr_spans(&mut c.value, off);
    }
    for td in &mut m.types {
        shift_span(&mut td.span, off);
        for v in &mut td.variants {
            shift_span(&mut v.span, off);
            for f in &mut v.fields {
                shift_span(&mut f.span, off);
                shift_type_expr_spans(&mut f.ty, off);
            }
        }
    }
    for f in &mut m.functions {
        shift_span(&mut f.span, off);
        for p in &mut f.params {
            shift_span(&mut p.span, off);
            shift_type_expr_spans(&mut p.ty, off);
            if let Some(d) = &mut p.default {
                shift_expr_spans(d, off);
            }
        }
        if let Some(rt) = &mut f.ret_type {
            shift_type_expr_spans(rt, off);
        }
        shift_block_spans(&mut f.body, off);
    }
    for t in &mut m.tests {
        shift_span(&mut t.span, off);
        shift_block_spans(&mut t.body, off);
    }
}

fn shift_array_len_spans(len: &mut ArrayLen, off: usize) {
    if let ArrayLen::Const { span, .. } = len {
        shift_span(span, off);
    }
}

fn shift_type_expr_spans(te: &mut TypeExpr, off: usize) {
    shift_span(&mut te.span, off);
    for a in &mut te.args {
        shift_type_expr_spans(a, off);
    }
    if let Some(alen) = &mut te.array_len {
        shift_array_len_spans(alen, off);
    }
    if let Some((fparams, fret)) = &mut te.fn_sig {
        for (_, pty) in fparams {
            shift_type_expr_spans(pty, off);
        }
        shift_type_expr_spans(fret, off);
    }
}

fn shift_block_spans(b: &mut Block, off: usize) {
    shift_span(&mut b.span, off);
    for s in &mut b.stmts {
        match s {
            Stmt::Let { ty, value, span, .. } => {
                shift_span(span, off);
                if let Some(te) = ty {
                    shift_type_expr_spans(te, off);
                }
                shift_expr_spans(value, off);
            }
            Stmt::LetElse {
                pattern,
                value,
                else_body,
                span,
            } => {
                shift_span(span, off);
                shift_pattern_spans(pattern, off);
                shift_expr_spans(value, off);
                shift_block_spans(else_body, off);
            }
            Stmt::LetPat {
                pattern,
                value,
                span,
            } => {
                shift_span(span, off);
                shift_pattern_spans(pattern, off);
                shift_expr_spans(value, off);
            }
            Stmt::Assign { target, value, span } => {
                shift_span(&mut target.span, off);
                for step in &mut target.steps {
                    if let PlaceStep::Index(idx) = step {
                        shift_expr_spans(idx, off);
                    }
                }
                shift_span(span, off);
                shift_expr_spans(value, off);
            }
            Stmt::While { cond, body, span } => {
                shift_span(span, off);
                shift_expr_spans(cond, off);
                shift_block_spans(body, off);
            }
            Stmt::WhileLet {
                pattern,
                scrutinee,
                body,
                span,
            } => {
                shift_span(span, off);
                shift_pattern_spans(pattern, off);
                shift_expr_spans(scrutinee, off);
                shift_block_spans(body, off);
            }
            Stmt::For {
                var_span,
                iter,
                body,
                span,
                ..
            } => {
                shift_span(var_span, off);
                shift_span(span, off);
                match iter {
                    ForIter::Range { start, end, .. } => {
                        shift_expr_spans(start, off);
                        shift_expr_spans(end, off);
                    }
                    ForIter::Collection(expr) => shift_expr_spans(expr, off),
                }
                shift_block_spans(body, off);
            }
            Stmt::Defer { expr, span } => {
                shift_span(span, off);
                shift_expr_spans(expr, off);
            }
            Stmt::Expr(e) => shift_expr_spans(e, off),
        }
    }
    if let Some(t) = &mut b.tail {
        shift_expr_spans(t, off);
    }
}

fn shift_expr_spans(e: &mut Expr, off: usize) {
    shift_span(&mut e.span, off);
    match &mut e.kind {
        ExprKind::Borrow { inner, .. }
        | ExprKind::Unary { expr: inner, .. }
        | ExprKind::Try(inner) => {
            shift_expr_spans(inner, off);
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            shift_expr_spans(lhs, off);
            shift_expr_spans(rhs, off);
        }
        ExprKind::Call { callee, args } => {
            shift_expr_spans(callee, off);
            for a in args {
                if let Some((_, sp)) = &mut a.label {
                    shift_span(sp, off);
                }
                shift_expr_spans(&mut a.value, off);
            }
        }
        ExprKind::FieldAccess { target, .. } => shift_expr_spans(target, off),
        ExprKind::Constructor { args, .. } => {
            for a in args {
                if let Some((_, sp)) = &mut a.label {
                    shift_span(sp, off);
                }
                shift_expr_spans(&mut a.value, off);
            }
        }
        ExprKind::Case { scrutinee, arms } => {
            shift_expr_spans(scrutinee, off);
            for arm in arms {
                shift_span(&mut arm.span, off);
                shift_pattern_spans(&mut arm.pattern, off);
                shift_expr_spans(&mut arm.body, off);
            }
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            shift_expr_spans(cond, off);
            shift_block_spans(then_branch, off);
            if let Some(eb) = else_branch {
                shift_expr_spans(eb, off);
            }
        }
        ExprKind::Block(b) | ExprKind::Spawn(b) | ExprKind::ThreadScope(b) => {
            shift_block_spans(b, off);
        }
        ExprKind::Return(Some(v)) => shift_expr_spans(v, off),
        ExprKind::StringInterp(parts) => {
            for p in parts {
                if let InterpPart::Expr(e) = p {
                    shift_expr_spans(e, off);
                }
            }
        }
        ExprKind::ArrayLit(elems) => {
            for e in elems {
                shift_expr_spans(e, off);
            }
        }
        ExprKind::ArrayRepeat { value, len } => {
            shift_expr_spans(value, off);
            shift_array_len_spans(len, off);
        }
        ExprKind::Index { target, index } => {
            shift_expr_spans(target, off);
            shift_expr_spans(index, off);
        }
        ExprKind::Closure {
            params,
            ret_type,
            body,
        }
        | ExprKind::OwnedClosure {
            params,
            ret_type,
            body,
        } => {
            for p in params {
                shift_span(&mut p.span, off);
                if let Some(ty) = &mut p.ty {
                    shift_type_expr_spans(ty, off);
                }
            }
            if let Some(rt) = ret_type {
                shift_type_expr_spans(rt, off);
            }
            shift_block_spans(body, off);
        }
        _ => {}
    }
}

fn shift_pattern_spans(p: &mut Pattern, off: usize) {
    shift_span(&mut p.span, off);
    match &mut p.kind {
        PatternKind::Constructor { args, .. } => {
            for a in args {
                if let Some((_, sp)) = &mut a.label {
                    shift_span(sp, off);
                }
                shift_pattern_spans(&mut a.pattern, off);
            }
        }
        PatternKind::Range { start, end, .. } => {
            shift_pattern_spans(start, off);
            shift_pattern_spans(end, off);
        }
        PatternKind::Or(alts) => {
            for alt in alts {
                shift_pattern_spans(alt, off);
            }
        }
        _ => {}
    }
}

pub fn expand_embeds(module: &mut Module, source_file: &Path) -> Result<(), Diagnostic> {
    let base_dir = source_file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    for c in &mut module.consts {
        expand_embeds_in_expr(&mut c.value, base_dir)?;
    }
    for f in &mut module.functions {
        if f.name == "embed_str" {
            return Err(Diagnostic::new(
                "cannot define function named `embed_str` (reserved built-in)",
                f.span,
            ));
        }
        for p in &mut f.params {
            if let Some(d) = &mut p.default {
                expand_embeds_in_expr(d, base_dir)?;
            }
        }
        expand_embeds_in_block(&mut f.body, base_dir)?;
    }
    for t in &mut module.tests {
        expand_embeds_in_block(&mut t.body, base_dir)?;
    }
    Ok(())
}

fn expand_embeds_in_block(block: &mut Block, base_dir: &Path) -> Result<(), Diagnostic> {
    for stmt in &mut block.stmts {
        expand_embeds_in_stmt(stmt, base_dir)?;
    }
    if let Some(tail) = &mut block.tail {
        expand_embeds_in_expr(tail, base_dir)?;
    }
    Ok(())
}

fn expand_embeds_in_stmt(stmt: &mut Stmt, base_dir: &Path) -> Result<(), Diagnostic> {
    match stmt {
        Stmt::Let { value, .. } | Stmt::LetPat { value, .. } => {
            expand_embeds_in_expr(value, base_dir)
        }
        Stmt::LetElse {
            value, else_body, ..
        } => {
            expand_embeds_in_expr(value, base_dir)?;
            expand_embeds_in_block(else_body, base_dir)
        }
        Stmt::Assign { target, value, .. } => {
            for step in &mut target.steps {
                if let PlaceStep::Index(idx) = step {
                    expand_embeds_in_expr(idx, base_dir)?;
                }
            }
            expand_embeds_in_expr(value, base_dir)
        }
        Stmt::While { cond, body, .. } => {
            expand_embeds_in_expr(cond, base_dir)?;
            expand_embeds_in_block(body, base_dir)
        }
        Stmt::WhileLet {
            scrutinee, body, ..
        } => {
            expand_embeds_in_expr(scrutinee, base_dir)?;
            expand_embeds_in_block(body, base_dir)
        }
        Stmt::For { iter, body, .. } => {
            match iter {
                ForIter::Range { start, end, .. } => {
                    expand_embeds_in_expr(start, base_dir)?;
                    expand_embeds_in_expr(end, base_dir)?;
                }
                ForIter::Collection(expr) => {
                    expand_embeds_in_expr(expr, base_dir)?;
                }
            }
            expand_embeds_in_block(body, base_dir)
        }
        Stmt::Defer { expr, .. } | Stmt::Expr(expr) => expand_embeds_in_expr(expr, base_dir),
    }
}

fn expand_embeds_in_expr(expr: &mut Expr, base_dir: &Path) -> Result<(), Diagnostic> {
    match &mut expr.kind {
        ExprKind::Int(_, _)
        | ExprKind::Float(_, _)
        | ExprKind::Bool(_)
        | ExprKind::Nil
        | ExprKind::String(_)
        | ExprKind::Var(_)
        | ExprKind::Break
        | ExprKind::Continue => Ok(()),
        ExprKind::StringInterp(parts) => {
            for p in parts {
                if let InterpPart::Expr(e) = p {
                    expand_embeds_in_expr(e, base_dir)?;
                }
            }
            Ok(())
        }
        ExprKind::ArrayLit(elems) => {
            for e in elems {
                expand_embeds_in_expr(e, base_dir)?;
            }
            Ok(())
        }
        ExprKind::ArrayRepeat { value, .. } => expand_embeds_in_expr(value, base_dir),
        ExprKind::Index { target, index } => {
            expand_embeds_in_expr(target, base_dir)?;
            expand_embeds_in_expr(index, base_dir)
        }
        ExprKind::Borrow { inner, .. }
        | ExprKind::Unary { expr: inner, .. }
        | ExprKind::Try(inner) => expand_embeds_in_expr(inner, base_dir),
        ExprKind::Binary { lhs, rhs, .. } => {
            expand_embeds_in_expr(lhs, base_dir)?;
            expand_embeds_in_expr(rhs, base_dir)
        }
        ExprKind::Call { callee, args } => {
            if matches!(&callee.kind, ExprKind::Var(name) if name == "embed_str") {
                let rel_path = match args.as_slice() {
                    [arg] if arg.label.is_none() => match &arg.value.kind {
                        ExprKind::String(p) => p.clone(),
                        _ => {
                            return Err(Diagnostic::new(
                                "`embed_str` expects a single string literal file path",
                                expr.span,
                            ));
                        }
                    },
                    _ => {
                        return Err(Diagnostic::new(
                            "`embed_str` expects a single string literal file path",
                            expr.span,
                        ));
                    }
                };
                let full_path = base_dir.join(&rel_path);
                let bytes = fs::read(&full_path).map_err(|e| {
                    Diagnostic::new(
                        format!("`embed_str` failed to read `{}`: {}", rel_path, e),
                        expr.span,
                    )
                })?;
                let contents = String::from_utf8(bytes).map_err(|_| {
                    Diagnostic::new(
                        format!("`embed_str` file `{}` is not valid UTF-8", rel_path),
                        expr.span,
                    )
                })?;
                expr.kind = ExprKind::String(contents);
                return Ok(());
            }
            expand_embeds_in_expr(callee, base_dir)?;
            for a in args {
                expand_embeds_in_expr(&mut a.value, base_dir)?;
            }
            Ok(())
        }
        ExprKind::FieldAccess { target, .. } => expand_embeds_in_expr(target, base_dir),
        ExprKind::Constructor { args, .. } => {
            for a in args {
                expand_embeds_in_expr(&mut a.value, base_dir)?;
            }
            Ok(())
        }
        ExprKind::Case { scrutinee, arms } => {
            expand_embeds_in_expr(scrutinee, base_dir)?;
            for arm in arms {
                expand_embeds_in_expr(&mut arm.body, base_dir)?;
            }
            Ok(())
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            expand_embeds_in_expr(cond, base_dir)?;
            expand_embeds_in_block(then_branch, base_dir)?;
            if let Some(eb) = else_branch {
                expand_embeds_in_expr(eb, base_dir)?;
            }
            Ok(())
        }
        ExprKind::Block(b) | ExprKind::Spawn(b) | ExprKind::ThreadScope(b) => {
            expand_embeds_in_block(b, base_dir)
        }
        ExprKind::Closure { body, .. } | ExprKind::OwnedClosure { body, .. } => {
            expand_embeds_in_block(body, base_dir)
        }
        ExprKind::Return(Some(v)) => expand_embeds_in_expr(v, base_dir),
        ExprKind::Return(None) => Ok(()),
    }
}
