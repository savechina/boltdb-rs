//! Platform-specific limits (max mmap size, max alloc size).

#[cfg(any(
    target_arch = "x86_64",
    target_arch = "aarch64",
    target_arch = "powerpc64",
    target_arch = "loongarch64",
    target_arch = "riscv64",
    target_arch = "s390x"
))]
pub(crate) const MAX_MAP_SIZE: u64 = 0xFFFFFFFFFFFF; // 256TB

#[cfg(target_arch = "mips64")]
pub(crate) const MAX_MAP_SIZE: u64 = 0x8000000000; // 512GB

#[cfg(any(target_arch = "x86", target_arch = "arm", target_arch = "powerpc"))]
pub(crate) const MAX_MAP_SIZE: u64 = 0x7FFFFFFF; // 2GB

#[cfg(target_arch = "mips")]
pub(crate) const MAX_MAP_SIZE: u64 = 0x40000000; // 1GB

pub(crate) fn go_os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    }
}

pub(crate) fn go_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "386",
        "loongarch64" => "loong64",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::MAX_MAP_SIZE;

    const COVERED_ARCHES: [&str; 11] = [
        "x86_64",
        "aarch64",
        "powerpc64",
        "loongarch64",
        "riscv64",
        "s390x",
        "mips64",
        "x86",
        "arm",
        "powerpc",
        "mips",
    ];

    #[test]
    fn architecture_matrix_covers_the_current_target() {
        assert!(COVERED_ARCHES.contains(&std::env::consts::ARCH));
    }

    #[test]
    fn max_map_size_matches_the_bbolt_architecture_matrix() {
        let expected = if cfg!(target_arch = "mips64") {
            0x8000000000
        } else if cfg!(target_arch = "mips") {
            0x40000000
        } else if cfg!(any(
            target_arch = "x86",
            target_arch = "arm",
            target_arch = "powerpc"
        )) {
            0x7FFFFFFF
        } else if cfg!(any(
            target_arch = "x86_64",
            target_arch = "aarch64",
            target_arch = "powerpc64",
            target_arch = "loongarch64",
            target_arch = "riscv64",
            target_arch = "s390x"
        )) {
            0xFFFFFFFFFFFF
        } else {
            panic!("missing bbolt v1.4.0 MAX_MAP_SIZE for this target")
        };
        assert_eq!(MAX_MAP_SIZE, expected);
    }
}
