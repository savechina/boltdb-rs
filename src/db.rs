use parking_lot::{Condvar, Mutex};
use std::collections::HashSet;
use std::fmt::{self, Display, Formatter};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicU8;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use crate::Tx;
use crate::common::PgId;
use crate::common::bucket::InBucket;
use crate::common::meta::Meta;
use crate::common::page::{BUCKET_LEAF_FLAG, PAGE_ID_OFFSET, checked_page_offset, put_u64};
use crate::common::types::FLOCK_RETRY_INTERVAL;
use crate::common::types::default_page_size;
use crate::freelist::Freelist;
use crate::logger::{self, Level, Logger};
use crate::tx::TxStats;

// FreelistType is the type of the freelist backend
// FreelistType represents the type of freelist used by the database.

// Upstream bbolt roadmap proposes defaulting to the map backend and retiring
// the array backend. This crate keeps both variants and the `Array` default
// because FR-016/FR-028 and `api-contract.md` pin bbolt v1.4.0 parity.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
/// Selects the freelist backend. This corresponds to bbolt v1.4.0
/// `FreelistType` (`db.go`), where the array backend is simple but can degrade
/// sharply when large databases are fragmented, while the hashmap backend is
/// faster in most fragmented workloads without guaranteeing the smallest
/// available page id.
pub enum FreelistType {
    /// Array backend: a sorted page-id set that allocates contiguous runs and
    /// favors compact, predictable page reuse.
    Array,
    /// Hashmap backend: span indexes by size, start, and end; faster under
    /// fragmentation but does not guarantee the smallest available page id.
    HashMap,
}

/// Go-style open flags passed to [`OpenFileHook`].
pub mod open_flags {
    /// Read-only access flag (Go `O_RDONLY`).
    pub const O_RDONLY: i32 = 0;
    /// Read/write access flag (Go `O_RDWR`).
    pub const O_RDWR: i32 = 2;
    /// Create the file when absent (Go `O_CREAT` on supported hosts).
    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    pub const O_CREAT: i32 = 0x200;
    /// Create the file when absent (Go `O_CREAT` on supported hosts).
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    )))]
    pub const O_CREAT: i32 = 0o100;
}

/// Caller-supplied database file opener receiving the path, Go-style open
/// flags, and creation mode (FR-067e).
pub type OpenFileHook = Arc<dyn Fn(&Path, i32, u32) -> std::io::Result<File> + Send + Sync>;

/// An immutable mapping generation owned by a transaction.
///
/// `Arc` keeps old generations alive while writers install a newer generation;
/// the cached length prevents a reader from consulting a newer `datasz` value.
#[derive(Clone)]
pub(crate) struct MappingSnapshot {
    /// Shared read-only memory map for this generation; `Arc` lets cursors and
    /// transactions retain the mapping after a writer swaps the current one.
    mapping: Arc<memmap2::Mmap>,
    /// Keep the advisory lock alive while a closed reader still owns views.
    _lease: Arc<File>,
    /// Mapping length in bytes captured when this generation was created,
    /// bounding all slice reads regardless of later file growth.
    len: usize,
}

impl MappingSnapshot {
    fn new(mapping: memmap2::Mmap, lease: File) -> Self {
        let len = mapping.len();
        Self {
            mapping: Arc::new(mapping),
            _lease: Arc::new(lease),
            len,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    #[cfg(test)]
    fn mapping_weak(&self) -> std::sync::Weak<memmap2::Mmap> {
        Arc::downgrade(&self.mapping)
    }

    pub(crate) fn slice(&self, off: usize, end: usize) -> crate::Result<&[u8]> {
        if end > self.len {
            return Err(crate::Error::InvalidMapping);
        }
        self.mapping
            .get(off..end)
            .ok_or(crate::Error::InvalidMapping)
    }

    /// Borrow mapping bytes for the transaction that owns this snapshot.
    ///
    /// SAFETY(FR-045): every cursor receives a clone of the
    /// `Arc<MappingSnapshot>` before this branding call; that ownership keeps
    /// the mapping allocation alive for `'tx`. The source span was checked
    /// against `len`, the mapping is not unmapped while an owner exists, and
    /// bbolt COW plus the writer lock keeps an old generation's reachable pages
    /// immutable. The lifetime extension is the sole mapping/arena lifetime
    /// branding boundary.
    pub(crate) fn slice_tx<'tx>(&self, off: usize, end: usize) -> crate::Result<&'tx [u8]> {
        let bytes = self.slice(off, end)?;
        // SAFETY: see the documented ownership invariant above.
        Ok(unsafe { std::mem::transmute::<&[u8], &'tx [u8]>(bytes) })
    }
}

impl Display for FreelistType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            FreelistType::Array => write!(f, "array"),
            FreelistType::HashMap => write!(f, "hashmap"),
        }
    }
}

/// Shared database state behind [`DB`] clones: file/mapping ownership, meta
/// slots, writer serialization, transactions, freelist, batch aggregation, and
/// statistics. Mirrors bbolt v1.4.0 `DB` (`db.go`) state adapted to `Arc` and
/// Rust lock ownership. Lock order is writer lock, then tree/node locks, then
/// metadata, then freelist/data-size/file/statistics locks.
pub(crate) struct RawDB {
    /// Shared database statistics guarded by a mutex and updated as
    /// transactions close; kept first for 64-bit alignment.
    stats: Arc<Mutex<Stats>>,

    /// Atomic switch skipping fsync after commits; dangerous for normal use
    /// because acknowledged commits may be lost on system failure.
    no_sync: AtomicBool,

    /// Whether writable commits run the consistency check before publishing
    /// metadata and return `Error::CheckFailed` on any finding.
    pub(crate) strict_mode: AtomicBool,

    /// Skip persisting the freelist page when true; recovery must scan the
    /// file to rebuild free pages.
    pub(crate) no_freelist_sync: bool,

    /// Skip the truncate sync when growing the file; only safe on systems
    /// where omitting preallocation/truncate is acceptable.
    no_grow_sync: bool,

    /// Maximum number of calls coalesced into one batch; values `<= 0` disable
    /// batching. Mutable through the batch configuration methods.
    max_batch_size: AtomicIsize,

    /// Maximum delay before starting a pending batch, in wall-clock time;
    /// values `<= 0` effectively disable batching.
    max_batch_delay: Mutex<Duration>,

    /// Minimum file-size growth allocation in bytes, amortizing truncate and
    /// fsync work across new pages.
    alloc_size: AtomicUsize,

    /// Whether the database mapping is locked into physical memory via
    /// `mlock` (Unix only); prevents major page faults but pins reclaimed
    /// memory.
    mlock: bool,
    /// Host mapping flags retained across all growth generations.
    mmap_flags: i32,

    /// Database file path shared by clones; used by open/close/error
    /// reporting and file operations.
    path: Arc<PathBuf>,

    /// Shared OS file handle; the inner `Option` lets `close` release the file
    /// even while clones keep the shared `RawDB` alive.
    pub(crate) file: Option<Arc<Mutex<Option<File>>>>,

    /// Current committed mapping generation (FR-033). The read-write lock
    /// protects only snapshot cloning and replacement; each read transaction
    /// retains its own immutable snapshot.
    pub(crate) current_mapping: Arc<parking_lot::RwLock<Option<MappingSnapshot>>>,

    /// Published data-file size in bytes used as the upper bound for reads;
    /// advanced with `fetch_max` before new metadata becomes visible.
    datasz: AtomicUsize,

    /// Metadata slot 0 guarded by its own mutex; `None` only for default/test
    /// handles without an on-disk metadata slot.
    meta0: Option<Arc<Mutex<Meta>>>,

    /// Metadata slot 1 guarded by its own mutex; `None` only for default/test
    /// handles without an on-disk metadata slot.
    meta1: Option<Arc<Mutex<Meta>>>,

    /// Index (`0` or `1`) of the most recently published metadata slot.
    active_meta_slot: AtomicUsize,

    /// Database page size in bytes; page ids multiply by this value to form
    /// file offsets.
    page_size: usize,

    /// Atomic open/closed state checked before each database or transaction
    /// operation.
    opened: AtomicBool,

    /// Number of open transactions (readers and writer) used to detect an idle
    /// database during close and writer handoff.
    tx_active: Mutex<usize>,

    /// Condition variable notified whenever `tx_active` reaches zero.
    tx_idle: Condvar,

    /// Shared freelist state, installed at open (writable or preloaded
    /// read-only) or lazily by the consistency check (bbolt `loadFreelist`,
    /// T426); the inner mutex serializes freelist mutation and lock order
    /// places it after metadata locks.
    pub(crate) freelist: std::sync::OnceLock<Arc<Mutex<Freelist>>>,

    /// Freelist backend selected for this database; retained so the lazy
    /// check-time install constructs the configured backend.
    pub(crate) freelist_type: FreelistType,

    /// Mutex guarding the optional active batch and its flush/join state.
    batch_mu: Mutex<Option<Batch>>,

    /// Monotonic batch generation counter used to bound/identify batch work
    /// (FR-037 cap).
    next_batch_id: AtomicU64,

    /// Arc ownership lets a writable transaction hold a lifetime-free
    /// `ArcMutexGuard` while all callers share the same mutex.
    pub(crate) rwlock: Arc<parking_lot::Mutex<()>>,

    /// Dedicated reader-begin/writer-begin exclusion lock mirroring bbolt's
    /// `metalock`: readers hold it shared across snapshot, metadata read, and
    /// pin; writable begins hold it exclusive across pending-page release and
    /// transaction load. Lock order is `rwlock -> meta_lock -> current_mapping
    /// -> meta0/meta1 -> freelist`.
    pub(crate) meta_lock: parking_lot::RwLock<()>,

    /// Whether the database was opened read-only and must reject write
    /// transactions and mutations.
    pub(crate) read_only: bool,

    /// Per-database diagnostic sink; `None` routes engine diagnostics to the
    /// `log` facade at target `"boltdb"` (FR-067b).
    logger: Option<Arc<dyn Logger>>,

    /// Optional caller-supplied database file opener (FR-067e).
    open_file: Option<OpenFileHook>,

    /// Test-only evidence for durability-policy boundaries; production
    /// durability remains the OS `sync_all` call itself.
    #[cfg(test)]
    sync_calls: AtomicUsize,

    /// Test-only mapping-construction seam. A true failure returns before a
    /// DB handle is exposed and before commit metadata publication.
    #[cfg(test)]
    mapping_failure_injected: std::sync::atomic::AtomicBool,

    #[cfg(test)]
    io_failure: AtomicU8,

    /// Test-only path-scoped power-loss injection configured by the test
    /// `OpenFileHook` (FR-068d). Separate from the legacy env-gated child hooks.
    #[cfg(any(test, debug_assertions))]
    powerfail: Mutex<PowerFailState>,

