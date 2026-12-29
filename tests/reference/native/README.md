# Linux fault comparisons

The recovery job starts three fresh Linux machines. Use an isolated runner
with Go, Docker, cpio, a native `rust:1.85-bookworm` image and a Cargo
registry containing the locked Linux dependencies. The package builder
needs the signed Debian bookworm package repository.

- On Apple Silicon use Xcode command-line tools and the Virtualization
  framework. The three guests run in parallel with 5 GiB of RAM each.
- On Linux x86_64 use QEMU with read and write access to `/dev/kvm`.
  The guests run serially to limit host memory usage. The launcher
  requires hardware acceleration and propagates a 550-second timeout.
- The default CI job requests Ubuntu 24.04 and checks prerequisites on
  every run. If the hosted machine lacks KVM, provide an isolated
  runner label through `BOLTDB_NATIVE_RUNNER`. Dedicated runners must
  have all prerequisites installed before dispatch.

From the repository root run the following comparison with the pinned
bbolt checkout.

```sh
source .env.local
BOLTDB_NATIVE_VM=1 python3 scripts/build-verification-report.py --pairs-only \
  --bbolt-dir "$BBOLT_ROOT" --output-dir target/verification-native
```

The build runs in temporary directories. The package helper runs only
inside a build container. The guest init file runs only as PID 1. Do
not run it on a host. Both launchers provide a console,
an entropy source and a RAM filesystem. There is no shared directory,
host disk, network adapter or host device passthrough. The sparse loop
images and dm-flakey targets disappear on guest shutdown.

The control guest uses the original two Go test packages. The Go and
Rust guests run the same pinned test controllers with an overlay. The
dmflakey controller performs the original mount, syncfs and device
transitions. The Rust leg uses linux_io.rs for the file writes, fsyncs
and reads. The robustness controller runs each engine's own bench and
check commands with the upstream durations, mount options and batch
size. For both paired legs the length of the subtest name selects one
of the two pre-sync panic sites. The Rust build inserts abort probes in
a scratch source copy. Every armed site must appear in the child log.
The unmodified Go control retains all six random choices. Two deterministic
sites and the kill schedules do not exhaust arbitrary machine failures.

Inspect native-control.log, native-go.log and native-rust.log alongside
paired-outputs.json. A zero exit from the guest alone is insufficient.
All 19 named tests and subtests must pass per guest. Each paired leg
must emit six file observations and twelve post-restart checks. The
parser rejects missing or duplicated observations. TestMain dispatch
is verified separately in capability-free, read-only containers.
