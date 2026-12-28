#!/usr/bin/env bash
# Local v0.0.1 upgrade smoke test. Never touch an application database.
set -euo pipefail
cd "$(dirname "$0")/.."
previous=a06ac4f233b074cdf70811e48993f29afb9b12fe
[[ "$(git rev-parse 'v0.0.1^{commit}')" == "$previous" ]] || {
  echo "Expected the released v0.0.1 tag at $previous" >&2
  exit 1
}
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/old" "$work/candidate"
git archive "$previous" Cargo.toml Cargo.lock src examples benches | tar -xf - -C "$work/old"
cp -R Cargo.toml Cargo.lock src examples benches "$work/candidate/"
cat > "$work/client.rs" <<'RS'
use boltdb::{DB, Result};

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let generation: u64 = args[2].parse().unwrap();
    let db = DB::open(&args[1])?;
    if generation > 0 {
        db.view(|tx| {
            let root = tx.bucket(b"root").unwrap();
            let child = root.bucket(b"child").unwrap();
            assert_eq!(child.sequence()?, generation);
            assert_eq!(child.get(b"blob").unwrap(), vec![generation as u8; 16384]);
            if args[3] == "check" {
                assert_eq!(child.get(b"go"), Some(b"ok".as_slice()));
            }
            assert!(tx.check(Default::default()).is_empty());
            Ok(())
        })?;
    }
    if args[3] == "write" {
        db.update(|tx| {
            let root = tx.create_bucket_if_not_exists(b"root")?;
            let child = root.create_bucket_if_not_exists(b"child")?;
            assert_eq!(child.next_sequence()?, generation + 1);
            child.put(b"blob", &vec![(generation + 1) as u8; 16384])
        })?;
    }
    db.close()
}
RS
for tree in old candidate; do
  cp "$work/client.rs" "$work/$tree/examples/upgrade_probe.rs"
  # Isolate artifacts even when the two source trees share a package version.
  cargo build --locked --quiet --manifest-path "$work/$tree/Cargo.toml" \
    --target-dir "$work/$tree/target" --example upgrade_probe
  cp "$work/$tree/target/debug/examples/upgrade_probe" "$work/$tree-client"
done
(cd tests/go && go build -o "$work/interop" ./interop)
db="$work/upgrade.db"
"$work/old-client" "$db" 0 write
"$work/interop" check "$db"
"$work/candidate-client" "$db" 1 write
"$work/interop" check "$db"
"$work/old-client" "$db" 2 write
"$work/interop" check "$db"
echo '[{"kind":"put","path":["726f6f74","6368696c64"],"key":"676f","value":"6f6b"}]' > "$work/go.json"
"$work/interop" diff "$db" "$work/go.json" > "$work/snapshot.json"
"$work/interop" check "$db"
"$work/candidate-client" "$db" 3 check
"$work/old-client" "$db" 3 check
echo "PASS v0.0.1 / candidate / bbolt file upgrade smoke"