    /// Test-only one-shot switch for strict-mode staged corruption.
    #[cfg(any(test, debug_assertions))]
    pub(crate) strict_corrupt_fired: AtomicBool,
}

impl Default for RawDB {
    fn default() -> Self {
        RawDB {
            stats: Arc::new(Mutex::new(Stats::new())),
            no_sync: AtomicBool::new(false),
            strict_mode: AtomicBool::new(false),
            no_freelist_sync: false,
            no_grow_sync: false,
            max_batch_size: AtomicIsize::new(0),
            max_batch_delay: Mutex::new(Duration::from_millis(0)),
            alloc_size: AtomicUsize::new(0),
            mlock: false,
            mmap_flags: 0,
            page_size: default_page_size(),
            rwlock: Arc::new(parking_lot::Mutex::new(())),
            meta_lock: parking_lot::RwLock::new(()),
            path: Arc::new(PathBuf::from("test.db")),
            file: None,
            current_mapping: Arc::new(parking_lot::RwLock::new(None)),
            datasz: AtomicUsize::new(2048),
            meta0: Some(Arc::new(Mutex::new(Meta::default()))),
            meta1: Some(Arc::new(Mutex::new(Meta::default()))),
            active_meta_slot: AtomicUsize::new(1),
            opened: AtomicBool::new(true),
            tx_active: Mutex::new(0),
            tx_idle: Condvar::new(),
            freelist: std::sync::OnceLock::new(),
            freelist_type: FreelistType::Array,
            batch_mu: Mutex::new(None),
            next_batch_id: AtomicU64::new(0),
            read_only: false,
            logger: None,
            open_file: None,
            #[cfg(test)]
            sync_calls: AtomicUsize::new(0),
            #[cfg(test)]
            mapping_failure_injected: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            io_failure: AtomicU8::new(0),
            #[cfg(any(test, debug_assertions))]
            powerfail: Mutex::new(PowerFailState::default()),
            #[cfg(any(test, debug_assertions))]
            strict_corrupt_fired: AtomicBool::new(false),
        }
    }
}

/// Explicit per-handle test schedule. Counts start at the first page write.
#[cfg(any(test, debug_assertions))]
#[derive(Debug, Clone, Copy)]
#[doc(hidden)]
pub enum PowerFailSchedule {
    /// Acknowledge subsequent writes without persisting them.
    Drop { after: usize },
    /// Persist only a prefix of the selected write and drop later writes.
    Short { after: usize, bytes: usize },
    /// Fail subsequent writes with ENOSPC.
    Error { after: usize },
}

#[cfg(any(test, debug_assertions))]
#[derive(Debug, Clone, Copy)]
enum PowerFailWrite {
    Drop,
    Short(usize),
    Error,
}

/// Debug/test-only power-loss schedule state consumed by the write boundary.
#[cfg(any(test, debug_assertions))]
#[derive(Debug, Default)]
struct PowerFailState {
    /// Explicit schedule scoped to this database handle.
    schedule: Option<PowerFailSchedule>,
    /// Number of write attempts observed by this schedule.
    writes: usize,
}

#[cfg(any(test, debug_assertions))]
impl PowerFailState {
    fn action(&mut self, len: usize) -> Option<PowerFailWrite> {
        let schedule = self.schedule?;
        let sequence = self.writes;
        self.writes = self.writes.saturating_add(1);
        match schedule {
            PowerFailSchedule::Drop { after } => {
                (sequence >= after).then_some(PowerFailWrite::Drop)
            }
            PowerFailSchedule::Short { after, bytes } => match sequence.cmp(&after) {
                std::cmp::Ordering::Less => None,
                std::cmp::Ordering::Equal => Some(PowerFailWrite::Short(bytes.min(len))),
                std::cmp::Ordering::Greater => Some(PowerFailWrite::Drop),
            },
            PowerFailSchedule::Error { after } => {
                (sequence >= after).then_some(PowerFailWrite::Error)
            }
        }
    }
}

/// bbolt `mmapSize`: round up to a power of two (32KB..1GB), then 1GB steps.
fn mmap_size(size: usize) -> usize {
    let step = crate::common::types::MAX_MMAP_STEP;
    let mut sz: usize = crate::common::types::MMAP_SIZE_FLOOR;
    while sz < size {
        if sz >= step {
            return size.div_ceil(step).saturating_mul(step);
        }
        sz *= 2;
    }
    sz
}

#[cfg(not(all(windows, target_pointer_width = "64")))]
fn lock_with_timeout(file: &File, timeout: Duration, shared: bool) -> crate::Result<()> {
    use fs4::fs_std::FileExt;
    if timeout.is_zero() {
        if shared {
            <File as FileExt>::lock_shared(file)?;
        } else {
            <File as FileExt>::lock_exclusive(file)?;
        }
        return Ok(());
    }
    let start = std::time::Instant::now();
    loop {
        let r = if shared {
            FileExt::try_lock_shared(file)
        } else {
            FileExt::try_lock_exclusive(file)
        };
        match r {
            Ok(true) => return Ok(()),
            Ok(false) => {
                if start.elapsed() >= timeout {
                    return Err(crate::Error::Timeout);
                }
                std::thread::sleep(FLOCK_RETRY_INTERVAL);
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// Discover the selected valid metadata and its page size. `requested` is only
/// the creation page size; an existing file is authoritative for its own layout.
fn discover_meta(
    file: &mut File,
    datasz: usize,
    requested: usize,
    logger: Option<&Arc<dyn Logger>>,
) -> crate::Result<crate::common::meta::RecoveredMeta> {
    use crate::common::meta::{
        META_PREFIX, decode_meta_slot, meta_error_rank, recover_meta, slots_fit,
    };
    use std::io::{Read, Seek, SeekFrom};

    if datasz < META_PREFIX {
        return Err(crate::Error::Invalid);
    }
    let mut lower = [0; META_PREFIX];
    let mut upper = [0; META_PREFIX];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut lower)?;
    // Only a validated primary may override the ascending fallback order.
    let first = Meta::from_page_body(&lower)?;
    let sizes = crate::common::types::PAGE_SIZE_SHIFTS
        .map(|shift| 1usize << shift)
        .chain([requested, default_page_size()]);
    let hint = first.page_size() as usize;
    let preferred = first.validate().is_ok() && sizes.clone().any(|size| size == hint);
    let mut specific_error = None;
    let mut both_errors = None;
    for page_size in preferred.then_some(hint).into_iter().chain(sizes) {
        if !slots_fit(datasz, page_size) {
            continue;
        }
        file.seek(SeekFrom::Start(page_size as u64))?;
        file.read_exact(&mut upper)?;
        match recover_meta(&lower, &upper, page_size) {
            Ok(pair) => return Ok(pair),
            Err(error)
                if specific_error
                    .as_ref()
                    .is_none_or(|current| meta_error_rank(&error) > meta_error_rank(current)) =>
            {
                let describe = |slot: &[u8]| {
                    decode_meta_slot(slot, page_size)
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_default()
                };
                both_errors = Some((describe(&lower), describe(&upper)));
                specific_error = Some(error);
            }
            Err(_) => {}
        }
    }
    if let Some((meta0, meta1)) = both_errors {
        crate::logger::log_with(
            logger,
            Level::Error,
            format_args!("both meta pages are invalid, meta0: {meta0}, meta1: {meta1}"),
        );
    }
    Err(specific_error.unwrap_or(crate::Error::Invalid))
}

fn mapping_options(len: usize, _flags: i32) -> memmap2::MmapOptions {
    let mut options = memmap2::MmapOptions::new();
    options.len(len);
    // MAP_POPULATE is the only raw Linux flag exposed by memmap2.
    #[cfg(target_os = "linux")]
    if _flags & crate::common::types::LINUX_MAP_POPULATE != 0 {
        options.populate();
    }
    options
}

impl RawDB {
    /// Enable the crate-private mapping-construction failure seam.
    #[cfg(test)]
    pub(crate) fn set_mapping_failure_for_test(&self, enabled: bool) {
        self.mapping_failure_injected
            .store(enabled, Ordering::Release);
    }

    #[cfg(test)]
    fn mapping_failure_injected(&self) -> bool {
        self.mapping_failure_injected.load(Ordering::Acquire)
    }

    fn test_mapping_failure(&self, phase: &str) -> bool {
        #[cfg(test)]
        if self.mapping_failure_injected() {
            return true;
        }
        #[cfg(any(test, debug_assertions))]
        if std::env::var("BOLTDB_TEST_MAPPING_FAILURE").as_deref() == Ok(phase) {
            return true;
        }
        let _ = phase;
        false
    }

    #[cfg(test)]
    pub(crate) fn set_io_failure_for_test(&self, phase: &str) {
        self.io_failure
            .store(Self::io_failure_code(phase), Ordering::Release);
    }

    #[cfg(test)]
    fn io_failure_code(phase: &str) -> u8 {
        match phase {
            "write" => 1,
            "fsync" => 2,
            "meta_write" => 3,
            "resize" => 4,
            "remap" => 5,
            "unmap" => 6,
            "enospc" => 7,
            _ => 0,
        }
    }

    fn test_io_failure(&self, phase: &str) -> bool {
        #[cfg(test)]
        if self.io_failure.load(Ordering::Acquire) == Self::io_failure_code(phase) {
            return true;
        }
        #[cfg(any(test, debug_assertions))]
        if std::env::var("BOLTDB_TEST_IO_FAILURE").as_deref() == Ok(phase) {
            return true;
        }
        let _ = phase;
        false
    }

    fn inject_io_failure(&self, phase: &str) -> crate::Result<()> {
        if self.test_io_failure(phase) {
            return Err(crate::Error::Io(std::io::Error::other(format!(
                "injected {phase} failure"
            ))));
        }
        Ok(())
    }

    fn test_mlock_failure(phase: &str) -> bool {
        let _ = phase;
        #[cfg(any(test, debug_assertions))]
        if std::env::var("BOLTDB_TEST_MLOCK_FAILURE").as_deref() == Ok(phase) {
            return true;
        }
        false
    }

    fn new(path: &Path, options: Options) -> crate::Result<RawDB> {
        use std::fs::OpenOptions;
        use std::io::{Seek, SeekFrom, Write};

        let page_size = if options.page_size == 0 {
            default_page_size()
        } else {
            options.page_size
        };
        let logger = options.logger.clone();
        let open_file = options.open_file.clone();
        if !page_size.is_power_of_two()
            || page_size < crate::common::meta::META_PREFIX
            || page_size > u32::MAX as usize
        {
            return Err(crate::Error::Invalid);
        }
        let existing_nonempty = path.metadata().is_ok_and(|meta| meta.len() > 0);
        if !existing_nonempty
            && options.initial_mmap_size != 0
            && options.initial_mmap_size % page_size as u64 != 0
        {
            return Err(crate::Error::Invalid);
        }
        let mut file = if let Some(hook) = open_file.as_ref() {
            let flags = if options.read_only {
                open_flags::O_RDONLY
            } else {
                open_flags::O_RDWR | open_flags::O_CREAT
            };
            match hook(path, flags, options.mode) {
                Ok(file) => file,
                Err(error) => {
                    crate::logger::log_with(
                        logger.as_ref(),
                        Level::Error,
                        format_args!(
                            "failed to open db file ({}): {}",
                            path.display(),
                            logger::go_error(&error)
                        ),
                    );
                    return Err(error.into());
                }
            }
        } else {
            let mut oo = OpenOptions::new();
            oo.read(true);
            if !options.read_only {
                oo.write(true).create(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    oo.mode(options.mode);
                }
            }
            match oo.open(path) {
                Ok(file) => file,
                Err(error) => {
                    crate::logger::log_with(
                        logger.as_ref(),
                        Level::Error,
                        format_args!(
                            "failed to open db file ({}): {}",
                            path.display(),
                            logger::go_error(&error)
                        ),
                    );
                    return Err(error.into());
                }
            }
        };
        if let Err(error) = lock_with_timeout(&file, options.timeout, options.read_only) {
            crate::logger::log_with(
                logger.as_ref(),
                Level::Error,
                format_args!(
                    "failed to lock db file ({}), readonly: {}, error: {}",
                    path.display(),
                    options.read_only,
                    logger::go_error(&error)
                ),
            );
            return Err(error);
        }

        // New file: write the initial 4-page image (two metas, freelist, root leaf).
        let file_len = match file.metadata() {
            Ok(metadata) => metadata.len(),
            Err(error) => {
                crate::logger::log_with(
                    logger.as_ref(),
                    Level::Error,
                    format_args!(
                        "failed to get db file's stats ({}): {error}",
                        path.display()
                    ),
                );
                return Err(error.into());
            }
        };
        if file_len == 0 {
            if options.read_only {
                return Err(crate::Error::Invalid);
            }
            let init_result = (|| -> crate::Result<()> {
                let buf = crate::common::meta::init_buffer(page_size)?;
                file.seek(SeekFrom::Start(0))?;
                if let Err(error) = file.write_all(&buf) {
                    crate::logger::log_with(
                        logger.as_ref(),
                        Level::Error,
                        format_args!("writeAt failed: {}", logger::go_error(&error)),
                    );
                    return Err(error.into());
                }
                if !options.no_sync {
                    #[cfg(any(test, debug_assertions))]
                    let injected_sync_failure =
                        std::env::var("BOLTDB_TEST_INIT_SYNC_FAILURE").as_deref() == Ok("1");
                    #[cfg(not(any(test, debug_assertions)))]
                    let injected_sync_failure = false;
                    let sync_result = if injected_sync_failure {
                        Err(std::io::Error::other("injected fdatasync failure"))
                    } else {
                        file.sync_all()
                    };
                    if let Err(error) = sync_result {
                        crate::logger::log_with(
                            logger.as_ref(),
                            Level::Error,
                            format_args!(
                                "[GOOS: {}, GOARCH: {}] fdatasync failed: {error}",
                                crate::os::go_os(),
                                crate::os::go_arch()
                            ),
                        );
                        return Err(error.into());
                    }
                }
                Ok(())
            })();
            if let Err(error) = init_result {
                crate::logger::log_with(
                    logger.as_ref(),
                    Level::Error,
                    format_args!("failed to initialize db file ({}): {error}", path.display()),
                );
                return Err(error);
            }
        }

        let datasz = match file.metadata() {
            Ok(metadata) => metadata.len() as usize,
            Err(error) => {
                crate::logger::log_with(
                    logger.as_ref(),
                    Level::Error,
                    format_args!(
                        "failed to get db file's stats ({}): {error}",
                        path.display()
                    ),
                );
                return Err(error.into());
            }
        };
        let crate::common::meta::RecoveredMeta {
            active: active_meta,
            lower: meta0,
            upper: meta1,
        } = match discover_meta(&mut file, datasz, page_size, logger.as_ref()) {
            Ok(value) => value,
            Err(error) => {
                crate::logger::log_with(
                    logger.as_ref(),
                    Level::Error,
                    format_args!(
                        "failed to get page size from db file ({}): {error}",
                        path.display()
                    ),
                );
                return Err(error);
            }
        };
        let page_size = active_meta.page_size() as usize;
        let active_meta_slot = if meta0
            .as_ref()
            .is_some_and(|meta| meta.txid() == active_meta.txid())
        {
            0
        } else {
            1
        };
        if options.initial_mmap_size != 0 && options.initial_mmap_size % page_size as u64 != 0 {
            return Err(crate::Error::Invalid);
        }

        // FR-002: the high-water mark must fit the real file before any record
        // is exposed. The selected valid meta owns that state (T118); this also
        // anchors the mmap bounds checks (T072).
        if (active_meta.pgid() as usize).saturating_mul(page_size) > datasz {
            return Err(crate::Error::Invalid);
        }
        // Honor initial_mmap_size by growing the file up front (bbolt Open).
        let mut datasz = datasz;
        let initial = options.initial_mmap_size as usize;
        if !options.read_only && initial > datasz {
            file.set_len(initial as u64)?;
            if !options.no_grow_sync && !options.no_sync {
                file.sync_all()?;
            }
            datasz = initial;
        }
        let map_len = datasz.max(if options.read_only { initial } else { 0 });
        let map_opts = mapping_options(map_len, options.mmap_flags);
        // bbolt runs its unmap hook before installing even the first mapping.
        // No previous mapping exists here. Exercise the same error exit while
        // the lock and file are still owned by local RAII guards.
        #[cfg(test)]
        if options.initial_unmap_failure {
            return Err(crate::Error::Io(std::io::Error::other(
                "injected initial unmap failure",
            )));
        }
        // SAFETY(FR-045): this is a regular writable-file mapping accepted by
        // bbolt. The database file is locked, writer commits are serialized,
        // and the mapped length is bounded by the checked file length. Access
        // is bounds-checked against committed length; COW keeps pages reachable
        // from an old metadata generation immutable. memmap2 0.9 deliberately
        // leaves this OS ownership contract to the caller.
        #[cfg(any(test, debug_assertions))]
        let injected = {
            #[cfg(test)]
            {
                options.mapping_failure
                    || std::env::var("BOLTDB_TEST_MAPPING_FAILURE").as_deref() == Ok("open")
            }
            #[cfg(not(test))]
            {
                std::env::var("BOLTDB_TEST_MAPPING_FAILURE").as_deref() == Ok("open")
            }
        };
        #[cfg(not(any(test, debug_assertions)))]
        let injected = false;
        if injected {
            let error = crate::Error::Io(std::io::Error::other(
                "injected mapping construction failure",
            ));
            crate::logger::log_with(
                logger.as_ref(),
                Level::Error,
                format_args!("failed to map db file ({}): {error}", path.display()),
            );
            return Err(error);
        }
        let mmap = match unsafe { map_opts.map(&file) } {
            Ok(mmap) => mmap,
            Err(error) => {
                crate::logger::log_with(
                    logger.as_ref(),
                    Level::Error,
                    format_args!(
                        "[GOOS: {}, GOARCH: {}] mmap failed, size: {}, error: {error}",
                        crate::os::go_os(),
                        crate::os::go_arch(),
                        map_len
                    ),
                );
                return Err(error.into());
            }
        };
        if options.mlock {
            #[cfg(any(test, debug_assertions))]
            if Self::test_mlock_failure("open") {
                let error = crate::Error::Io(std::io::Error::other("injected mlock failure"));
                crate::logger::log_with(
                    logger.as_ref(),
                    Level::Error,
                    format_args!(
                        "[GOOS: {}, GOARCH: {}] mlock failed, fileSize: {}, db.datasz: {}, error: {error}",
                        crate::os::go_os(),
                        crate::os::go_arch(),
                        datasz,
                        datasz
                    ),
                );
                return Err(error);
            }
            #[cfg(unix)]
            if let Err(error) = mmap.lock() {
                crate::logger::log_with(
                    logger.as_ref(),
                    Level::Error,
                    format_args!(
                        "[GOOS: {}, GOARCH: {}] mlock failed, fileSize: {}, db.datasz: {}, error: {error}",
                        crate::os::go_os(),
                        crate::os::go_arch(),
                        datasz,
                        datasz
                    ),
                );
                return Err(error.into());
            }
            #[cfg(not(unix))]
            return Err(crate::Error::UnsupportedPlatform);
        }

        // Freelist loading is decided in `DB::open_with` (preload / scan /
        // transition flush, bbolt Open semantics — T077). Read-only opens
        // without preload keep no freelist so `Tx::page` reports
        // `FreePagesNotLoaded`, matching the reference; `Tx::check` installs
        // one lazily (bbolt `loadFreelist`, T426).
        let freelist = std::sync::OnceLock::new();
        if !options.read_only || options.pre_load_freelist {
            let _ = freelist.set(Arc::new(Mutex::new(Freelist::new(options.freelist_type))));
        }

        #[cfg(any(test, debug_assertions))]
        let powerfail = Mutex::new(PowerFailState {
            schedule: options.write_fault,
            writes: 0,
        });
        let snapshot = MappingSnapshot::new(mmap, file.try_clone()?);
        Ok(RawDB {
            freelist,
            freelist_type: options.freelist_type,
            strict_mode: AtomicBool::new(false),
            path: Arc::new(path.to_path_buf()),
            file: Some(Arc::new(Mutex::new(Some(file)))),
            current_mapping: Arc::new(parking_lot::RwLock::new(Some(snapshot))),
            datasz: AtomicUsize::new(datasz),
            meta0: Some(Arc::new(Mutex::new(meta0.unwrap_or_default()))),
            meta1: Some(Arc::new(Mutex::new(meta1.unwrap_or_default()))),
            active_meta_slot: AtomicUsize::new(active_meta_slot),
            page_size,
            opened: AtomicBool::new(true),
            no_grow_sync: options.no_grow_sync,
            no_freelist_sync: options.no_freelist_sync,
            read_only: options.read_only,
            no_sync: AtomicBool::new(options.no_sync),
            mlock: options.mlock,
            mmap_flags: options.mmap_flags,
            max_batch_size: AtomicIsize::new(crate::common::types::DEFAULT_MAX_BATCH_SIZE as isize),
            max_batch_delay: Mutex::new(crate::common::types::DEFAULT_MAX_BATCH_DELAY),
            alloc_size: AtomicUsize::new(crate::common::types::DEFAULT_ALLOC_SIZE),
            logger: options.logger,
            open_file: options.open_file,
            #[cfg(any(test, debug_assertions))]
            powerfail,
            ..Default::default()
        })
    }

    /// Open the database path for the write-flag re-open path, honoring an
    /// installed [`OpenFileHook`] and Unix raw flags (FR-067d).
    pub(crate) fn open_file_for_read(&self, flag: i32) -> crate::Result<File> {
        let flags = open_flags::O_RDONLY | flag;
        if let Some(hook) = &self.open_file {
            return hook(self.path.as_path(), flags, 0).map_err(Into::into);
        }
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(flag);
        }
        Ok(options.open(self.path.as_path())?)
    }

    /// Return the installed logger or the shared internal discard sink.
    pub(crate) fn logger_arc(&self) -> Arc<dyn Logger> {
        self.logger
            .as_ref()
            .map_or_else(|| Arc::clone(logger::discard_logger()), Arc::clone)
    }

    /// Dispatch one engine diagnostic through the CD-14 policy.
    pub(crate) fn log(&self, level: Level, args: fmt::Arguments<'_>) {
        let logger = self
            .logger
            .as_ref()
            .unwrap_or_else(|| logger::discard_logger());
        logger::emit(logger, level, args);
    }

    /// Whether emitting `level` could produce output for the current channel.
    pub(crate) fn logging_enabled(&self, level: Level) -> bool {
        logger::log_enabled(self.logger.as_ref(), level)
    }

    /// Reconstruct the free page set by scanning reachability from the root
    /// (bbolt `freepages`, used when no freelist is synced — T077).
    pub(crate) fn scan_freepages(&self, meta: &Meta) -> crate::Result<Vec<PgId>> {
        let mut reachable: HashSet<PgId> = HashSet::new();
        let mut stack = vec![meta.root_bucket().root_page()];
        while let Some(pgid) = stack.pop() {
            if pgid < crate::common::types::FIRST_DATA_PGID || !reachable.insert(pgid) {
                continue;
            }
            let node = self.load_node(pgid)?;
            let ov = self.page_overflow(pgid)? as PgId;
            for i in 1..=ov {
                reachable.insert(pgid + i);
            }
            if node.is_leaf {
                for e in &node.inodes {
                    if e.flags() & BUCKET_LEAF_FLAG != 0 {
                        let hdr = InBucket::from_value(e.value())?;
                        stack.push(hdr.root_page());
                    }
                }
            } else {
                for e in &node.inodes {
                    stack.push(e.pgid());
                }
            }
        }
        let mut free: Vec<PgId> = (crate::common::types::FIRST_DATA_PGID..meta.pgid())
            .filter(|p| !reachable.contains(p))
            .collect();
        let fl_pgid = meta.freelist();
        if fl_pgid >= crate::common::types::FIRST_DATA_PGID
            && fl_pgid != crate::common::types::PGID_NO_FREELIST
        {
            let end = fl_pgid.saturating_add(self.page_overflow(fl_pgid).unwrap_or(0) as PgId);
            free.retain(|p| *p < fl_pgid || *p > end);
        }
        Ok(free)
    }

    pub(crate) fn page_size(&self) -> usize {
        self.page_size
    }

    /// Write bytes at a file offset (commit write path).
    pub(crate) fn write_bytes_at(&self, off: u64, data: &[u8]) -> crate::Result<()> {
        #[cfg(any(test, debug_assertions))]
        if let Some(action) = self.powerfail.lock().action(data.len()) {
            match action {
                PowerFailWrite::Drop => {
                    self.trace_io("dropped", off, data.len() as u64);
                    return Ok(());
                }
                PowerFailWrite::Short(bytes) => {
                    let prefix = data.get(..bytes).ok_or(crate::Error::Invalid)?;
                    return self.write_bytes_at_unchecked(off, prefix).inspect(|_| {
                        self.trace_io("short", off, bytes as u64);
                    });
                }
                PowerFailWrite::Error => {
                    let error = crate::Error::Io(std::io::Error::new(
                        std::io::ErrorKind::StorageFull,
                        "injected power-loss write failure",
                    ));
                    self.log(
                        Level::Error,
                        format_args!("writeAt failed, offset: {off}: {error}"),
                    );
                    return Err(error);
                }
            }
        }
        if self.test_io_failure("enospc") {
            let error = crate::Error::Io(std::io::Error::new(
                std::io::ErrorKind::StorageFull,
                "no space left on device",
            ));
            self.log(
                Level::Error,
                format_args!("writeAt failed, offset: {off}: {error}"),
            );
            return Err(error);
        }
        self.inject_io_failure("write")?;
        self.write_bytes_at_unchecked(off, data)
    }

    fn write_bytes_at_unchecked(&self, off: u64, data: &[u8]) -> crate::Result<()> {
        use std::io::{Seek, SeekFrom, Write};
        let file = self.file.as_ref().ok_or(crate::Error::DatabaseNotOpen)?;
        let mut f = file.lock();
        let f = f.as_mut().ok_or(crate::Error::DatabaseNotOpen)?;
        f.seek(SeekFrom::Start(off))?;
        f.write_all(data)?;
        #[cfg(any(test, debug_assertions))]
        self.trace_io("write", off, data.len() as u64);
        Ok(())
    }

    #[cfg(any(test, debug_assertions))]
    fn trace_io(&self, event: &str, offset: u64, length: u64) {
        use std::io::Write;
        let Ok(path) = std::env::var("BOLTDB_TEST_IO_TRACE") else {
            return;
        };
        if path.is_empty() {
            return;
        }
        if let Ok(mut trace) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(trace, "{event} {offset} {length}");
        }
    }

    /// fsync the data file.
    pub(crate) fn no_sync_enabled(&self) -> bool {
        self.no_sync.load(Ordering::Acquire)
    }

    pub(crate) fn sync_file(&self) -> crate::Result<()> {
        if let Err(error) = self.inject_io_failure("fsync") {
            self.log(
                Level::Error,
                format_args!(
                    "[GOOS: {}, GOARCH: {}] fdatasync failed: {error}",
                    crate::os::go_os(),
                    crate::os::go_arch()
                ),
            );
            return Err(error);
        }
        let file = self.file.as_ref().ok_or(crate::Error::DatabaseNotOpen)?;
        let f = file.lock();
        let f = f.as_ref().ok_or(crate::Error::DatabaseNotOpen)?;
        #[cfg(test)]
        self.sync_calls.fetch_add(1, Ordering::Relaxed);
        if let Err(error) = f.sync_all() {
            self.log(
                Level::Error,
                format_args!(
                    "[GOOS: {}, GOARCH: {}] fdatasync failed: {error}",
                    crate::os::go_os(),
                    crate::os::go_arch()
                ),
            );
            return Err(error.into());
        }
        #[cfg(any(test, debug_assertions))]
        self.trace_io("sync", 0, 0);
        Ok(())
    }

    /// Allocate `count` pages: reuse a free span, else extend the high-water mark.
    pub(crate) fn alloc_pgid(&self, meta: &mut Meta, count: usize) -> crate::Result<PgId> {
        #[cfg(any(test, debug_assertions))]
        if std::env::var("BOLTDB_TEST_ALLOC_FAILURE").as_deref() == Ok("1") {
            return Err(crate::Error::Invalid);
        }
        if let Some(fl) = self.freelist.get() {
            let pid = fl.lock().allocate(meta.txid(), count);
            if pid != 0 {
                return Ok(pid);
            }
        }
        let pid = meta.pgid();
        let next = pid
            .checked_add(count as PgId)
            .ok_or(crate::Error::Invalid)?;
        meta.set_pgid(next);
        Ok(pid)
    }

    /// Serialize and write a node to its page (T034 commit write path).
    pub(crate) fn write_node(&self, pgid: PgId, node: &crate::node::NodeData) -> crate::Result<()> {
        let ps = self.page_size;
        let count = node.page_count(ps);
        let mut owned = crate::common::page::OwnedPage::new(count * ps);
        node.write_to_buffer(owned.buf_mut(), pgid, (count - 1) as u32)?;
        self.write_bytes_at(checked_page_offset(pgid, ps)?, owned.buf())
    }

    /// Write a meta page to its slot and fsync it at the commit boundary
    /// unless the user explicitly selected bulk-load `no_sync`.
    pub(crate) fn write_meta(&self, m: &Meta) -> crate::Result<()> {
        self.inject_io_failure("meta_write")?;
        let ps = self.page_size;
        let mut owned = crate::common::page::OwnedPage::new(ps);
        let mut mm = *m;
        mm.write_to_buffer(owned.buf_mut(), !self.no_freelist_sync)?;
        let slot = 1 - self.active_meta_slot.load(Ordering::Acquire);
        put_u64(owned.buf_mut(), PAGE_ID_OFFSET, slot as u64)?;
        let cache = if slot == 0 { &self.meta0 } else { &self.meta1 };
        let previous = cache.as_ref().map(|c| *c.lock());

        if let Err(error) = self.write_bytes_at(checked_page_offset(slot as PgId, ps)?, owned.buf())
        {
            self.log(
                Level::Error,
                format_args!("writeAt failed, pgid: {slot}, pageSize: {ps}, error: {error}"),
            );
            self.restore_meta_slot(slot, previous.as_ref());
            return Err(error);
        }
        if !self.no_sync.load(Ordering::Acquire) {
            if let Err(error) = self.sync_file() {
                self.restore_meta_slot(slot, previous.as_ref());
                return Err(error);
            }
        }
        if let Some(c) = cache {
            *c.lock() = mm;
        }
        self.active_meta_slot.store(slot, Ordering::Release);
        Ok(())
    }

    fn restore_meta_slot(&self, slot: usize, previous: Option<&Meta>) {
        let Some(previous) = previous else {
            return;
        };
        let ps = self.page_size;
        let Some(off) = checked_page_offset(slot as PgId, ps).ok() else {
            return;
        };
        let mut owned = crate::common::page::OwnedPage::new(ps);
        if previous.validate().is_ok() {
            let mut old = *previous;
            if old
                .write_to_buffer(owned.buf_mut(), !self.no_freelist_sync)
                .is_ok()
                && put_u64(owned.buf_mut(), PAGE_ID_OFFSET, slot as u64).is_ok()
            {
                let _ = self.write_bytes_at_unchecked(off, owned.buf());
            }
        } else {
            let mut zeros = vec![0u8; ps];
            bytemuck::fill_zeroes(&mut zeros);
            let _ = self.write_bytes_at_unchecked(off, &zeros);
        }
    }

    /// Read the highest valid meta from the file (authoritative, post-commit).
    /// The database file path.
    pub(crate) fn path(&self) -> std::path::PathBuf {
        (*self.path).clone()
    }

    /// Read `len` bytes at `off` from `snapshot` (FR-033). There is no file
    /// fallback: an absent or too-small snapshot is an `InvalidMapping` error.
    pub(crate) fn read_range_from(
        &self,
        snapshot: Option<&MappingSnapshot>,
        off: u64,
        len: usize,
    ) -> crate::Result<Vec<u8>> {
        let off_usize = usize::try_from(off).map_err(|_| crate::Error::Invalid)?;
        let end = off_usize.checked_add(len).ok_or(crate::Error::Invalid)?;
        if end > self.datasz.load(Ordering::Acquire) {
            return Err(crate::Error::Invalid);
        }
        let snapshot = snapshot.ok_or(crate::Error::InvalidMapping)?;
        Ok(snapshot.slice(off_usize, end)?.to_vec())
    }

    /// Read from the database's current committed mapping generation.
    pub(crate) fn read_range(&self, off: u64, len: usize) -> crate::Result<Vec<u8>> {
        let snapshot = {
            let guard = self.current_mapping.read();
            guard.clone()
        };
        self.read_range_from(snapshot.as_ref(), off, len)
    }

    /// Read bytes directly from the database file (used by strict-mode checks
    /// between the data-page write and metadata publication). The span is
    /// bounded by the real file before any allocation, exactly like the
    /// mapping path: callers derive `len` from untrusted overflow fields, so
    /// a corrupt header must surface as `Invalid` instead of an
    /// attacker-sized buffer.
    pub(crate) fn read_file_range(&self, off: u64, len: usize) -> crate::Result<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        let file = self.file.as_ref().ok_or(crate::Error::DatabaseNotOpen)?;
        let mut f = file.lock();
        let f = f.as_mut().ok_or(crate::Error::DatabaseNotOpen)?;
        let start = usize::try_from(off).map_err(|_| crate::Error::Invalid)?;
        let end = start.checked_add(len).ok_or(crate::Error::Invalid)?;
        let file_len = usize::try_from(f.metadata()?.len()).map_err(|_| crate::Error::Invalid)?;
        if end > file_len {
            return Err(crate::Error::Invalid);
        }
        f.seek(SeekFrom::Start(off))?;
        let mut buffer = vec![0u8; len];
        f.read_exact(&mut buffer)?;
        Ok(buffer)
    }

    /// Decode a node from an explicit transaction-owned mapping generation.
    pub(crate) fn load_node_from(
        &self,
        snapshot: Option<&MappingSnapshot>,
        pgid: PgId,
    ) -> crate::Result<crate::node::NodeData> {
        let ps = self.page_size;
        let off = checked_page_offset(pgid, ps)?;
        let hdr = self.read_range_from(snapshot, off, ps)?;
        let overflow = crate::common::page::PageHeader::from_bytes(&hdr)?.overflow() as usize;
        let span = overflow
            .checked_add(1)
            .and_then(|pages| pages.checked_mul(ps))
            .ok_or(crate::Error::Invalid)?;
        let buf = self.read_range_from(snapshot, off, span)?;
        crate::node::NodeData::from_page_bytes(&buf, Some(pgid))
    }

    /// Decode a node from the database's current mapping generation.
    pub(crate) fn load_node(&self, pgid: PgId) -> crate::Result<crate::node::NodeData> {
        let snapshot = {
            let guard = self.current_mapping.read();
            guard.clone()
        };
        self.load_node_from(snapshot.as_ref(), pgid)
    }

    /// Build a new mapping without installing it or waiting for old readers.
    pub(crate) fn build_mapping(&self, need: usize) -> crate::Result<MappingSnapshot> {
        if self.test_mapping_failure("commit") || self.test_io_failure("remap") {
            let error = crate::Error::Io(std::io::Error::other(
                "injected mapping construction failure",
            ));
            self.log(
                Level::Error,
                format_args!("failed to map db file ({}): {error}", self.path.display()),
            );
            return Err(error);
        }
        self.inject_io_failure("resize")?;
        let alloc_size = self.alloc_size.load(Ordering::Relaxed);
        let file_len = match self.file.as_ref() {
            Some(file) => {
                let guard = file.lock();
                match guard.as_ref() {
                    Some(f) => match f.metadata() {
                        Ok(metadata) => metadata.len() as usize,
                        Err(error) => {
                            self.log(
                                Level::Error,
                                format_args!("getting file size failed: {error}"),
                            );
                            return Err(error.into());
                        }
                    },
                    None => need,
                }
            }
            None => need,
        };
        // bbolt rounds small files to the mapping boundary. Larger files
        // grow by one allocation chunk, without rounding that chunk again.
        let mapped = mmap_size(need);
        let new_len = if mapped <= alloc_size {
            mapped
        } else {
            need.saturating_add(alloc_size)
        }
        .max(file_len);
        #[cfg(any(test, debug_assertions))]
        let injected_map_size_failure =
            std::env::var("BOLTDB_TEST_MAP_SIZE_FAILURE").as_deref() == Ok("commit");
        #[cfg(not(any(test, debug_assertions)))]
        let injected_map_size_failure = false;
        if injected_map_size_failure || new_len > crate::os::MAX_MAP_SIZE as usize {
            let error = crate::Error::Io(std::io::Error::new(
                std::io::ErrorKind::OutOfMemory,
                "required mapping exceeds platform maximum",
            ));
            self.log(
                Level::Error,
                format_args!("getting map size failed: {error}"),
            );
            return Err(error);
        }
        let file = self.file.as_ref().ok_or(crate::Error::DatabaseNotOpen)?;
        let grew = {
            let mut f = file.lock();
            let f = f.as_mut().ok_or(crate::Error::DatabaseNotOpen)?;
            let current_len = match f.metadata() {
                Ok(metadata) => metadata.len() as usize,
                Err(error) => {
                    self.log(
                        Level::Error,
                        format_args!("getting file size failed: {error}"),
                    );
                    return Err(error.into());
                }
            };
            if current_len < new_len {
                if let Err(error) = f.set_len(new_len as u64) {
                    self.log(
                        Level::Error,
                        format_args!(
                            "[GOOS: {}, GOARCH: {}] truncating file failed, size: {new_len}, db.datasz: {}, error: {error}",
                            crate::os::go_os(),
                            crate::os::go_arch(),
                            self.datasz.load(Ordering::Acquire)
                        ),
                    );
                    return Err(error.into());
                }
                true
            } else {
                false
            }
        };
        if grew && !self.no_grow_sync && !self.no_sync.load(Ordering::Acquire) {
            if let Err(error) = self.sync_file() {
                self.log(
                    Level::Error,
                    format_args!(
                        "[GOOS: {}, GOARCH: {}] syncing file failed, db.datasz: {}, error: {error}",
                        crate::os::go_os(),
                        crate::os::go_arch(),
                        self.datasz.load(Ordering::Acquire)
                    ),
                );
                return Err(error);
            }
        }
        let mut f = file.lock();
        let f = f.as_mut().ok_or(crate::Error::DatabaseNotOpen)?;
        // SAFETY(FR-045): the writer lock and cross-process file lock exclude
        // database writers during construction, the file descriptor was checked
        // to be at least `new_len`, and mapping access remains bounded. COW and
        // metadata publication keep old snapshots' reachable pages immutable.
        // memmap2 0.9 deliberately exposes this OS ownership contract to the
        // caller.
        let mapping = match unsafe { mapping_options(new_len, self.mmap_flags).map(&*f) } {
            Ok(mapping) => mapping,
            Err(error) => {
                self.log(
                    Level::Error,
                    format_args!(
                        "[GOOS: {}, GOARCH: {}] mmap failed, size: {new_len}, error: {error}",
                        crate::os::go_os(),
                        crate::os::go_arch()
                    ),
                );
                return Err(error.into());
            }
        };
        if self.mlock {
            if Self::test_mlock_failure("remap") {
                let error = crate::Error::Io(std::io::Error::other("injected mlock failure"));
                self.log(
                    Level::Error,
                    format_args!(
                        "[GOOS: {}, GOARCH: {}] mlock failed, fileSize: {}, db.datasz: {}, error: {error}",
                        crate::os::go_os(),
                        crate::os::go_arch(),
                        file_len,
                        self.datasz.load(Ordering::Acquire)
                    ),
                );
                return Err(error);
            }
            #[cfg(unix)]
            if let Err(error) = mapping.lock() {
                self.log(
                    Level::Error,
                    format_args!(
                        "[GOOS: {}, GOARCH: {}] mlock failed, fileSize: {}, db.datasz: {}, error: {error}",
                        crate::os::go_os(),
                        crate::os::go_arch(),
                        file_len,
                        self.datasz.load(Ordering::Acquire)
                    ),
                );
                return Err(error.into());
            }
        }
        Ok(MappingSnapshot::new(mapping, f.try_clone()?))
    }

    /// Publish metadata and a replacement mapping as one coherent boundary.
    ///
    /// The mapping write lock blocks only a new transaction begin while the
    /// already-created mapping is installed; existing snapshots are unaffected.
    pub(crate) fn publish_meta_with_mapping(
        &self,
        snapshot: Option<MappingSnapshot>,
        meta: &Meta,
    ) -> crate::Result<()> {
        let mut guard = self.current_mapping.write();
        self.write_meta(meta)?;
        let datasz = usize::try_from(checked_page_offset(meta.pgid(), self.page_size)?)
            .map_err(|_| crate::Error::Invalid)?;
        self.publish_datasz(datasz);
        if let Some(snapshot) = snapshot {
            *guard = Some(snapshot);
        }
        Ok(())
    }

    /// Begin a coherent mapping/meta generation, mirroring bbolt's
    /// `mmaplock.RLock` + `meta()` critical section in `beginTx`.
    pub(crate) fn begin_mapping_meta(&self) -> crate::Result<(MappingSnapshot, Meta)> {
        let guard = self.current_mapping.read();
        let snapshot = guard.as_ref().ok_or_else(|| self.begin_snapshot_error())?;
        let meta = self.meta()?;
        Ok((snapshot.clone(), meta))
    }

    fn begin_snapshot_error(&self) -> crate::Error {
        if self.opened.load(Ordering::Acquire) {
            crate::Error::InvalidMapping
        } else {
            crate::Error::DatabaseNotOpen
        }
    }

    pub(crate) fn begin_read(
        &self,
    ) -> crate::Result<(MappingSnapshot, Meta, Option<crate::common::TxId>)> {
        // Keep the meta/read-pin critical section mutually exclusive with
        // writer begin's pending-page release (bbolt `metalock`).
        #[cfg(test)]
        let waiting = std::time::Instant::now();
        let _meta_guard = self.meta_lock.read();
        #[cfg(test)]
        let _held = crate::testing::timing::Held::acquired(waiting);
        let guard = self.current_mapping.read();
        let snapshot = guard.as_ref().ok_or_else(|| self.begin_snapshot_error())?;
        let meta = self.meta()?;
        #[cfg(test)]
        crate::testing::before_reader_pin();
        let tid = meta.txid();
        if let Some(fl) = self.freelist.get() {
            fl.lock().add_readonly_txid(tid);
        }
        Ok((snapshot.clone(), meta, Some(tid)))
    }

    pub(crate) fn end_read(&self, tid: crate::common::TxId) {
        let _guard = self.current_mapping.read();
        if let Some(fl) = self.freelist.get() {
            fl.lock().remove_readonly_txid(tid);
        }
    }

    /// On-disk overflow count of a page header (authoritative span, T071).
    pub(crate) fn page_overflow(&self, pgid: PgId) -> crate::Result<u32> {
        let ps = self.page_size;
        let hdr = self.read_range(checked_page_offset(pgid, ps)?, ps)?;
        Ok(crate::common::page::PageHeader::from_bytes(&hdr)?.overflow())
    }

    /// Account a newly opened read transaction; writable transactions do not
    /// contribute to the bbolt-compatible `tx_n`/`open_tx_n` gauges.
    pub(crate) fn check_open(&self) -> crate::Result<()> {
        if self.opened.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(crate::Error::DatabaseNotOpen)
        }
    }

