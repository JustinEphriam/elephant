pub mod ast;
pub mod borrowcheck;
pub mod codegen_c;
pub mod lexer;
pub mod mono;
pub mod package;
pub mod parser;
pub mod span;
pub mod typecheck;
pub mod types;

use std::path::Path;

use crate::span::format_diagnostic;

pub use codegen_c::BuildMode;

pub fn check_source(source: &str, filename: &str) -> Result<(), String> {
    let tokens = lexer::lex(source).map_err(|d| format_diagnostic(source, filename, &d))?;
    let mut parser = parser::Parser::new(tokens);
    let mut module = parser
        .parse_module()
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    package::expand_embeds(&mut module, Path::new(filename))
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    let typed = typecheck::typecheck_module(&module)
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    let _checked = borrowcheck::borrowcheck_module(&typed)
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    Ok(())
}

pub fn compile_to_c(source: &str, filename: &str) -> Result<String, String> {
    compile_to_c_with_mode(source, filename, BuildMode::Checked)
}

pub fn compile_to_c_with_mode(
    source: &str,
    filename: &str,
    mode: BuildMode,
) -> Result<String, String> {
    let tokens = lexer::lex(source).map_err(|d| format_diagnostic(source, filename, &d))?;
    let mut parser = parser::Parser::new(tokens);
    let mut module = parser
        .parse_module()
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    package::expand_embeds(&mut module, Path::new(filename))
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    let typed = typecheck::typecheck_module(&module)
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    let checked = borrowcheck::borrowcheck_module(&typed)
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    let mono =
        mono::monomorphize(&checked).map_err(|d| format_diagnostic(source, filename, &d))?;
    let units = [package::SourceUnit {
        filename: filename.to_string(),
        source: source.to_string(),
        base_offset: 0,
    }];
    Ok(codegen_c::generate_c_with_options(&mono, &units, mode))
}

pub fn check_path(path: &Path) -> Result<(), String> {
    let loaded = package::load_package_from_path(path)?;
    let typed = typecheck::typecheck_module(&loaded.module)
        .map_err(|d| package::format_package_diagnostic(&loaded.units, &d))?;
    let _checked = borrowcheck::borrowcheck_module(&typed)
        .map_err(|d| package::format_package_diagnostic(&loaded.units, &d))?;
    Ok(())
}

pub fn compile_path_to_c(path: &Path) -> Result<String, String> {
    compile_path_to_c_with_mode(path, BuildMode::Checked)
}

pub fn compile_path_to_c_with_mode(path: &Path, mode: BuildMode) -> Result<String, String> {
    let loaded = package::load_package_from_path(path)?;
    let typed = typecheck::typecheck_module(&loaded.module)
        .map_err(|d| package::format_package_diagnostic(&loaded.units, &d))?;
    let checked = borrowcheck::borrowcheck_module(&typed)
        .map_err(|d| package::format_package_diagnostic(&loaded.units, &d))?;
    let mono = mono::monomorphize(&checked)
        .map_err(|d| package::format_package_diagnostic(&loaded.units, &d))?;
    Ok(codegen_c::generate_c_with_options(&mono, &loaded.units, mode))
}

pub fn compile_tests_to_c(source: &str, filename: &str) -> Result<String, String> {
    compile_tests_to_c_with_mode(source, filename, BuildMode::Checked)
}

pub fn compile_tests_to_c_with_mode(
    source: &str,
    filename: &str,
    mode: BuildMode,
) -> Result<String, String> {
    let tokens = lexer::lex(source).map_err(|d| format_diagnostic(source, filename, &d))?;
    let mut parser = parser::Parser::new(tokens);
    let mut module = parser
        .parse_module()
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    package::expand_embeds(&mut module, Path::new(filename))
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    let typed = typecheck::typecheck_module(&module)
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    let checked = borrowcheck::borrowcheck_module(&typed)
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    let mono = mono::monomorphize_tests(&checked, true)
        .map_err(|d| format_diagnostic(source, filename, &d))?;
    let units = [package::SourceUnit {
        filename: filename.to_string(),
        source: source.to_string(),
        base_offset: 0,
    }];
    Ok(codegen_c::generate_c_with_options(&mono, &units, mode))
}

pub fn compile_path_tests_to_c(path: &Path, include_imports: bool) -> Result<String, String> {
    compile_path_tests_to_c_with_mode(path, include_imports, BuildMode::Checked)
}

pub fn compile_path_tests_to_c_with_mode(
    path: &Path,
    include_imports: bool,
    mode: BuildMode,
) -> Result<String, String> {
    let loaded = package::load_package_from_path(path)?;
    let typed = typecheck::typecheck_module(&loaded.module)
        .map_err(|d| package::format_package_diagnostic(&loaded.units, &d))?;
    let checked = borrowcheck::borrowcheck_module(&typed)
        .map_err(|d| package::format_package_diagnostic(&loaded.units, &d))?;
    let mono = mono::monomorphize_tests(&checked, include_imports)
        .map_err(|d| package::format_package_diagnostic(&loaded.units, &d))?;
    Ok(codegen_c::generate_c_with_options(&mono, &loaded.units, mode))
}
