#!/usr/bin/env bash
# Build a disposable, diskless Linux guest per engine on Apple Silicon.
set -euo pipefail
[[ $(uname -sm) = "Darwin arm64" ]] || exit 2
root=$(git rev-parse --show-toplevel)
cd "$root"
n="$root/tests/reference/native"
ref=$1
out=$2
[[ "$out" = /* && "$ref" = /* ]] || exit 2
mkdir "$out"
vm=$(mktemp -d "$out/work.XXXXXXXX")
mkdir -p "$vm/image" "$vm/payload/bin" "$vm/bbolt"
cp "$n/packages.sh" "$vm/image/"
docker run --rm --pull=never -v "$vm/image:/out" rust:1.85-bookworm bash /out/packages.sh
swiftc "$n/vm.swift" -o "$vm/vm"
codesign -s - -f --entitlements "$n/vz.plist" "$vm/vm"
git -C "$ref" archive 0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb | tar -x -C "$vm/bbolt"
(
    cd "$vm/bbolt"
    for pkg in dmflakey robustness; do
        GOOS=linux GOARCH=arm64 CGO_ENABLED=0 go test -c -o "$vm/payload/bin/$pkg" "./tests/$pkg"
    done
    go run go.etcd.io/gofail enable .
    GOOS=linux GOARCH=arm64 CGO_ENABLED=0 go build -o "$vm/payload/bin/bbolt" ./cmd/bbolt
)
bash "$n/rust-build.sh" "$vm"
prepare_guest() {
    local engine=$1
    local dir="$vm/$engine"
    mkdir "$dir"
    sed "s/@ENGINE@/$engine/" "$n/init.in" >"$vm/payload/init"
    chmod +x "$vm/payload/init"
    (cd "$vm/payload" && find . | cpio -o -H newc) >"$dir/extra"
    cat "$vm/image/base.cpio" "$dir/extra" >"$dir/initrd"
    cp "$vm/image/vmlinuz" "$dir/kernel"
}
run_guest() {
    local engine=$1
    local dir="$vm/$engine"
    (cd "$dir" && ulimit -c 0 && "$vm/vm") >"$out/$engine.log" 2>&1
    grep -q '^END 0' "$out/$engine.log"
}
prepare_guest control
python3 "$n/overlay.py" "$ref" "$vm"
prepare_guest go
prepare_guest rust
# Each machine has private RAM and its own initrd, with no shared files or devices.
pids=()
for engine in control go rust; do
    run_guest "$engine" &
    pids+=("$!")
done
status=0
for pid in "${pids[@]}"; do wait "$pid" || status=1; done
exit "$status"
