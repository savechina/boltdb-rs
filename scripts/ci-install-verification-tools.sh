#!/usr/bin/env bash
# Install the pinned verification toolchain used by CI release gates.
set -euo pipefail

usage() {
  cat <<'USAGE'
Install the pinned verification toolchain used by the CI release gates:
cargo-nextest, cargo-fuzz, the pinned Verus release (hash-verified), and the
pinned Kani verifier with its CBMC release.

WARNING: downloads hundreds of megabytes over the network (rustup toolchain,
Verus release zip, tla2tools jar, cargo installs).

Pinned versions: verify/formal/verus.json and verify/formal/kani/kani.json.

usage: scripts/ci-install-verification-tools.sh

options:
  -h, --help      show this help and exit

notes:
  targets Linux x86_64 CI runners; takes no arguments
USAGE
}

for arg in "$@"; do
  case "$arg" in
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown argument: $arg" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

os="$(uname -s)"
arch="$(uname -m)"
if [[ "$os" != "Linux" || "$arch" != "x86_64" ]]; then
  echo "error: scripts/ci-install-verification-tools.sh installs the Linux-x86_64 CI toolchain (host: $os/$arch)" >&2
  echo "this installer is CI-oriented and must not run on this platform" >&2
  echo "macOS developers must install Verus and Kani manually per the pins in" >&2
  echo "verify/formal/verus.json and verify/formal/kani/kani.json" >&2
  exit 2
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

need() {
  command -v "$1" >/dev/null 2>&1 || {
    echo "required tool missing: $1" >&2
    exit 2
  }
}

need cargo
need rustc
need rustup
need curl
need unzip
need java
need go
need python3

# Cargo subcommands required by the gates (not installed by rustup).
cargo nextest --version >/dev/null 2>&1 || cargo install --locked cargo-nextest
cargo fuzz --version >/dev/null 2>&1 || cargo install --locked cargo-fuzz

# Verus: pin from verify/formal/verus.json and verify the published asset hash.
verus_version="$(python3 -c 'import json; print(json.load(open("verify/formal/verus.json"))["version"])')"
verus_url="$(python3 -c 'import json; print(json.load(open("verify/formal/verus.json"))["release_url"])')"
verus_rust="$(python3 -c 'import json; print(json.load(open("verify/formal/verus.json"))["rustup_toolchain"])')"
asset="verus-${verus_version}-x86-linux.zip"
expected="$(python3 -c 'import json,sys; print(json.load(open("verify/formal/verus.json"))["asset_sha256"][sys.argv[1]])' "$asset")"
rustup toolchain install "$verus_rust" --profile minimal
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL --retry 3 --max-time 300 -o "$tmp/$asset" "$verus_url/$asset"
printf '%s  %s\n' "$expected" "$tmp/$asset" | sha256sum -c -
unzip -q "$tmp/$asset" -d "$tmp/verus"
verus_dir="$(dirname "$(find "$tmp/verus" -type f -name verus | head -n1)")"
[[ -n "$verus_dir" ]] || { echo "Verus archive has no verus binary" >&2; exit 2; }
mkdir -p "$HOME/.verus"
cp -a "$verus_dir"/. "$HOME/.verus"/
export PATH="$HOME/.verus:$PATH"
export VERUS_HOME="$HOME/.verus"
verus --version
cargo verus --help >/dev/null

# Kani: pin from verify/formal/kani/kani.json. `cargo kani setup` installs the
# matching CBMC release; the gate separately verifies the reported versions.
kani_version="$(python3 -c 'import json; print(json.load(open("verify/formal/kani/kani.json"))["kani"])')"
cargo kani --version >/dev/null 2>&1 || cargo install --locked kani-verifier --version "$kani_version"
cargo kani setup
cargo kani --version
