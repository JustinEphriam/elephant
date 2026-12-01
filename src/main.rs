use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

fn print_usage() {
    eprintln!("Elephant (.elph) v0.1 compiler");
    eprintln!();
    eprintln!("Usage:");
    eprintln!("  elephant check <file.elph | dir>");
    eprintln!("  elephant build <file.elph | dir> [-o <out>] [--emit-c]");
    eprintln!("  elephant run <file.elph | dir> [-- <args>...]");
}

fn compile_c_to_binary(c_source: &str, c_path: &Path, bin_path: &Path) -> Result<(), String> {
    fs::write(c_path, c_source)
        .map_err(|e| format!("failed to write C file {}: {}", c_path.display(), e))?;

    let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let status = Command::new(&cc)
        .arg("-std=c11")
        .arg("-O2")
        .arg("-g")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-Wno-unused-parameter")
        .arg("-Wno-unused-variable")
        .arg("-pthread")
        .arg(c_path)
        .arg("-o")
        .arg(bin_path)
        .status()
        .map_err(|e| format!("failed to invoke C compiler `{}`: {}", cc, e))?;

    if !status.success() {
        return Err(format!("C compiler `{}` failed with status {}", cc, status));
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        print_usage();
        process::exit(1);
    }

    let cmd = args[1].as_str();
    let input_path = PathBuf::from(&args[2]);
    let display_name = input_path.to_string_lossy().to_string();

    match cmd {
        "check" => {
            if let Err(err) = elephant::check_path(&input_path) {
                eprint!("{}", err);
                process::exit(1);
            }
            println!("OK: {}", display_name);
        }
        "build" => {
            let mut out_path: Option<PathBuf> = None;
            let mut emit_c = false;
            let mut i = 3;
            while i < args.len() {
                match args[i].as_str() {
                    "-o" => {
                        i += 1;
                        if i >= args.len() {
                            eprintln!("error: expected output path after `-o`");
                            process::exit(1);
                        }
                        out_path = Some(PathBuf::from(&args[i]));
                    }
                    "--emit-c" => {
                        emit_c = true;
                    }
                    other => {
                        eprintln!("error: unknown flag `{}`", other);
                        process::exit(1);
                    }
                }
                i += 1;
            }

            let c_source = match elephant::compile_path_to_c(&input_path) {
                Ok(c) => c,
                Err(err) => {
                    eprint!("{}", err);
                    process::exit(1);
                }
            };

            let stem = input_path
                .file_stem()
                .or_else(|| input_path.file_name())
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "a.out".into());
            let bin_path = out_path.unwrap_or_else(|| PathBuf::from(&stem));

            if emit_c {
                let c_out = bin_path.with_extension("c");
                if let Err(e) = fs::write(&c_out, &c_source) {
                    eprintln!("error: failed to write {}: {}", c_out.display(), e);
                    process::exit(1);
                }
                println!("Wrote {}", c_out.display());
                return;
            }

            let tmp_c = env::temp_dir().join(format!("elephant_{}_{}.c", stem, process::id()));
            if let Err(e) = compile_c_to_binary(&c_source, &tmp_c, &bin_path) {
                let _ = fs::remove_file(&tmp_c);
                eprintln!("error: {}", e);
                process::exit(1);
            }
            let _ = fs::remove_file(&tmp_c);
            println!("Built {}", bin_path.display());
        }
        "run" => {
            let mut prog_args: &[String] = &[];
            if args.len() > 3 {
                if args[3] == "--" {
                    prog_args = &args[4..];
                } else {
                    prog_args = &args[3..];
                }
            }
            let c_source = match elephant::compile_path_to_c(&input_path) {
                Ok(c) => c,
                Err(err) => {
                    eprint!("{}", err);
                    process::exit(1);
                }
            };
            let pid = process::id();
            let tmp_dir = env::temp_dir().join(format!("elephant_run_{}", pid));
            if let Err(e) = fs::create_dir_all(&tmp_dir) {
                eprintln!("error: failed to create temp dir: {}", e);
                process::exit(1);
            }
            let tmp_c = tmp_dir.join("main.c");
            let tmp_bin = tmp_dir.join("prog");
            if let Err(e) = compile_c_to_binary(&c_source, &tmp_c, &tmp_bin) {
                let _ = fs::remove_dir_all(&tmp_dir);
                eprintln!("error: {}", e);
                process::exit(1);
            }
            let status = Command::new(&tmp_bin).args(prog_args).status();
            let _ = fs::remove_dir_all(&tmp_dir);
            match status {
                Ok(st) => process::exit(st.code().unwrap_or(1)),
                Err(e) => {
                    eprintln!("error: failed to execute binary: {}", e);
                    process::exit(1);
                }
            }
        }
        _ => {
            print_usage();
            process::exit(1);
        }
    }
}