    pub(crate) fn tx_opened(&self, writable: bool) -> crate::Result<()> {
        let mut active = self.tx_active.lock();
        if !self.opened.load(Ordering::Acquire) {
            return Err(crate::Error::DatabaseNotOpen);
        }
        *active += 1;
        drop(active);
        let mut s = self.stats.lock();
        if !writable {
            s.tx_n += 1;
            s.open_tx_n += 1;
        }
        Ok(())
    }

    /// Account a closed transaction.
    pub(crate) fn tx_closed(&self, writable: bool) {
        let mut active = self.tx_active.lock();
        *active = active.saturating_sub(1);
        let idle = *active == 0;
        drop(active);
        if idle {
            self.tx_idle.notify_all();
        }
        let mut s = self.stats.lock();
        if !writable {
            s.open_tx_n -= 1;
        }
    }

    /// Merge a closed transaction's stats into the database totals.
    pub(crate) fn merge_tx_stats(&self, snap: &TxStats) {
        self.stats.lock().tx_stats.add(snap);
    }

    /// Publish the committed file size before the new meta so readers that see
    /// the new meta also see a covering data size (T072 ordering).
    pub(crate) fn publish_datasz(&self, need: usize) {
        self.datasz.fetch_max(need, Ordering::AcqRel);
    }

