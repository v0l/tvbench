use std::path::{Path, PathBuf};
use std::process::ExitCode;

use tv_app::bench::{conformance, html, model, report};

fn usage() -> ExitCode {
    eprintln!(
        "usage: tvbench-bench report FILE [FILE2]\n       tvbench-bench html FILE [OUT.html]\n       tvbench-bench conformance DIR_OR_FILE..."
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("report") if (2..=3).contains(&args.len()) => {
            let paths: Vec<PathBuf> = args[1..].iter().map(PathBuf::from).collect();
            let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
            match report::report(&refs) {
                Ok(t) => {
                    print!("{t}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("html") if (2..=3).contains(&args.len()) => {
            let input = Path::new(&args[1]);
            let out = args
                .get(2)
                .map(PathBuf::from)
                .unwrap_or_else(|| input.with_extension("html"));
            match model::load(input) {
                Ok((run, frames)) => match std::fs::write(&out, html::page(&run, &frames)) {
                    Ok(()) => {
                        println!("{}", out.display());
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("{}: {e}", out.display());
                        ExitCode::FAILURE
                    }
                },
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("conformance") if args.len() >= 2 => {
            let dirs: Vec<PathBuf> = args[1..].iter().map(PathBuf::from).collect();
            let results = conformance::run_dirs(&dirs);
            let mut rows = Vec::new();
            let mut broken = false;
            for r in results {
                match r {
                    Ok(row) => rows.push(row),
                    Err(e) => {
                        eprintln!("{e}");
                        broken = true;
                    }
                }
            }
            print!("{}", conformance::table(&rows));
            if broken || rows.iter().any(|r| !r.passed()) {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        _ => usage(),
    }
}
