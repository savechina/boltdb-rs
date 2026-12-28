//! Deterministic replay of fuzz target inputs (FR-052).
//!
//! usage: replay <target> <input-file>...
//!        replay <target> --runs=N            (libFuzzer-style run budget ignored)

fn main() {
    let mut args = std::env::args_os().skip(1);
    let Some(target) = args.next().map(std::path::PathBuf::from) else {
        eprintln!("usage: replay <target> <input-file>...");
        std::process::exit(2);
    };
    let target = target.to_string_lossy().into_owned();
    let mut inputs: Vec<std::path::PathBuf> = Vec::new();
    for arg in args {
        let path = std::path::PathBuf::from(arg);
        let name = path.to_string_lossy();
        if name.starts_with('-') {
            continue;
        }
        inputs.push(path);
    }
    if inputs.is_empty() {
        eprintln!("replay: no input files for {target}");
        std::process::exit(2);
    }
    for input in inputs {
        let bytes = std::fs::read(&input).unwrap_or_else(|error| {
            panic!("replay: cannot read {}: {error}", input.display());
        });
        if !boltdb_fuzz::replay(&target, &bytes) {
            eprintln!("replay: unknown target {target}");
            std::process::exit(2);
        }
        println!("replay ok: {target} {}", input.display());
    }
}