    pub(crate) fn meta(&self) -> crate::Result<Meta> {
        let lower = self.meta0().ok().filter(|meta| meta.validate().is_ok());
        let upper = self.meta1().ok().filter(|meta| meta.validate().is_ok());
        crate::common::meta::select_highest_valid_slot(lower, upper, crate::Error::Invalid)
    }

    fn meta0(&self) -> crate::Result<Meta> {
        self.meta0
            .as_ref()
            .map(|meta| *meta.lock())
            .ok_or(crate::Error::Invalid)
    }

    fn meta1(&self) -> crate::Result<Meta> {
        self.meta1
            .as_ref()
            .map(|meta| *meta.lock())
            .ok_or(crate::Error::Invalid)
    }
}

/// Database mapping metadata returned by [`DB::info`]: the selected page size
/// and the current mapping length in bytes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Info {
    /// Database page size in bytes.
    pub page_size: usize,
    /// Current mapping length in bytes (CD-11 adaptation of the Go mmap base
    /// address; zero when the database is closed).
    pub mapped_bytes: usize,
}

// DB represents a collection of buckets persisted to a file on disk.
// All data access is performed through transactions which can be obtained through the DB.
// All the functions on DB will return a ErrDatabaseNotOpen if accessed before Open() is called.
/// A cloneable handle to an opened Bolt database: a collection of buckets
/// persisted to a file on disk. All data access is performed through
/// transactions obtained from this handle; operations return
/// [`crate::Error::DatabaseNotOpen`] before opening or after closing.
///
/// Clones share the same file, mapping, locks, and statistics. After
/// [`DB::close`], every clone returns [`crate::Error::DatabaseNotOpen`]. The
/// transaction/lifecycle contract corresponds to bbolt v1.4.0 `DB` (`db.go`).
#[derive(Clone)]
pub struct DB(
    /// Shared database state; clones use the same file, mapping, locks, and
    /// statistics and observe close through this shared state.
    pub(crate) Arc<RawDB>,
);

