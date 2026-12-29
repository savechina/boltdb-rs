#!/usr/bin/env bash
# Build one disposable, diskless Linux guest per engine.
set -euo pipefail
case "$(uname -sm)" in
    "Darwin arm64")
        [[ $(sysctl -n kern.hv_support) = 1 ]] || exit 2
        arch=arm64
        ;;
    "Linux x86_64")
        [[ -c /dev/kvm && -r /dev/kvm && -w /dev/kvm ]] || exit 2
        command -v qemu-system-x86_64 >/dev/null
        arch=amd64
        ;;
    *) echo "Unsupported recovery runner" >&2; exit 2 ;;
esac
[[ $(docker image inspect --format '{{.Architecture}}' rust:1.85-bookworm) = "$arch" ]] || exit 2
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
if [[ "$arch" = arm64 ]]; then
    swiftc "$n/vm.swift" -o "$vm/vm"
    codesign -s - -f --entitlements "$n/vz.plist" "$vm/vm"
fi
git -C "$ref" archive 0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb | tar -x -C "$vm/bbolt"
(
    cd "$vm/bbolt"
    for pkg in dmflakey robustness; do
        GOOS=linux GOARCH="$arch" CGO_ENABLED=0 go test -c -o "$vm/payload/bin/$pkg" "./tests/$pkg"
    done
    go run go.etcd.io/gofail enable .
    GOOS=linux GOARCH="$arch" CGO_ENABLED=0 go build -o "$vm/payload/bin/bbolt" ./cmd/bbolt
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
    if [[ "$arch" = amd64 ]]; then
        (cd "$dir" && ulimit -c 0 && bash "$n/kvm.sh") >"$out/$engine.log" 2>&1
    else
        (cd "$dir" && ulimit -c 0 && "$vm/vm") >"$out/$engine.log" 2>&1
    fi
    grep -q '^END 0' "$out/$engine.log"
}
prepare_guest control
GOARCH="$arch" python3 "$n/overlay.py" "$ref" "$vm"
prepare_guest go
prepare_guest rust
# Each machine has private RAM and its own initrd, with no shared files or devices.
if [[ "$arch" = amd64 ]]; then
    # A hosted Linux runner needs room for the host and one 5 GiB guest.
    for engine in control go rust; do run_guest "$engine"; done
    exit 0
fi
pids=()
for engine in control go rust; do
    run_guest "$engine" &
    pids+=("$!")
done
status=0
for pid in "${pids[@]}"; do wait "$pid" || status=1; done
exit "$status"
