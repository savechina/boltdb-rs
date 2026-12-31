//! Independent oracle for attacker-sized allocations: every persisted fuzz
//! regression replays under a global allocator that refuses buffers above
//! 1 GiB, so a corrupt on-disk span must surface as `Error::Invalid` instead
//! of exhausting memory even in a build without AddressSanitizer.

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;

const MAX_SINGLE_ALLOCATION: usize = 1 << 30;

struct Bounded;

unsafe impl GlobalAlloc for Bounded {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        assert!(
            layout.size() <= MAX_SINGLE_ALLOCATION,
            "allocation of {} bytes exceeds the recovery bound",
            layout.size()
        );
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        assert!(
            new_size <= MAX_SINGLE_ALLOCATION,
            "reallocation to {new_size} bytes exceeds the recovery bound"
        );
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        assert!(
            layout.size() <= MAX_SINGLE_ALLOCATION,
            "zeroed allocation of {} bytes exceeds the recovery bound",
            layout.size()
        );
        unsafe { System.alloc_zeroed(layout) }
    }
}

#[global_allocator]
static BOUNDED: Bounded = Bounded;

/// Every file under `fuzz/regressions/<target>/`, discovered so new
/// regressions join this oracle automatically.
fn regressions() -> Vec<(String, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("regressions");
    let mut cases = Vec::new();
    for target in std::fs::read_dir(&root).expect("regression root") {
        let target = target.expect("regression target entry");
        if !target.path().is_dir() {
            continue;
        }
        for input in std::fs::read_dir(target.path()).expect("regression target directory") {
            let input = input.expect("regression input entry");
            if input.path().is_file() {
                cases.push((
                    target.file_name().to_string_lossy().into_owned(),
                    input.path(),
                ));
            }
        }
    }
    assert!(!cases.is_empty(), "no persisted fuzz regressions found");
    cases.sort();
    cases
}

#[test]
fn persisted_regressions_replay_without_attacker_sized_allocations() {
    for (target, path) in regressions() {
        let bytes = std::fs::read(&path).expect("read regression input");
        assert!(
            boltdb_fuzz::replay(&target, &bytes),
            "{target} {}",
            path.display()
        );
    }
}