impl Display for DB {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "DB<{:?}>", self.0.path.as_path())
    }
}

impl fmt::Debug for DB {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(self, f)
    }
}

impl DB {
    fn ensure_open(&self) -> crate::Result<()> {
        self.0.check_open()
    }

    /// A snapshot of database statistics.
    pub fn stats(&self) -> Stats {
        let mut s = self.0.stats.lock().clone();
        if let Some(fl) = self.0.freelist.get() {
            let fl = fl.lock();
            let free = fl.free_count();
            let pending = fl.pending_count();
            s.free_page_n = free as i64;
            s.pending_page_n = pending as i64;
            s.freelist_inuse = if free == 0 && pending == 0 {
                0
            } else {
                fl.estimated_write_page_size() as i64
            };
        }
        s.free_alloc = (s.free_page_n + s.pending_page_n) * self.0.page_size as i64;
        s
    }

    /// Return the selected page size and current mapping length in bytes.
    pub fn info(&self) -> Info {
        let mapped_bytes = self
            .0
            .current_mapping
            .read()
            .as_ref()
            .map(MappingSnapshot::len)
            .unwrap_or(0);
        Info {
            page_size: self.0.page_size,
            mapped_bytes,
        }
    }

    /// Return the installed diagnostic logger, or the internal discard logger
    /// when no per-database logger was installed (FR-067a/FR-067b).
    pub fn logger(&self) -> Arc<dyn Logger> {
        self.0.logger_arc()
    }

    /// Begin a manual read-only transaction.
    pub fn begin(&self) -> crate::Result<Tx<'_>> {
        self.ensure_open()?;
        crate::tx::begin(self.0.clone())
    }

    /// Begin a manual writable transaction (serialized writer).
    pub fn begin_writable(&self) -> crate::Result<Tx<'_>> {
        self.ensure_open()?;
        crate::tx::begin_writable(self.0.clone())
    }

    /// Managed read-only transaction (api-contract §3).
    pub fn view<F>(&self, f: F) -> crate::Result<()>
    where
        F: FnOnce(&Tx<'_>) -> crate::Result<()>,
    {
        self.ensure_open()?;
        crate::tx::view(self.0.clone(), f)
    }

    /// Managed read-write transaction (api-contract §3): commit on Ok, rollback on Err.
    pub fn update<F>(&self, f: F) -> crate::Result<()>
    where
        F: FnOnce(&Tx<'_>) -> crate::Result<()>,
    {
        self.ensure_open()?;
        crate::tx::update(self.0.clone(), f)
    }

    /// Coalesce concurrent callers into a single transaction (FR-037). The
    /// callback may run more than once and must be idempotent; a failing callback
    /// is retried alone on its submitting thread while the remaining group
    /// commits atomically. A panic during the grouped attempt also triggers
    /// a solo retry. A panic during that retry unwinds on the submitting thread.
    ///
    /// ```
    /// use boltdb::{DB, Options};
    /// use std::sync::Arc;
    ///
    /// let dir = tempfile::tempdir().unwrap();
    /// let db = Arc::new(DB::open_with(dir.path().join("batch.db"), Options::default()).unwrap());
    /// db.update(|tx| {
    ///     tx.create_bucket(b"b")?;
    ///     Ok(())
    /// }).unwrap();
    /// db.batch(|tx| {
    ///     tx.bucket(b"b").unwrap().put(b"k", b"v")?;
    ///     Ok(())
    /// }).unwrap();
    /// db.view(|tx| {
    ///     assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
    ///     Ok(())
    /// }).unwrap();
    /// ```
    pub fn batch<F>(&self, mut f: F) -> crate::Result<()>
    where
        F: FnMut(&Tx<'_>) -> crate::Result<()> + Send + Sync + Clone + 'static,
    {
        self.ensure_open()?;
        let max_size = self.max_batch_size();
        if max_size == 0 {
            // Batching disabled: each caller runs alone (bbolt semantics).
            return self.update(move |tx| f(tx));
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        let call: BatchCall = Box::new(move |tx| f(tx));
        // Join the open batch, or start a new one when it is full. bbolt
        // starts a timer for a new batch and wakes it immediately once the
        // size cap is reached, so a full batch must never wait for the delay.
        let (id, started_batch, ready) = {
            let mut g = self.0.batch_mu.lock();
            let start_new = g.is_none();
            if start_new {
                let id = self.0.next_batch_id.fetch_add(1, Ordering::Relaxed);
                *g = Some(Batch {
                    id,
                    capacity: max_size,
                    calls: Vec::new(),
                });
            }
            let batch = g.as_mut().ok_or(crate::Error::Invalid)?;
            batch.calls.push((call, sender));
            // Take the full group before unlocking. A racing caller may
            // start another group immediately without dropping these senders.
            let id = batch.id;
            let ready = if batch.calls.len() >= batch.capacity {
                g.take()
            } else {
                None
            };
            (id, start_new, ready)
        };

        if let Some(batch) = ready {
            self.run_batch(batch.calls);
        } else if started_batch {
            let delay = *self.0.max_batch_delay.lock();
            if delay.is_zero() {
                self.trigger_batch(id);
            } else {
                match receiver.recv_timeout(delay) {
                    Ok(result) => return self.finish_batch(result),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        self.trigger_batch(id);
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                        return Err(crate::Error::Invalid);
                    }
                }
            }
        }
        self.finish_batch(receiver.recv().map_err(|_| crate::Error::Invalid)?)
    }

    /// Only the submitter runs a solo retry, including any resulting unwind.
    fn finish_batch(&self, reply: BatchReply) -> crate::Result<()> {
        match reply {
            BatchReply::Done(result) => result,
            BatchReply::Retry(mut call) => self.update(|tx| call(tx)),
        }
    }

    /// Take and run the batch with `id` once. A concurrent trigger for the
    /// same batch is a no-op, so every caller is notified exactly once.
    fn trigger_batch(&self, id: u64) {
        let batch = {
            let mut g = self.0.batch_mu.lock();
            if g.as_ref().is_some_and(|batch| batch.id == id) {
                g.take()
            } else {
                None
            }
        };
        if let Some(batch) = batch {
            self.run_batch(batch.calls);
        }
    }

    fn run_batch(&self, mut calls: Vec<BatchSubmission>) {
        while !calls.is_empty() {
            let mut failed = None;
            let result = self.update(|tx| {
                for (index, (call, _)) in calls.iter_mut().enumerate() {
                    // Like bbolt safelyCall, isolate only callback failures. Returning
                    // an error rolls back this attempt before anyone retries.
                    let attempt =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(tx)));
                    if !matches!(attempt, Ok(Ok(()))) {
                        failed = Some(index);
                        return Err(crate::Error::Invalid);
                    }
                }
                Ok(())
            });
            if let Some(index) = failed {
                let (call, sender) = calls.swap_remove(index);
                let _ = sender.send(BatchReply::Retry(call));
                continue;
            }
            for (_, sender) in calls {
                let reply = result.as_ref().map(|_| ()).map_err(crate::Error::duplicate);
                let _ = sender.send(BatchReply::Done(reply));
            }
            break;
        }
    }
}

impl DB {
    /// Open creates and opens a database at the given path.
    /// If the file does not exist then it will be created automatically.
    pub fn open<T: AsRef<Path>>(path: T) -> crate::Result<Self> {
        DB::open_with(path, Options::default())
    }

    /// Open a database at `path` with `options`; creates the file if absent.
    ///
    /// ```
    /// use boltdb::{DB, Options};
    /// let dir = tempfile::tempdir().unwrap();
    /// let db = DB::open_with(dir.path().join("x.db"), Options::default()).unwrap();
    /// assert!(db.is_open());
    /// ```
    pub fn open_with<T: AsRef<Path>>(path: T, options: Options) -> crate::Result<Self> {
        let path = path.as_ref();
        let logger = options.logger.clone();
        if crate::logger::log_enabled(logger.as_ref(), Level::Info) {
            crate::logger::log_with(
                logger.as_ref(),
                Level::Info,
                format_args!(
                    "Opening db file ({}) with mode {} and with options: {}",
                    path.display(),
                    file_mode_string(options.mode),
                    options_go_string(&options)
                ),
            );
        }
        let result = (|| -> crate::Result<Self> {
            let read_only = options.read_only;
            let preload = options.pre_load_freelist;
            let no_fl_sync = options.no_freelist_sync;
            let db = DB(Arc::new(RawDB::new(path, options)?));
            db.init_freelist(read_only, preload)?;
            // Flush the freelist when transitioning from no-sync to sync so a
            // NoFreelistSync-unaware reader can open the file later (bbolt Open).
            if !read_only
                && !no_fl_sync
                && db.0.meta()?.freelist() == crate::common::types::PGID_NO_FREELIST
            {
                if let Err(error) = db.update(|_| Ok(())) {
                    crate::logger::log_with(
                        logger.as_ref(),
                        Level::Error,
                        format_args!(
                            "starting readwrite transaction failed: {}",
                            logger::go_error(&error)
                        ),
                    );
                    return Err(error);
                }
            }
            Ok(db)
        })();
        match &result {
            Ok(_) => {
                if crate::logger::log_enabled(logger.as_ref(), Level::Info) {
                    crate::logger::log_with(
                        logger.as_ref(),
                        Level::Info,
                        format_args!("Opening bbolt db ({}) successfully", path.display()),
                    );
                }
            }
            Err(error) => {
                if crate::logger::log_enabled(logger.as_ref(), Level::Error) {
                    crate::logger::log_with(
                        logger.as_ref(),
                        Level::Error,
                        format_args!(
                            "Opening bbolt db ({}) failed: {}",
                            path.display(),
                            logger::go_error(error)
                        ),
                    );
                }
            }
        }
        result
    }

    /// Freelist initialization (bbolt Open/loadFreelist, T077): writable mode
    /// always preloads; read-only preloads only with `pre_load_freelist`. A
    /// synced freelist page is read (full overflow span); otherwise the free
    /// set is reconstructed by scanning reachability.
    fn init_freelist(&self, read_only: bool, preload: bool) -> crate::Result<()> {
        if read_only && !preload {
            return Ok(());
        }
        let m = self.0.meta()?;
        let fl_pgid = m.freelist();
        let ps = self.0.page_size;
        let Some(freelist) = self.0.freelist.get() else {
            return Err(crate::Error::Invalid);
        };
        let mut fl = freelist.lock();
        if fl_pgid >= crate::common::types::FIRST_DATA_PGID
            && fl_pgid != crate::common::types::PGID_NO_FREELIST
        {
            let off = checked_page_offset(fl_pgid, ps)?;
            let hdr = self.0.read_range(off, ps)?;
            let overflow = crate::common::page::PageHeader::from_bytes(&hdr)?.overflow() as usize;
            let span = overflow
                .checked_add(1)
                .and_then(|pages| pages.checked_mul(ps))
                .ok_or(crate::Error::Invalid)?;
            let buf = self.0.read_range(off, span)?;
            if let Ok(ids) = crate::common::page::decode_freelist_page(&buf, fl_pgid) {
                fl.read_ids(ids);
                return Ok(());
            }
        }
        let ids = self.0.scan_freepages(&m)?;
        fl.init(ids);
        Ok(())
    }

    /// The filesystem path of this database.
    pub fn path(&self) -> &Path {
        &self.0.path
    }

    /// Whether the database was opened read-only.
    pub fn is_read_only(&self) -> bool {
        self.0.read_only
    }

    /// Whether the database is open.
    pub fn is_open(&self) -> bool {
        self.0.opened.load(Ordering::Acquire)
    }

    /// Sync the data file to disk.
    pub fn sync(&self) -> crate::Result<()> {
        if !self.is_open() {
            return Err(crate::Error::DatabaseNotOpen);
        }
        let db = &self.0;
        if db.logging_enabled(Level::Debug) {
            db.log(
                Level::Debug,
                format_args!("Syncing bbolt db (%s){}", db.path.display()),
            );
        }
        let result = db.sync_file();
        match &result {
            Ok(()) => {
                if db.logging_enabled(Level::Debug) {
                    db.log(
                        Level::Debug,
                        format_args!("Syncing bbolt db ({}) successfully", db.path.display()),
                    );
                }
            }
            Err(error) => {
                if db.logging_enabled(Level::Error) {
                    db.log(
                        Level::Error,
                        format_args!(
                            "[GOOS: {}, GOARCH: {}] syncing bbolt db ({}) failed: {error}",
                            crate::os::go_os(),
                            crate::os::go_arch(),
                            db.path.display()
                        ),
                    );
                }
            }
        }
        result
    }

    /// Close the database (syncs, drops its own mapping and file lease, and
    /// marks closed). Clones share the closed state and closing is idempotent.
    /// Outstanding borrowed views keep the file locked until their handles drop.
    pub fn close(self) -> crate::Result<()> {
        if !self.0.opened.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        {
            let mut active = self.0.tx_active.lock();
            while *active > 0 {
                self.0.tx_idle.wait(&mut active);
            }
        }
        // A read-only handle cannot be flushed on every platform (Windows
        // rejects fsync on a handle opened without write access), and no
        // dirty state exists for it to persist.
        let result = if self.0.read_only {
            Ok(())
        } else {
            self.0.sync_file()
        };

        let file_size = self
            .0
            .current_mapping
            .read()
            .as_ref()
            .map(MappingSnapshot::len)
            .unwrap_or_else(|| self.0.datasz.load(Ordering::Acquire));
        let unmap_result = self.0.inject_io_failure("unmap");
        if let Err(error) = &unmap_result {
            self.0.log(
                Level::Error,
                format_args!(
                    "[GOOS: {}, GOARCH: {}] munlock failed, fileSize: {}, db.datasz: {}, error: {error}",
                    crate::os::go_os(),
                    crate::os::go_arch(),
                    file_size,
                    self.0.datasz.load(Ordering::Acquire)
                ),
            );
        }
        // Explicitly release OS resources while the database is transitioning
        // to closed. Dropping the mapping unlocks locked memory; dropping the
        // last file handle releases the advisory lock. Keeping the clone alive
        // must not keep either resource alive.
        {
            let mut mapping = self.0.current_mapping.write();
            *mapping = None;
            self.0.datasz.store(0, Ordering::Release);
        }
        if let Some(file) = self.0.file.as_ref() {
            // Explicit unlock would also unlock outstanding snapshot leases.
            drop(file.lock().take());
        }

        result.and(unmap_result)
    }

