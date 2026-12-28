#!/usr/bin/env bash
# Verify the packaged library from a consumer outside the repository.
set -euo pipefail
cd "$(dirname "$0")/.."
# Isolate archive and consumer builds from local build caches.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tmp=$(cd "$tmp" && pwd -P)
export CARGO_TARGET_DIR="$tmp/target"
cargo check --locked --lib
cargo check --locked --lib --all-features
cargo package --locked
archive=$(cargo metadata --locked --no-deps --format-version 1 | python3 -c '
import json, pathlib, sys
data = json.load(sys.stdin)
pkg, = [p for p in data["packages"] if p["name"] == "boltdb-rs"]
print(pathlib.Path(data["target_directory"]) / "package" / ("boltdb-rs-" + pkg["version"] + ".crate"))
')
tar -xf "$archive" -C "$tmp"
cd "$tmp"
mv boltdb-rs-* packaged
for file in Cargo.toml README.md LICENSE src/lib.rs; do
    test -s "packaged/$file" || { echo "Missing crate file $file" >&2; exit 1; }
done
mkdir src
cat > Cargo.toml <<'TOML'
[workspace]
# Keep the library's development dependencies out of the consumer lock.
exclude = ["packaged"]
[package]
name = "boltdb-consumer"
version = "0.0.0"
edition = "2024"
[dependencies]
boltdb-rs = { path = "packaged" }
[features]
surgery = ["boltdb-rs/surgery"]
TOML
cat > src/main.rs <<'RS'
use boltdb::{DB, Options};
fn read<'bucket>(bucket: &'bucket boltdb::Bucket<'_>) -> Option<&'bucket [u8]> {
    bucket.get(b"k")
}
fn main() -> boltdb::Result<()> {
    let _logger = boltdb::DefaultLogger::with_writer(Box::new(Vec::<u8>::new()));
    let _managed = boltdb::Error::TxManaged;
    let path = if cfg!(feature = "surgery") { "surgery.db" } else { "default.db" };
    let db = DB::open_with(path, Options::default())?;
    db.update(|tx| tx.create_bucket(b"test")?.put(b"k", b"v"))?;
    db.close()?;
    let db = DB::open_with(path, Options::default())?;
    db.view(|tx| {
        assert_eq!(read(&tx.bucket(b"test").unwrap()), Some(b"v".as_slice()));
        Ok(())
    })?;
    db.close()
}
RS
# Consumers resolve transitive dependencies independently of the library.
cargo generate-lockfile
cargo audit --deny unsound --file Cargo.lock
cargo run --quiet --locked
cargo run --quiet --locked --features surgery
