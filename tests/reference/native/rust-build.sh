# Build only the two executables. Keep all sync fault markers in the guest.
set -eu
vm=$1
mkdir -p "$vm/rs/src/bin" "$vm/payload/rs"
cp -R src/. "$vm/rs/src/"
cp examples/bbolt.rs tests/reference/linux_io.rs "$vm/rs/src/bin/"
awk '/^\[dev-dependencies\]/{skip=1} /^\[lints\./{skip=0} !skip' Cargo.toml >"$vm/rs/Cargo.toml"
cp Cargo.lock "$vm/rs/"
cd "$vm"
python3 - <<'PY'
from pathlib import Path
for file,needle,stage in [('tx','if let Err(error) = db.sync_file() {','beforeSyncDataPages'),('db','if let Err(error) = self.sync_file() {\n                self.restore_meta_slot','beforeSyncMetaPage')]:
 p=Path('rs/src/'+file+'.rs')
 s=p.read_text()
 if s.count(needle)!=1: raise ValueError('sync boundary changed')
 p.write_text(s.replace(needle, 'if std::path::Path::new("/tmp/'+stage+'").exists() { eprintln!("FAULT '+stage+'"); std::process::abort(); }\n            '+needle))
PY
docker run --rm --pull=never --network none -v "$PWD/rs:/build:ro" -v "$HOME/.cargo/registry:/cache:ro" -v "$PWD/payload/rs:/out" rust:1.85-bookworm bash -ec 'mkdir -p /usr/local/cargo/registry; cp -R /cache/{cache,index} /usr/local/cargo/registry/; cp -R /build /tmp/src; cd /tmp/src; cargo build --offline --release --bins; cp target/release/{bbolt,linux_io} /out/'