    /// Whether commits skip the final `fsync`.
    pub fn no_sync(&self) -> bool {
        self.0.no_sync.load(Ordering::Acquire)
    }
    /// Enable or disable `no_sync` for future commits.
    pub fn set_no_sync(&self, enabled: bool) {
        self.0.no_sync.store(enabled, Ordering::Release);
    }
    /// Whether writable commits run the consistency check before publishing
    /// metadata (strict mode).
    pub fn strict_mode(&self) -> bool {
        self.0.strict_mode.load(Ordering::Acquire)
    }
    /// Enable or disable strict mode for future writable commits. A failed
    /// check returns [`crate::Error::CheckFailed`] and preserves the prior
    /// committed state; read-only databases are unaffected.
    pub fn set_strict_mode(&self, enabled: bool) {
        self.0.strict_mode.store(enabled, Ordering::Release);
    }
    /// Maximum number of callbacks coalesced into one batch commit.
    pub fn max_batch_size(&self) -> usize {
        self.0.max_batch_size.load(Ordering::Acquire).max(0) as usize
    }
    /// Set the maximum batch size for future [`DB::batch`] calls.
    pub fn set_max_batch_size(&self, v: usize) -> crate::Result<()> {
        self.0.max_batch_size.store(v as isize, Ordering::Release);
        Ok(())
    }
    /// Maximum delay before a pending batch is committed.
    pub fn max_batch_delay(&self) -> Duration {
        *self.0.max_batch_delay.lock()
    }
    /// Set the batch delay for future [`DB::batch`] calls.
    pub fn set_max_batch_delay(&self, v: Duration) -> crate::Result<()> {
        *self.0.max_batch_delay.lock() = v;
        Ok(())
    }
    /// Current file-growth allocation granularity in bytes.
    pub fn alloc_size(&self) -> u64 {
        self.0.alloc_size.load(Ordering::Acquire) as u64
    }
    /// Set the file-growth allocation granularity for future commits.
    pub fn set_alloc_size(&self, v: u64) -> crate::Result<()> {
        self.0.alloc_size.store(v as usize, Ordering::Release);
        Ok(())
    }
}

// Visit borrowed entries while the read transaction pins their mapping.
// Only the path to the current bucket survives the callback.
fn walk_compact(
    bucket: &crate::bucket::Bucket<'_>,
    path: &mut Vec<Vec<u8>>,
    visit: &mut impl FnMut(&[Vec<u8>], &[u8], Option<&[u8]>, u64) -> crate::Result<()>,
) -> crate::Result<()> {
    bucket.for_each(|key, value| {
        if value.is_some() {
            return visit(path, key, value, 0);
        }
        let child = bucket.bucket(key).ok_or(crate::Error::BucketNotFound)?;
        visit(path, key, None, child.sequence()?)?;
        path.push(key.to_vec());
        walk_compact(&child, path, visit)?;
        path.pop();
        Ok(())
    })
}

fn destination_bucket<'tx>(
    tx: &Tx<'tx>,
    parent: &[Vec<u8>],
) -> crate::Result<crate::bucket::Bucket<'tx>> {
    let (first, rest) = parent.split_first().ok_or(crate::Error::BucketNotFound)?;
    let mut bucket = tx.bucket(first).ok_or(crate::Error::BucketNotFound)?;
    for name in rest {
        bucket = bucket.bucket(name).ok_or(crate::Error::BucketNotFound)?;
    }
    Ok(bucket)
}

/// Compact `src` into `dst`, recreating buckets, sequences, and records with
/// `fill_percent = 1.0` and committing `dst` periodically when `tx_max_size`
/// (key+value bytes; zero means one transaction) would be exceeded. On error,
/// the open destination transaction rolls back and earlier committed batches
/// remain. A source traversal error also aborts the copy. Discard the
/// partial destination before retrying.
pub fn compact(dst: &DB, src: &DB, tx_max_size: u64) -> crate::Result<()> {
    let mut dst_tx = Some(dst.begin_writable()?);
    let mut size = 0u64;
    src.view(|tx| {
        let mut visit = |parent: &[Vec<u8>], key: &[u8], value: Option<&[u8]>, sequence: u64| {
            let bytes = (key.len() + value.map_or(0, <[u8]>::len)) as u64;
            if tx_max_size != 0 && size.saturating_add(bytes) > tx_max_size {
                dst_tx.take().ok_or(crate::Error::Invalid)?.commit()?;
                dst_tx = Some(dst.begin_writable()?);
                size = 0;
            }
            size = size.saturating_add(bytes);
            let out = dst_tx.as_ref().ok_or(crate::Error::Invalid)?;
            let created = if parent.is_empty() {
                out.create_bucket(key)?
            } else {
                let bucket = destination_bucket(out, parent)?;
                bucket.set_fill_percent(1.0);
                if let Some(data) = value {
                    return bucket.put(key, data);
                }
                bucket.create_bucket(key)?
            };
            created.set_sequence(sequence)
        };
        tx.for_each(|name, bucket| {
            visit(&[], name, None, bucket.sequence()?)?;
            walk_compact(bucket, &mut vec![name.to_vec()], &mut visit)
        })
    })?;
    // Dropping a still-open transaction rolls back only its current batch.
    dst_tx.ok_or(crate::Error::Invalid)?.commit()
}

/// Options that can be set when opening a database, controlling open,
/// mapping, locking, batching, and durability. Field defaults and observable
/// semantics correspond to bbolt v1.4.0 `Options` (`db.go`); build them with
/// the chainable methods in [`Options`].
///
/// ```
/// use boltdb::{Options, FreelistType};
/// let options = Options::default()
///     .page_size(4096)
///     .freelist_type(FreelistType::HashMap)
///     .read_only(false);
/// assert!(format!("{options:?}").contains("page_size: 4096"));
/// ```
#[derive(Clone)]
pub struct Options {
    /// Maximum time to wait for the cross-process file lock; zero waits
    /// indefinitely.
    timeout: Duration,

    /// Skip the truncate sync when growing the database file.
    no_grow_sync: bool,

    /// Skip syncing the freelist page on commit; recovery rebuilds it by
    /// scanning the file.
    no_freelist_sync: bool,

    /// Load free pages eagerly when opening; writable opens always preload the
    /// freelist regardless of this flag.
    pre_load_freelist: bool,

    /// Freelist allocator backend (`Array` or `HashMap`); `Array` is the
    /// default and `HashMap` favors speed over choosing the smallest page id.
    freelist_type: FreelistType,

    /// Open the database read-only with a shared file lock, rejecting write
    /// transactions and mutations.
    read_only: bool,

    /// Host mmap flags passed when mapping the database (for example Linux
    /// `MAP_POPULATE`).
    mmap_flags: i32,

    /// Initial mmap reservation in bytes; zero uses the default lazy mapping
    /// and values smaller than the existing file are ignored. A reservation
    /// large enough for the file prevents remaps from blocking readers.
    initial_mmap_size: u64,

    /// Page size override in bytes; defaults to the operating-system page size.
    page_size: usize,

    /// Initial value of the database `no_sync` flag, skipping commit fsync for
    /// bulk-load use cases where acknowledged durability is not required.
    no_sync: bool,

    /// Lock the database mapping into physical memory with `mlock` on supported
    /// Unix hosts; locks memory at the cost of preventing reclaim.
    mlock: bool,

    /// Unix creation permission bits for a new database file, subject to the
    /// process umask; defaults to `0o666` and is ignored on non-Unix hosts.
    mode: u32,

    /// Per-database diagnostic sink. `None` routes diagnostics to the `log`
    /// facade at target `"boltdb"` (FR-067a/FR-067b).
    logger: Option<Arc<dyn Logger>>,

    /// Optional caller-supplied database file opener (FR-067e).
    open_file: Option<OpenFileHook>,
    /// In-memory fault injection for debug integration tests only.
    #[cfg(any(test, debug_assertions))]
    write_fault: Option<PowerFailSchedule>,

    /// Test-only construction seam (never public API).
    #[cfg(test)]
    mapping_failure: bool,
    /// Inject an error before initial mapping publication, scoped to one open.
    #[cfg(test)]
    initial_unmap_failure: bool,
}

impl fmt::Debug for Options {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("Options")
            .field("timeout", &self.timeout)
            .field("no_grow_sync", &self.no_grow_sync)
            .field("no_freelist_sync", &self.no_freelist_sync)
            .field("pre_load_freelist", &self.pre_load_freelist)
            .field("freelist_type", &self.freelist_type)
            .field("read_only", &self.read_only)
            .field("mmap_flags", &self.mmap_flags)
            .field("initial_mmap_size", &self.initial_mmap_size)
            .field("page_size", &self.page_size)
            .field("no_sync", &self.no_sync)
            .field("mlock", &self.mlock)
            .field("mode", &self.mode)
            .field(
                "logger",
                &if self.logger.is_some() {
                    "set"
                } else {
                    "unset"
                },
            )
            .field(
                "open_file",
                &if self.open_file.is_some() {
                    "set"
                } else {
                    "unset"
                },
            )
            .finish()
    }
}

impl Options {
    /// Set the file-lock wait timeout (zero waits indefinitely).
    pub fn timeout(mut self, value: Duration) -> Self {
        self.timeout = value;
        self
    }
    /// Skip the truncate sync when growing the file.
    pub fn no_grow_sync(mut self, enabled: bool) -> Self {
        self.no_grow_sync = enabled;
        self
    }
    /// Skip syncing the freelist to disk.
    pub fn no_freelist_sync(mut self, enabled: bool) -> Self {
        self.no_freelist_sync = enabled;
        self
    }
    /// Load free pages when opening the database.
    pub fn pre_load_freelist(mut self, enabled: bool) -> Self {
        self.pre_load_freelist = enabled;
        self
    }
    /// Select the freelist backend (Array or HashMap).
    pub fn freelist_type(mut self, value: FreelistType) -> Self {
        self.freelist_type = value;
        self
    }
    /// Open the database in read-only mode.
    pub fn read_only(mut self, enabled: bool) -> Self {
        self.read_only = enabled;
        self
    }
    /// Set host mmap flags (e.g. MAP_POPULATE).
    pub fn mmap_flags(mut self, value: i32) -> Self {
        self.mmap_flags = value;
        self
    }
    /// Set the initial mmap size in bytes.
    pub fn initial_mmap_size(mut self, value: u64) -> Self {
        self.initial_mmap_size = value;
        self
    }
    /// Override the default OS page size.
    pub fn page_size(mut self, value: usize) -> Self {
        self.page_size = value;
        self
    }
    /// Skip fsync after commits (risk; bulk-load only).
    pub fn no_sync(mut self, enabled: bool) -> Self {
        self.no_sync = enabled;
        self
    }
    /// Lock the database file in memory (Unix only).
    pub fn mlock(mut self, enabled: bool) -> Self {
        self.mlock = enabled;
        self
    }
    /// Set Unix permission bits for a newly created database file; the process
    /// umask still applies, existing files keep their mode, and non-Unix hosts
    /// ignore the value. Defaults to `0o666`.
    pub fn mode(mut self, value: u32) -> Self {
        self.mode = value;
        self
    }

    /// Install a per-database diagnostic logger. When unset, diagnostics are
    /// sent to the `log` facade at target `"boltdb"` (FR-067a/FR-067b).
    pub fn logger(mut self, logger: Arc<dyn Logger>) -> Self {
        self.logger = Some(logger);
        self
    }

    /// Install a caller-supplied database file opener. The hook receives the
    /// path, Go-style open flags, and creation mode (FR-067e).
    pub fn open_file(mut self, hook: OpenFileHook) -> Self {
        self.open_file = Some(hook);
        self
    }

    /// Inject a write fault for one test handle.
    #[cfg(any(test, debug_assertions))]
    #[doc(hidden)]
    pub fn test_write_fault(mut self, schedule: PowerFailSchedule) -> Self {
        self.write_fault = Some(schedule);
        self
    }

    #[cfg(test)]
    pub(crate) fn test_initial_unmap_failure(mut self) -> Self {
        self.initial_unmap_failure = true;
        self
    }

    #[cfg(test)]
    pub(crate) fn test_mapping_failure(mut self, enabled: bool) -> Self {
        self.mapping_failure = enabled;
        self
    }
}

impl Default for Options {
    fn default() -> Self {
        Options {
            timeout: Duration::ZERO,
            no_grow_sync: false,
            no_freelist_sync: false,
            pre_load_freelist: false,
            freelist_type: FreelistType::Array,
            read_only: false,
            mmap_flags: 0,
            initial_mmap_size: 0,
            page_size: default_page_size(),
            no_sync: false,
            mlock: false,
            mode: 0o666,
            logger: None,
            open_file: None,
            #[cfg(any(test, debug_assertions))]
            write_fault: None,
            #[cfg(test)]
            mapping_failure: false,
            #[cfg(test)]
            initial_unmap_failure: false,
        }
    }
}

fn file_mode_string(mode: u32) -> String {
    let mut out = String::with_capacity(10);
    out.push('-');
    for shift in [6, 3, 0] {
        let bits = (mode >> shift) & 0o7;
        out.push(if bits & 0o4 != 0 { 'r' } else { '-' });
        out.push(if bits & 0o2 != 0 { 'w' } else { '-' });
        out.push(if bits & 0o1 != 0 { 'x' } else { '-' });
    }
    out
}

fn go_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let nanos = duration.subsec_nanos();
    if seconds == 0 && nanos == 0 {
        return "0s".to_owned();
    }
    if seconds == 0 && nanos % 1_000_000 == 0 {
        return format!("{}ms", nanos / 1_000_000);
    }
    if seconds == 0 && nanos % 1_000 == 0 {
        return format!("{}µs", nanos / 1_000);
    }
    if seconds == 0 {
        return format!("{nanos}ns");
    }
    if nanos == 0 {
        return format!("{seconds}s");
    }
    let fraction = format!("{nanos:09}");
    let fraction = fraction.trim_end_matches('0');
    format!("{seconds}.{fraction}s")
}

