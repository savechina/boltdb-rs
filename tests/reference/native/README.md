# Linux fault comparisons

From the repository root on Apple Silicon, start the local container
runtime and load the pinned bbolt checkout. The native path requires
Xcode command-line tools, Go, Docker with a local rust:1.85-bookworm
image, a populated Cargo registry for the locked Linux dependencies,
network access to the signed Debian bookworm package repository and
room for three simultaneous 5 GiB guests.

```sh
source .env.local
BOLTDB_NATIVE_VM=1 python3 scripts/build-verification-report.py --pairs-only \
  --bbolt-dir "$BBOLT_ROOT" --output-dir target/verification-native
```

The build runs in temporary directories. The package helper runs only
inside a build container. The guest init file runs only as PID 1. Do
not run it on a host. The Virtualization.framework guests have a console,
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
