//! Writes the deterministic persistent seed corpus (FR-052).
//!
//! usage: seedgen <corpus-root>

fn main() {
    let mut args = std::env::args_os().skip(1);
    let Some(root) = args.next() else {
        eprintln!("usage: seedgen <corpus-root>");
        std::process::exit(2);
    };
    boltdb_fuzz::seedgen::generate(std::path::Path::new(&root));
    println!("seed corpus written to {:?}", root);
}