fn options_go_string(options: &Options) -> String {
    let open_file = if options.open_file.is_some() {
        "0x1"
    } else {
        "0x0"
    };
    let logger = if options.logger.is_some() {
        "0x1"
    } else {
        "0x0"
    };
    format!(
        "{{Timeout: {}, NoGrowSync: {}, NoFreelistSync: {}, PreLoadFreelist: {}, FreelistType: {}, ReadOnly: {}, MmapFlags: {:x}, InitialMmapSize: {}, PageSize: {}, NoSync: {}, OpenFile: {}, Mlock: {}, Logger: {}}}",
        go_duration(options.timeout),
        options.no_grow_sync,
        options.no_freelist_sync,
        options.pre_load_freelist,
        options.freelist_type,
        options.read_only,
        options.mmap_flags,
        options.initial_mmap_size,
        options.page_size,
        options.no_sync,
        open_file,
        options.mlock,
        logger,
    )
}

type BatchCall = Box<dyn for<'a> FnMut(&Tx<'a>) -> crate::Result<()> + Send>;

/// A failed grouped callback moves back to its caller with captured state intact.
enum BatchReply {
    Done(crate::Result<()>),
    Retry(BatchCall),
}

type BatchSubmission = (BatchCall, std::sync::mpsc::Sender<BatchReply>);

/// One pending batch grouping caller closures into a shared writable
/// transaction, with a per-caller channel for the commit/rollback result.
struct Batch {
    /// Capacity when the group was opened. New settings apply to later groups.
    capacity: usize,
    /// Monotonic batch generation identifier used to cap and distinguish batch
    /// work.
    id: u64,
    /// Queued closures and their result senders; each closure runs inside the
    /// same transaction and receives that transaction's outcome.
    calls: Vec<BatchSubmission>,
}

// Stats represents statistics about the database.
/// Statistics about the database: global transaction counters, free/pending
/// freelist pages and bytes, and active read-transaction gauges. Values are
/// copied at observation time (api-contract §7), corresponding to bbolt
/// v1.4.0 `Stats` (`db.go`).
#[derive(Default, Clone, Debug, Eq, PartialEq)]
pub struct Stats {
    // Put `TxStats` at the first field to ensure it's 64-bit aligned. Note
    // that the first word in an allocated struct can be relied upon to be
    // 64-bit aligned. Refer to https://pkg.go.dev/sync/atomic#pkg-note-BUG.
    // Also refer to discussion in https://github.com/etcd-io/bbolt/issues/577.
    /// Global transaction statistics accumulated at transaction close.
    pub tx_stats: TxStats, // global, ongoing stats.

    // Freelist stats
    /// Total number of free pages on the freelist.
    pub free_page_n: i64, // total number of free pages on the freelist
    /// Total number of pending pages on the freelist.
    pub pending_page_n: i64, // total number of pending pages on the freelist
    /// Total bytes allocated in free pages.
    pub free_alloc: i64, // total bytes allocated in free pages
    /// Total bytes used by the freelist.
    pub freelist_inuse: i64, // total bytes used by the freelist

    // Transaction stats
    /// Total number of started read transactions.
    pub tx_n: i64, // total number of started read transactions
    /// Number of currently open read transactions.
    pub open_tx_n: i64, // number of currently open read transactions
}

impl Stats {
    /// Signed difference: counters subtract, gauge fields copied from `self`.
    pub fn difference(&self, previous: &Stats) -> Stats {
        Stats {
            tx_stats: self.tx_stats.difference(&previous.tx_stats),
            free_page_n: self.free_page_n,
            pending_page_n: self.pending_page_n,
            free_alloc: self.free_alloc,
            freelist_inuse: self.freelist_inuse,
            tx_n: self.tx_n - previous.tx_n,
            open_tx_n: self.open_tx_n,
        }
    }

    fn new() -> Self {
        Stats {
            tx_stats: TxStats::default(),
            free_page_n: 0,
            pending_page_n: 0,
            free_alloc: 0,
            freelist_inuse: 0,
            tx_n: 0,
            open_tx_n: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::TestDb;
    use crate::{Error, Result};

    use super::*;

    #[test]
    fn changing_batch_cap_preserves_queued_callers() {
        let tmp = crate::testing::temp_file().unwrap();
        let db = DB::open(tmp.path()).unwrap();
        db.set_max_batch_size(2).unwrap();
        db.set_max_batch_delay(Duration::from_secs(5)).unwrap();
        let first = db.clone();
        let queued = std::thread::spawn(move || {
            first.batch(|tx| {
                tx.create_bucket(b"first")?;
                Ok(())
            })
        });
        let start = std::time::Instant::now();
        while db.0.batch_mu.lock().is_none() {
            assert!(start.elapsed() < Duration::from_secs(4));
            std::thread::yield_now();
        }
        db.set_max_batch_size(1).unwrap();
        db.batch(|tx| {
            tx.create_bucket(b"second")?;
            Ok(())
        })
        .unwrap();
        queued.join().unwrap().unwrap();
        db.view(|tx| {
            assert!(tx.bucket(b"first").is_some() && tx.bucket(b"second").is_some());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn performance_profile_probe() -> Result<()> {
        use std::time::Instant;

        let db = TestDb::new().expect("open profile db");
        db.update(|tx| {
            let bucket = tx.create_bucket(b"b")?;
            for index in 0..128u32 {
                bucket.put(
                    format!("key-{index:03}").as_bytes(),
                    vec![index as u8; 32].as_slice(),
                )?;
            }
            Ok(())
        })
        .expect("seed profile db");

        use crate::testing::timing;
        // Keep paired measurements from the fastest complete operation.
        // Measured read-begin lock scope: meta/mapping locks + reader pin.
        let mut read_begin_ns = (u64::MAX, 0, 0);
        for _ in 0..8 {
            timing::reset();
            let start = Instant::now();
            let tx = db.begin().expect("begin read");
            let elapsed = start.elapsed().as_nanos() as u64;
            read_begin_ns = read_begin_ns.min((elapsed, timing::sample().0, timing::sample().1));
            tx.rollback().unwrap();
        }

        // Measured mapped scan critical path (snapshot held, cursor frame lock).
        let mut scan_ns = (u64::MAX, 0, 0);
        for _ in 0..8 {
            let tx = db.begin().expect("begin scan");
            let cursor = tx.bucket(b"b").ok_or(Error::BucketNotFound)?.cursor();
            assert!(cursor.first().is_some());
            timing::reset();
            let start = Instant::now();
            let mut visited = 1usize;
            while visited < 128 && cursor.next().is_some() {
                visited += 1;
            }
            assert!(cursor.next().is_none(), "scan exceeded seeded cardinality");
            let elapsed = start.elapsed().as_nanos() as u64;
            scan_ns = scan_ns.min((elapsed, timing::sample().0, timing::sample().1));
            assert_eq!(visited, 128);
            tx.rollback().unwrap();
        }

        // Measured commit critical path while the writer lock is held.
        let mut commit_ns = (u64::MAX, 0, 0);
        for iteration in 0..8u32 {
            let value = format!("profile-value-{iteration}");
            timing::reset();
            let start = Instant::now();
            db.update(|tx| {
                tx.bucket(b"b")
                    .ok_or(Error::BucketNotFound)?
                    .put(b"key-000", value.as_bytes())?;
                Ok(())
            })
            .unwrap();
            let elapsed = start.elapsed().as_nanos() as u64;
            commit_ns = commit_ns.min((elapsed, timing::sample().0, timing::sample().1));
        }

        let read_allocations = {
            let keys: Vec<Vec<u8>> = (0..128u32)
                .map(|index| format!("key-{index:03}").into_bytes())
                .collect();
            let tx = db.begin().unwrap();
            let bucket = tx.bucket(b"b").unwrap();
            assert_eq!(bucket.get(b"key-005"), Some(&[5_u8; 32][..]));
            let info = allocation_counter::measure(|| {
                for key in &keys {
                    assert!(bucket.get(key).is_some());
                }
            });
            tx.rollback().unwrap();
            info.count_total
        };
        let scan_allocations = {
            let tx = db.begin().unwrap();
            let cursor = tx.bucket(b"b").unwrap().cursor();
            assert!(cursor.first().is_some());
            let info = allocation_counter::measure(|| {
                let mut visited = 1usize;
                while visited < 128 && cursor.next().is_some() {
                    visited += 1;
                }
                assert!(cursor.next().is_none(), "scan exceeded seeded cardinality");
                assert_eq!(visited, 128);
            });
            tx.rollback().unwrap();
            info.count_total
        };
        let commit_allocations = {
            let info = allocation_counter::measure(|| {
                db.update(|tx| {
                    tx.bucket(b"b")
                        .unwrap()
                        .put(b"key-001", b"profile-commit")?;
                    Ok(())
                })
                .unwrap();
            });
            info.count_total
        };

        let document = serde_json::json!({
            "allocation_counts": {
                "read_point_get_records": read_allocations,
                "scan_records": scan_allocations,
                "commit_update": commit_allocations,
            },
            "operation_timings_ns": {
                "read_begin": read_begin_ns.0,
                "scan": scan_ns.0,
                "commit": commit_ns.0,
            },
            "lock_wait_timings_ns": {
                "read_begin": read_begin_ns.1,
                "scan": scan_ns.1,
                "commit": commit_ns.1,
            },
            "lock_hold_timings_ns": {
                "read_begin": read_begin_ns.2,
                "scan": scan_ns.2,
                "commit": commit_ns.2,
            },
            "probe_definitions": {
                "read_point_get_records": "allocation_counter count for 128 mapped point gets after warmup",
                "scan_records": "allocation_counter count for a 128-record mapped cursor scan after positioning",
                "commit_update": "allocation_counter count for one managed update/commit (single put)",
                "read_begin": "minimum elapsed ns for read transaction begin (meta/mapping read locks + reader pin), 8 runs",
                "scan": "minimum elapsed ns for a positioned 128-record mapped cursor scan, 8 runs",
                "commit": "minimum elapsed ns for one managed update/commit while the writer lock is held, 8 runs",
            },
        });
        println!("PERF_PROFILE {document}");
        Ok(())
    }

    #[test]
    fn mapping_options_survive_multiple_pinned_generations() -> Result<()> {
        let db = TestDb::with_options(Options::default().mmap_flags(0x8000))?;
        db.update(|tx| tx.create_bucket(b"data")?.put(b"k", &[0]))?;
        let mut readers = Vec::new();
        for generation in 0..3 {
            let reader = crate::tx::RawTx::load(db.0.clone(), false)?;
            let snapshot = reader.mapping_snapshot.as_ref().unwrap();
            let weak = snapshot.mapping_weak();
            let data = vec![generation + 1; snapshot.len()];
            db.update(|tx| tx.bucket(b"data").unwrap().put(b"k", &data))?;
            readers.push((reader, weak, generation));
        }
        for (reader, weak, generation) in readers.into_iter().rev() {
            assert_eq!(
                reader.get(&[b"data".to_vec()], b"k").unwrap()[0],
                generation
            );
            drop(reader);
            assert!(weak.upgrade().is_none());
        }
        assert_eq!(db.0.mmap_flags, 0x8000);
        Ok(())
    }

    #[test]
    fn old_mapping_generation_drops_with_last_transaction_owner() {
        let db = TestDb::new().expect("open test db");
        db.update(|tx| {
            let bucket = tx.create_bucket(b"data")?;
            bucket.put(b"seed", b"value")?;
            Ok(())
        })
        .expect("seed commit");

        // Capture a read transaction on the current mapping generation.
        let tx = crate::tx::RawTx::load(db.0.clone(), false).expect("open raw read tx");
        let weak = tx
            .mapping_snapshot
            .as_ref()
            .expect("read tx snapshot")
            .mapping_weak();
        assert!(weak.upgrade().is_some(), "snapshot owns mapping storage");

        // Force growth even when the seed bucket fits inline.
        let value = vec![1; tx.mapping_snapshot.as_ref().unwrap().len()];
        db.update(|tx| {
            tx.bucket(b"data").expect("bucket").put(b"next", &value)?;
            Ok(())
        })
        .expect("replacement commit");
        assert!(
            weak.upgrade().is_some(),
            "old generation must stay mapped while its transaction owner lives"
        );

        // Dropping the last owner releases the old generation; close itself
        // does not clear the snapshot because stale handles may still borrow it.
        drop(tx);
        assert!(
            weak.upgrade().is_none(),
            "old snapshot storage must be released with the last owner"
        );
    }

    #[test]
    fn test_db_size() {
        println!("RawDB size: {} bytes", std::mem::size_of::<RawDB>());
        // 同时也看看 Stats 及其它主要组件的大小
        println!("Stats size: {} bytes", std::mem::size_of::<Stats>());

        println!("DB size: {} bytes", std::mem::size_of::<DB>());

        println!("Options size: {} bytes", std::mem::size_of::<Options>());
    }

    #[test]
    fn test_db_create() {
        println!("RawDB size: {} bytes", std::mem::size_of::<RawDB>());

        let db = DB(Arc::new(RawDB {
            stats: Arc::new(Mutex::new(Stats::new())),
            no_sync: AtomicBool::new(false),
            strict_mode: AtomicBool::new(false),
            no_freelist_sync: false,
            no_grow_sync: false,
            max_batch_size: AtomicIsize::new(0),
            max_batch_delay: Mutex::new(Duration::from_secs(0)),
            alloc_size: AtomicUsize::new(0),
            mmap_flags: 0,
            mlock: false,
            page_size: 4096,
            rwlock: Arc::new(parking_lot::Mutex::new(())),
            meta_lock: parking_lot::RwLock::new(()),
            path: Arc::new(PathBuf::from("test.db")),
            file: None,
            current_mapping: Arc::new(parking_lot::RwLock::new(None)),
            datasz: AtomicUsize::new(2048),
            meta0: Some(Arc::new(Mutex::new(Meta::default()))),
            meta1: Some(Arc::new(Mutex::new(Meta::default()))),
            active_meta_slot: AtomicUsize::new(1),
            opened: AtomicBool::new(true),
            tx_active: Mutex::new(0),
            tx_idle: Condvar::new(),
            freelist: std::sync::OnceLock::new(),
            freelist_type: FreelistType::Array,
            batch_mu: Mutex::new(None),
            next_batch_id: AtomicU64::new(0),
            read_only: false,
            logger: None,
            open_file: None,
            #[cfg(test)]
            sync_calls: AtomicUsize::new(0),
            #[cfg(test)]
            mapping_failure_injected: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            io_failure: AtomicU8::new(0),
            #[cfg(any(test, debug_assertions))]
            powerfail: Mutex::new(PowerFailState::default()),
            #[cfg(any(test, debug_assertions))]
            strict_corrupt_fired: AtomicBool::new(false),
            // ..Default::default()
        }));

        let _ = db;
    }

    #[test]
    fn test_open() -> Result<()> {
        let _db = TestDb::new()?;

        // db.clone_db().close()?;
        Ok(())
    }

    #[test]
    fn test_view() -> Result<()> {
        let db = TestDb::new()?;

        db.view(|tx| {
            println!("Inside view transaction, writable: {}", tx.writable());
            Ok(())
        })?;

        Ok(())
    }

    #[test]
    fn mapping_construction_seam_fails_open_without_a_handle() {
        let t = crate::testing::temp_file().unwrap();
        let result = DB::open_with(
            t.path(),
            Options::default()
                .page_size(4096)
                .test_mapping_failure(true),
        );
        assert!(matches!(result, Err(Error::Io(_))));
    }

    #[test]
    fn failed_commit_mapping_preserves_last_committed_state() {
        let t = crate::testing::temp_file().unwrap();
        let db = DB::open_with(t.path(), Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"committed", b"old")?;
            Ok(())
        })
        .unwrap();

        let old_txid = db.begin().unwrap().id();
        let free_pages = db.stats().free_page_n;
        let mut old_export = Vec::new();
        let old_reader = db.begin().unwrap();
        old_reader.write_to(&mut old_export).unwrap();

        db.0.set_mapping_failure_for_test(true);
        let result = db.update(|tx| {
            tx.bucket(b"b")
                .unwrap()
                .put(b"growth", vec![b'x'; 2 * 1024 * 1024].as_slice())?;
            Ok(())
        });
        assert!(matches!(result, Err(Error::Io(_))));
        db.0.set_mapping_failure_for_test(false);

        assert_eq!(db.begin().unwrap().id(), old_txid);
        assert_eq!(db.stats().free_page_n, free_pages);
        db.view(|tx| {
            assert_eq!(
                tx.bucket(b"b").unwrap().get(b"committed"),
                Some(b"old".as_slice())
            );
            assert_eq!(tx.bucket(b"b").unwrap().get(b"growth"), None);
            Ok(())
        })
        .unwrap();

        let mut current_export = Vec::new();
        db.begin().unwrap().write_to(&mut current_export).unwrap();
        assert_eq!(current_export, old_export);

        let mut replay_export = Vec::new();
        old_reader.write_to(&mut replay_export).unwrap();
        assert_eq!(replay_export, old_export);
        old_reader.rollback().unwrap();
    }

    #[test]
    fn failed_fsync_then_retry_preserves_page_ownership() -> Result<()> {
        for backend in [FreelistType::Array, FreelistType::HashMap] {
            for delete in [true, false] {
                let tmp = crate::testing::temp_file()?;
                let db = DB::open_with(
                    tmp.path(),
                    Options::default().page_size(1024).freelist_type(backend),
                )?;
                if delete {
                    db.update(|tx| tx.create_bucket(b"p")?.put(b"k", &[42; 4096]))?;
                }
                let tx = db.begin_writable()?;
                if delete {
                    tx.delete_bucket(b"p")?;
                } else {
                    tx.create_bucket(b"first")?;
                }
                db.0.set_io_failure_for_test("fsync");
                let result = tx.commit();
                db.0.set_io_failure_for_test("");
                assert!(matches!(result, Err(Error::Io(_))));
                db.update(|tx| {
                    tx.create_bucket(b"next")?;
                    Ok(())
                })?;
                drop(db);
                DB::open(tmp.path())?.view(|tx| {
                    assert!(tx.check(Default::default()).is_empty());
                    assert!(tx.bucket(b"first").is_none());
                    if delete {
                        assert_eq!(
                            tx.bucket(b"p").unwrap().get(b"k"),
                            Some([42; 4096].as_slice())
                        );
                    }
                    Ok(())
                })?;
            }
        }
        Ok(())
    }

    fn assert_injected_commit_preserves_state(phase: &str) {
        let t = crate::testing::temp_file().unwrap();
        let db = DB::open_with(t.path(), Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"committed", b"old")?;
            Ok(())
        })
        .unwrap();

        let old_txid = db.begin().unwrap().id();
        let free_pages = db.stats().free_page_n + db.stats().pending_page_n;
        let mut old_export = Vec::new();
        let old_reader = db.begin().unwrap();
        old_reader.write_to(&mut old_export).unwrap();

        db.0.set_io_failure_for_test(phase);
        let result = db.update(|tx| {
            tx.bucket(b"b")
                .unwrap()
                .put(b"new", vec![b'x'; 2 * 1024 * 1024].as_slice())?;
            Ok(())
        });
        assert!(matches!(result, Err(Error::Io(_))), "phase {phase}");
        db.0.set_io_failure_for_test("");

        assert_eq!(db.begin().unwrap().id(), old_txid, "phase {phase}");
        assert_eq!(
            db.stats().free_page_n + db.stats().pending_page_n,
            free_pages,
            "phase {phase}"
        );
        db.view(|tx| {
            assert_eq!(
                tx.bucket(b"b").unwrap().get(b"committed"),
                Some(b"old".as_slice())
            );
            assert_eq!(tx.bucket(b"b").unwrap().get(b"new"), None);
            Ok(())
        })
        .unwrap();

        let mut replay_export = Vec::new();
        old_reader.write_to(&mut replay_export).unwrap();
        assert_eq!(replay_export, old_export, "phase {phase}");
        old_reader.rollback().unwrap();
    }

    #[test]
    fn failed_write_preserves_last_committed_state() {
        assert_injected_commit_preserves_state("write");
    }

    #[test]
    fn failed_fsync_preserves_last_committed_state() {
        assert_injected_commit_preserves_state("fsync");
    }

    #[test]
    fn failed_meta_write_preserves_last_committed_state() {
        assert_injected_commit_preserves_state("meta_write");
    }

    #[test]
    fn failed_meta_write_leaves_datasz_unchanged() {
        use std::sync::atomic::Ordering;
        let t = crate::testing::temp_file().unwrap();
        let db = DB::open_with(t.path(), Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
        let before = db.0.datasz.load(Ordering::Acquire);
        db.0.set_io_failure_for_test("meta_write");
        let result = db.update(|tx| {
            tx.bucket(b"b")
                .unwrap()
                .put(b"grow", vec![b'x'; 2 * 1024 * 1024].as_slice())?;
            Ok(())
        });
        db.0.set_io_failure_for_test("");
        assert!(matches!(result, Err(Error::Io(_))));
        assert_eq!(db.0.datasz.load(Ordering::Acquire), before);
        db.view(|tx| {
            assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
            assert_eq!(tx.bucket(b"b").unwrap().get(b"grow"), None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn failed_resize_preserves_last_committed_state() {
        assert_injected_commit_preserves_state("resize");
    }

    #[test]
    fn failed_close_fsync_is_returned_after_releasing_resources() {
        let t = crate::testing::temp_file().unwrap();
        let db = DB::open_with(t.path(), Options::default().page_size(4096)).unwrap();
        db.0.set_io_failure_for_test("fsync");
        let result = db.close();
        assert!(matches!(result, Err(Error::Io(_))));
        let reopened = DB::open_with(t.path(), Options::default().page_size(4096));
        assert!(reopened.is_ok());
    }

    #[test]
    fn test_view_error() -> Result<()> {
        let db = TestDb::new()?;

        let result = db.view(|_tx| Err(Error::Invalid)).err();
        assert!(matches!(result, Some(Error::Invalid)));
        Ok(())
    }

    #[test]
    fn commit_and_reopen_persists_root_kv() {
        use crate::node::NodeData;
        let t = crate::testing::temp_file().unwrap();
        let path = t.path().to_path_buf();
        let opts = Options::default().page_size(4096);
        {
            let db = DB::open_with(&path, opts.clone()).unwrap();
            let raw = &db.0;
            let mut node = NodeData {
                is_leaf: true,
                pgid: 3,
                ..Default::default()
            };
            node.put(b"k", b"k", b"v", 0, 0);
            node.put(b"k2", b"k2", b"v2", 0, 0);
            raw.write_node(3, &node).unwrap();
            let mut m = raw.meta().unwrap();
            m.inc_txid();
            raw.write_meta(&m).unwrap();
        } // drop closes/unlocks
        let db2 = DB::open_with(&path, opts).unwrap();
        let node = db2.0.load_node(3).unwrap();
        assert_eq!(node.get(b"k").unwrap().value(), b"v");
        assert_eq!(node.get(b"k2").unwrap().value(), b"v2");
        assert_eq!(db2.0.meta().unwrap().txid(), 2);
    }

    #[test]
    fn invalid_cached_meta_returns_an_error_instead_of_panicking() {
        let t = crate::testing::temp_file().unwrap();
        let db = DB::open_with(t.path(), Options::default()).unwrap();
        db.0.meta0.as_ref().unwrap().lock().set_checksum(0);
        db.0.meta1.as_ref().unwrap().lock().set_checksum(0);
        assert!(matches!(db.0.meta(), Err(Error::Invalid)));
    }

    #[test]
    fn read_only_close_skips_fsync() {
        use std::sync::atomic::Ordering;
        let t = crate::testing::temp_file().unwrap();
        {
            let db = DB::open_with(t.path(), Options::default().page_size(4096)).unwrap();
            db.update(|tx| {
                tx.create_bucket(b"b")?.put(b"k", b"v")?;
                Ok(())
            })
            .unwrap();
            db.close().unwrap();
        }
        let db =
            DB::open_with(t.path(), Options::default().page_size(4096).read_only(true)).unwrap();
        let probe = db.clone();
        db.close().unwrap();
        assert_eq!(probe.0.sync_calls.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn close_keeps_the_fsync_safety_net_when_no_sync_is_enabled() {
        let t = crate::testing::temp_file().unwrap();
        let db = DB::open_with(t.path(), Options::default().page_size(4096).no_sync(true)).unwrap();
        let probe = db.clone();
        assert_eq!(probe.0.sync_calls.load(Ordering::Relaxed), 0);
        db.close().unwrap();
        assert_eq!(probe.0.sync_calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn no_sync_skips_commit_fsync_but_explicit_sync_flushes() {
        use std::sync::atomic::Ordering;
        let t = crate::testing::temp_file().unwrap();
        let db = DB::open_with(t.path(), Options::default().page_size(4096).no_sync(true)).unwrap();
        assert_eq!(db.0.sync_calls.load(Ordering::Relaxed), 0);

        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            db.0.sync_calls.load(Ordering::Relaxed),
            0,
            "no_sync commit must not fsync"
        );

        db.sync().unwrap();
        assert_eq!(
            db.0.sync_calls.load(Ordering::Relaxed),
            1,
            "explicit sync must still fsync"
        );

        db.set_no_sync(false);
        db.update(|tx| {
            tx.bucket(b"b").unwrap().put(b"k2", b"v2")?;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            db.0.sync_calls.load(Ordering::Relaxed),
            3,
            "normal commit syncs data then metadata"
        );
    }

    #[test]
    fn close_clears_mapping_and_data_size() {
        use std::sync::atomic::Ordering;
        let t = crate::testing::temp_file().unwrap();
        let db = DB::open_with(t.path(), Options::default().page_size(4096)).unwrap();
        let clone = db.clone();
        assert!(clone.0.current_mapping.read().is_some());
        assert!(clone.0.datasz.load(Ordering::Acquire) > 0);

        db.close().unwrap();

        assert!(
            clone.0.current_mapping.read().is_none(),
            "close must release the mapping snapshot"
        );
        assert_eq!(
            clone.0.datasz.load(Ordering::Acquire),
            0,
            "close must clear the cached data size"
        );
        assert!(
            clone.0.file.as_ref().unwrap().lock().is_none(),
            "close must release the file handle"
        );
    }
}

#[cfg(test)]
#[path = "../tests/reference/lifecycle.rs"]
mod lifecycle_observations;

// The public open path can reject a default RawDB later during freelist
// initialization. Check the constructor's own contract before that fallback.
#[cfg(test)]
#[test]
fn mutation_guard_db_constructor_rejects_non_power_of_two() {
    let dir = tempfile::tempdir().unwrap();
    let options = Options::default().page_size(4095);
    assert!(matches!(
        RawDB::new(&dir.path().join("invalid"), options),
        Err(crate::Error::Invalid)
    ));
}

#[cfg(test)]
mod file_range_tests {
    use super::*;

    /// Strict-mode page reads derive their span from untrusted overflow
    /// fields. The file path must reject out-of-file spans before allocating,
    /// exactly like the mapping path, instead of requesting an attacker-sized
    /// buffer.
    #[test]
    fn read_file_range_bounds_untrusted_spans_before_allocating() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bounded.db");
        let db = RawDB::new(&path, Options::default().page_size(4096)).unwrap();
        let file_len = std::fs::metadata(&path).unwrap().len() as usize;
        assert!(file_len >= 4096);
        assert_eq!(db.read_file_range(0, file_len).unwrap().len(), file_len);
        for (off, len) in [
            (0, file_len + 1),
            (0, usize::MAX),
            (file_len as u64, 1),
            (u64::MAX, 1),
        ] {
            assert!(
                matches!(db.read_file_range(off, len), Err(crate::Error::Invalid)),
                "({off}, {len}) must be rejected"
            );
        }
    }
}

/// Match bbolt's LockFileEx offset without locking the mapped data itself.
#[cfg(all(windows, target_pointer_width = "64"))]
fn lock_with_timeout(file: &File, timeout: Duration, shared: bool) -> crate::Result<()> {
    use file_guard::Lock;
    let mode = if shared {
        Lock::Shared
    } else {
        Lock::Exclusive
    };
    let start = std::time::Instant::now();
    loop {
        match file_guard::try_lock(file, mode, usize::MAX, 1) {
            Ok(guard) => {
                // The guard borrows the file and owns no handle. Suppress its
                // early unlock so final handle close releases the range, as
                // for the other platforms, including outstanding snapshots.
                std::mem::forget(guard);
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if !timeout.is_zero() && start.elapsed() >= timeout {
                    return Err(crate::Error::Timeout);
                }
                std::thread::sleep(FLOCK_RETRY_INTERVAL);
            }
            Err(e) => return Err(e.into()),
        }
    }
}
