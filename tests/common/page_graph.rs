//! Independent page-graph invariant checker (T302 / ERF-004 / ERF-016).
//!
//! This module decodes a bbolt file image straight from
//! `contracts/file-format.md` and never imports engine code, so a defect in the
//! engine cannot hide itself from the check. The core is
//! [`check_image`], a pure function over `&[u8]`, which makes it runnable under
//! Miri. Callers split into two groups:
//!
//! * `pure_*` unit tests in `tests/page_graph.rs` exercise the decoder against
//!   hand-seeded corrupt images (page-0 reference, double reference, leaked
//!   page, misordered leaf).
//! * the fixture sweep runs [`check_image`] in [`Mode::Reference`] over every
//!   Go-written `.db` file under `tests/fixtures/bbolt/v1.4.0/`.
#![allow(dead_code)]

use std::fmt;

// Wire constants, owned here per `contracts/file-format.md` (not the engine).
const MAGIC: u32 = 0xED0C_DAED;
const VERSION: u32 = 2;
const BRANCH_PAGE_FLAG: u16 = 0x01;
const LEAF_PAGE_FLAG: u16 = 0x02;
const META_PAGE_FLAG: u16 = 0x04;
const FREELIST_PAGE_FLAG: u16 = 0x10;
const BUCKET_LEAF_FLAG: u32 = 0x01;
const PGID_NO_FREELIST: u64 = u64::MAX;
const FIRST_DATA_PGID: u64 = 2;
const PAGE_HEADER_SIZE: usize = 16;
const BRANCH_ELEMENT_SIZE: usize = 16;
const LEAF_ELEMENT_SIZE: usize = 16;
const BUCKET_HEADER_SIZE: usize = 16;
const META_PAGE_SIZE: usize = 64;
const META_CHECKSUM_OFFSET: usize = 56;
const META_SLOT_COUNT: usize = 2;
const PAGE_COUNT_SENTINEL: u16 = 0xFFFF;
const FNV_OFFSET_BASIS: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;
const MIN_PAGE_SIZE: usize = 256;

// Page-header field offsets (contract "Page header").
const PAGE_ID_OFFSET: usize = 0;
const PAGE_FLAGS_OFFSET: usize = 8;
const PAGE_COUNT_OFFSET: usize = 10;
const PAGE_OVERFLOW_OFFSET: usize = 12;

// Leaf element field offsets (contract "Branch and leaf elements").
const LEAF_FLAGS_OFFSET: usize = 0;
const LEAF_POS_OFFSET: usize = 4;
const LEAF_KSIZE_OFFSET: usize = 8;
const LEAF_VSIZE_OFFSET: usize = 12;

// Branch element field offsets (contract "Branch and leaf elements").
const BRANCH_POS_OFFSET: usize = 0;
const BRANCH_KSIZE_OFFSET: usize = 4;
const BRANCH_PGID_OFFSET: usize = 8;

// Metadata body field offsets (contract "Metadata page").
const META_MAGIC_OFFSET: usize = 0;
const META_VERSION_OFFSET: usize = 4;
const META_PAGE_SIZE_OFFSET: usize = 8;
const META_ROOT_OFFSET: usize = 16;
const META_FREELIST_OFFSET: usize = 32;
const META_HIGH_WATER_OFFSET: usize = 40;
const META_TXID_OFFSET: usize = 48;

/// Which separator rule to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Files written by the pinned Go reference: separators bound their child
    /// subtree but need not equal the child's first key.
    Reference,
    /// Files written by this crate: each branch separator must equal the first
    /// key of the child it points at.
    Strict,
}

/// A single page-graph invariant violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViolationKind {
    /// No metadata slot could be selected.
    MetaSelection,
    /// A page header, element, freelist entry, or bucket header is malformed.
    MalformedPage,
    /// A reference points at reserved page 0.
    PageZeroReference,
    /// A reference points outside `[FIRST_DATA_PGID, high_water)`.
    OutOfRangeReference,
    /// A physical page is referenced more than once.
    DoubleReference,
    /// A page is both reachable from the tree and listed free.
    ReachableFreeOverlap,
    /// A page below the high-water mark is neither reachable nor free.
    LeakedPage,
    /// Keys are not strictly increasing within a node.
    KeysNotIncreasing,
    /// A child's key range is not inside its ancestor separator bounds.
    SeparatorRange,
    /// Strict mode: a separator does not equal its child's first key.
    SeparatorMismatch,
}

impl ViolationKind {
    fn as_str(self) -> &'static str {
        match self {
            ViolationKind::MetaSelection => "meta-selection",
            ViolationKind::MalformedPage => "malformed-page",
            ViolationKind::PageZeroReference => "page-zero-reference",
            ViolationKind::OutOfRangeReference => "out-of-range-reference",
            ViolationKind::DoubleReference => "double-reference",
            ViolationKind::ReachableFreeOverlap => "reachable-free-overlap",
            ViolationKind::LeakedPage => "leaked-page",
            ViolationKind::KeysNotIncreasing => "keys-not-increasing",
            ViolationKind::SeparatorRange => "separator-range",
            ViolationKind::SeparatorMismatch => "separator-mismatch",
        }
    }
}

/// One reported violation with a human-readable detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub kind: ViolationKind,
    pub detail: String,
}

impl Violation {
    fn new(kind: ViolationKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.as_str(), self.detail)
    }
}

/// Metadata selected for a well-formed image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub txid: u64,
    pub page_size: usize,
    pub high_water: u64,
    /// Physical pages reachable from the tree (overflow continuations included).
    pub reachable_pages: usize,
    /// Physical pages listed in the persisted freelist.
    pub free_pages: usize,
}

/// Decode `image` and check every page-graph invariant. Pure: no I/O, no engine
/// code, no allocation beyond the violation list and page-bitmaps. Returns
/// `Err` with one entry per violation so a test can assert which ones fired.
pub fn check_image(image: &[u8], mode: Mode) -> Result<Summary, Vec<Violation>> {
    let violations = Vec::new();

    let Some(page_size) = discover_page_size(image) else {
        return Err(vec![Violation::new(
            ViolationKind::MetaSelection,
            "meta slot 0 does not carry a decodable page size",
        )]);
    };

    let mut selected: Option<Meta> = None;
    for slot in 0..META_SLOT_COUNT {
        if let Some(meta) = decode_meta(image, slot, page_size) {
            if selected.is_none_or(|current| meta.txid > current.txid) {
                selected = Some(meta);
            }
        }
    }
    let Some(meta) = selected else {
        return Err(vec![Violation::new(
            ViolationKind::MetaSelection,
            "both metadata slots are invalid",
        )]);
    };

    let high_water = meta.high_water;
    let Some(high_water_usize) = usize::try_from(high_water).ok() else {
        return Err(vec![Violation::new(
            ViolationKind::MetaSelection,
            format!("high-water page id {high_water} does not fit in usize"),
        )]);
    };
    if high_water < FIRST_DATA_PGID {
        return Err(vec![Violation::new(
            ViolationKind::MetaSelection,
            format!("high-water page id {high_water} is below the first data page"),
        )]);
    }
    let Some(image_needed) = high_water_usize.checked_mul(page_size) else {
        return Err(vec![Violation::new(
            ViolationKind::MetaSelection,
            "high-water page id overflows the image length",
        )]);
    };
    if image_needed > image.len() {
        return Err(vec![Violation::new(
            ViolationKind::MetaSelection,
            format!(
                "high-water page id {high_water} needs {image_needed} bytes but the image is {}",
                image.len()
            ),
        )]);
    }

    let mut checker = Checker {
        image,
        page_size,
        high_water,
        mode,
        reachable: vec![false; high_water_usize],
        free: vec![false; high_water_usize],
        no_freelist: false,
        freelist_page: None,
        violations,
    };

    checker.visit_physical(meta.root, None, None);
    checker.check_freelist(meta.freelist);
    checker.check_leaks();

    if !checker.violations.is_empty() {
        return Err(checker.violations);
    }

    Ok(Summary {
        txid: meta.txid,
        page_size,
        high_water,
        reachable_pages: checker.reachable.iter().filter(|page| **page).count(),
        free_pages: checker.free.iter().filter(|page| **page).count(),
    })
}

#[derive(Debug, Clone, Copy)]
struct Meta {
    txid: u64,
    root: u64,
    freelist: u64,
    high_water: u64,
}

struct Checker<'a> {
    image: &'a [u8],
    page_size: usize,
    high_water: u64,
    mode: Mode,
    reachable: Vec<bool>,
    free: Vec<bool>,
    no_freelist: bool,
    freelist_page: Option<u64>,
    violations: Vec<Violation>,
}

impl<'a> Checker<'a> {
    fn violation(&mut self, kind: ViolationKind, detail: impl Into<String>) {
        self.violations.push(Violation::new(kind, detail));
    }

    /// Visit one physical page, claim its overflow span, and recurse into its
    /// children. Returns the first key in the subtree, or `None` for an empty
    /// leaf or an already-reported malformed/duplicate page.
    fn visit_physical(
        &mut self,
        id: u64,
        lower: Option<&'a [u8]>,
        upper: Option<&'a [u8]>,
    ) -> Option<&'a [u8]> {
        if id == 0 {
            self.violation(
                ViolationKind::PageZeroReference,
                "tree references reserved page 0",
            );
            return None;
        }
        if id < FIRST_DATA_PGID || id >= self.high_water {
            self.violation(
                ViolationKind::OutOfRangeReference,
                format!("page id {id} is outside [2, {})", self.high_water),
            );
            return None;
        }
        let index = id as usize;
        if self.reachable[index] {
            self.violation(
                ViolationKind::DoubleReference,
                format!("page {id} is referenced more than once"),
            );
            return None;
        }

        let page_size = self.page_size;
        let image = self.image;
        let start = index.checked_mul(page_size)?;
        let end = start.checked_add(page_size)?;
        let Some(body) = image.get(start..end) else {
            self.violation(
                ViolationKind::MalformedPage,
                format!("page {id} extends past the image"),
            );
            return None;
        };

        let Some(header_id) = read_u64(body, PAGE_ID_OFFSET) else {
            self.violation(
                ViolationKind::MalformedPage,
                format!("page {id} has a truncated header"),
            );
            return None;
        };
        if header_id != id {
            self.violation(
                ViolationKind::MalformedPage,
                format!("page {id} header carries page id {header_id}"),
            );
        }
        let Some(overflow) = read_u32(body, PAGE_OVERFLOW_OFFSET) else {
            self.violation(
                ViolationKind::MalformedPage,
                format!("page {id} has a truncated overflow field"),
            );
            return None;
        };

        let Some(last) = id.checked_add(u64::from(overflow)) else {
            self.violation(
                ViolationKind::OutOfRangeReference,
                format!("page {id} overflow range overflows"),
            );
            return None;
        };
        if last >= self.high_water {
            self.violation(
                ViolationKind::OutOfRangeReference,
                format!("page {id} overflow ends at {last}, beyond high-water"),
            );
            return None;
        }
        for page in id..=last {
            if self.reachable[page as usize] {
                self.violation(
                    ViolationKind::DoubleReference,
                    format!("page {page} is claimed more than once"),
                );
                return None;
            }
        }
        for page in id..=last {
            self.reachable[page as usize] = true;
        }

        self.scan_page(body, lower, upper)
    }

    /// Scan a page body (physical or inline). Inline bodies start at their own
    /// 16-byte header inside a bucket value and carry no physical page id.
    fn scan_page(
        &mut self,
        body: &'a [u8],
        lower: Option<&'a [u8]>,
        upper: Option<&'a [u8]>,
    ) -> Option<&'a [u8]> {
        let Some(flags) = read_u16(body, PAGE_FLAGS_OFFSET) else {
            self.violation(ViolationKind::MalformedPage, "truncated page flags");
            return None;
        };
        let Some(count) = read_u16(body, PAGE_COUNT_OFFSET) else {
            self.violation(ViolationKind::MalformedPage, "truncated page count");
            return None;
        };
        if flags & LEAF_PAGE_FLAG != 0 {
            self.scan_leaf(body, count, lower, upper)
        } else if flags & BRANCH_PAGE_FLAG != 0 {
            self.scan_branch(body, count, lower, upper)
        } else {
            self.violation(
                ViolationKind::MalformedPage,
                format!("page has unknown flags {flags:#06x}"),
            );
            None
        }
    }

    fn scan_leaf(
        &mut self,
        body: &'a [u8],
        count: u16,
        lower: Option<&'a [u8]>,
        upper: Option<&'a [u8]>,
    ) -> Option<&'a [u8]> {
        let mut first: Option<&'a [u8]> = None;
        let mut previous: Option<&'a [u8]> = None;

        for index in 0..usize::from(count) {
            let element = PAGE_HEADER_SIZE + index * LEAF_ELEMENT_SIZE;
            let Some(flags) = read_u32(body, element + LEAF_FLAGS_OFFSET) else {
                self.violation(ViolationKind::MalformedPage, "truncated leaf element");
                return None;
            };
            let Some(position) = read_u32(body, element + LEAF_POS_OFFSET) else {
                self.violation(ViolationKind::MalformedPage, "truncated leaf position");
                return None;
            };
            let Some(key_len) = read_u32(body, element + LEAF_KSIZE_OFFSET) else {
                self.violation(ViolationKind::MalformedPage, "truncated leaf key length");
                return None;
            };
            let Some(value_len) = read_u32(body, element + LEAF_VSIZE_OFFSET) else {
                self.violation(ViolationKind::MalformedPage, "truncated leaf value length");
                return None;
            };
            let Some(key_start) = element.checked_add(position as usize) else {
                self.violation(ViolationKind::MalformedPage, "leaf key position overflows");
                return None;
            };
            let Some(key) = body.get(key_start..key_start.saturating_add(key_len as usize)) else {
                self.violation(ViolationKind::MalformedPage, "leaf key extends past page");
                return None;
            };
            let Some(value) = body.get(
                key_start + key_len as usize..key_start + key_len as usize + value_len as usize,
            ) else {
                self.violation(ViolationKind::MalformedPage, "leaf value extends past page");
                return None;
            };

            if let Some(previous_key) = previous {
                if key <= previous_key {
                    self.violation(
                        ViolationKind::KeysNotIncreasing,
                        format!("leaf key {key:?} does not follow {previous_key:?}"),
                    );
                }
            }
            previous = Some(key);
            first.get_or_insert(key);

            if flags & BUCKET_LEAF_FLAG != 0 {
                self.scan_bucket_value(value);
            }
        }

        if let Some(first_key) = first {
            if let Some(lower_bound) = lower {
                if first_key < lower_bound {
                    self.violation(
                        ViolationKind::SeparatorRange,
                        format!("leaf first key {first_key:?} is below separator {lower_bound:?}"),
                    );
                }
            }
        }
        if let Some(last_key) = previous {
            if let Some(upper_bound) = upper {
                if last_key >= upper_bound {
                    self.violation(
                        ViolationKind::SeparatorRange,
                        format!("leaf last key {last_key:?} reaches separator {upper_bound:?}"),
                    );
                }
            }
        }
        first
    }

    fn scan_bucket_value(&mut self, value: &'a [u8]) {
        let Some(root) = read_u64(value, 0) else {
            self.violation(
                ViolationKind::MalformedPage,
                "bucket value is shorter than its header",
            );
            return;
        };
        if root == 0 {
            let Some(inline) = value.get(BUCKET_HEADER_SIZE..) else {
                self.violation(ViolationKind::MalformedPage, "missing inline page body");
                return;
            };
            if inline.len() < PAGE_HEADER_SIZE {
                self.violation(ViolationKind::MalformedPage, "truncated inline page header");
                return;
            }
            // An inline namespace has its own key space: no ancestor bounds.
            let _ = self.scan_page(inline, None, None);
        } else {
            // A nested bucket root starts a new key space.
            let _ = self.visit_physical(root, None, None);
        }
    }

    fn scan_branch(
        &mut self,
        body: &'a [u8],
        count: u16,
        lower: Option<&'a [u8]>,
        upper: Option<&'a [u8]>,
    ) -> Option<&'a [u8]> {
        let count = usize::from(count);
        let mut separators: Vec<&'a [u8]> = Vec::with_capacity(count);
        let mut children: Vec<u64> = Vec::with_capacity(count);

        for index in 0..count {
            let element = PAGE_HEADER_SIZE + index * BRANCH_ELEMENT_SIZE;
            let Some(position) = read_u32(body, element + BRANCH_POS_OFFSET) else {
                self.violation(ViolationKind::MalformedPage, "truncated branch position");
                return None;
            };
            let Some(key_len) = read_u32(body, element + BRANCH_KSIZE_OFFSET) else {
                self.violation(ViolationKind::MalformedPage, "truncated branch key length");
                return None;
            };
            let Some(child) = read_u64(body, element + BRANCH_PGID_OFFSET) else {
                self.violation(ViolationKind::MalformedPage, "truncated branch page id");
                return None;
            };
            let Some(key_start) = element.checked_add(position as usize) else {
                self.violation(
                    ViolationKind::MalformedPage,
                    "branch key position overflows",
                );
                return None;
            };
            let Some(key) = body.get(key_start..key_start.saturating_add(key_len as usize)) else {
                self.violation(ViolationKind::MalformedPage, "branch key extends past page");
                return None;
            };
            if let Some(previous) = separators.last() {
                if key <= *previous {
                    self.violation(
                        ViolationKind::KeysNotIncreasing,
                        format!("branch key {key:?} does not follow {previous:?}"),
                    );
                }
            }
            separators.push(key);
            children.push(child);
        }

        if let Some(first_separator) = separators.first() {
            if let Some(lower_bound) = lower {
                if *first_separator < lower_bound {
                    self.violation(
                        ViolationKind::SeparatorRange,
                        format!(
                            "branch first separator {first_separator:?} is below {lower_bound:?}"
                        ),
                    );
                }
            }
        }
        if let Some(last_separator) = separators.last() {
            if let Some(upper_bound) = upper {
                if *last_separator >= upper_bound {
                    self.violation(
                        ViolationKind::SeparatorRange,
                        format!("branch last separator {last_separator:?} reaches {upper_bound:?}"),
                    );
                }
            }
        }

        let mut first_key: Option<&'a [u8]> = None;
        for (index, child) in children.iter().enumerate() {
            let child_lower = Some(separators[index]);
            let child_upper = separators.get(index + 1).copied().or(upper);
            let child_first = self.visit_physical(*child, child_lower, child_upper);
            if index == 0 {
                first_key = child_first;
            }
            if self.mode == Mode::Strict {
                if let Some(child_first) = child_first {
                    if child_first != separators[index] {
                        self.violation(
                            ViolationKind::SeparatorMismatch,
                            format!(
                                "separator {:?} does not equal child first key {child_first:?}",
                                separators[index]
                            ),
                        );
                    }
                }
            }
        }
        first_key
    }

    fn check_freelist(&mut self, freelist: u64) {
        if freelist == PGID_NO_FREELIST {
            self.no_freelist = true;
            return;
        }
        if freelist == 0 {
            self.violation(
                ViolationKind::PageZeroReference,
                "metadata freelist page id is 0",
            );
            self.no_freelist = true;
            return;
        }
        if freelist < FIRST_DATA_PGID || freelist >= self.high_water {
            self.violation(
                ViolationKind::OutOfRangeReference,
                format!(
                    "freelist page id {freelist} is outside [2, {})",
                    self.high_water
                ),
            );
            self.no_freelist = true;
            return;
        }
        self.freelist_page = Some(freelist);

        let page_size = self.page_size;
        let image = self.image;
        let start = (freelist as usize) * page_size;
        let Some(header) = image.get(start..start + page_size) else {
            self.violation(
                ViolationKind::MalformedPage,
                format!("freelist page {freelist} extends past the image"),
            );
            return;
        };
        let Some(flags) = read_u16(header, PAGE_FLAGS_OFFSET) else {
            self.violation(ViolationKind::MalformedPage, "truncated freelist header");
            return;
        };
        if flags != FREELIST_PAGE_FLAG {
            self.violation(
                ViolationKind::MalformedPage,
                format!("freelist page {freelist} has flags {flags:#06x}"),
            );
            return;
        }
        let Some(count) = read_u16(header, PAGE_COUNT_OFFSET) else {
            self.violation(ViolationKind::MalformedPage, "truncated freelist count");
            return;
        };
        let Some(overflow) = read_u32(header, PAGE_OVERFLOW_OFFSET) else {
            self.violation(ViolationKind::MalformedPage, "truncated freelist overflow");
            return;
        };
        let Some(last) = freelist.checked_add(u64::from(overflow)) else {
            self.violation(
                ViolationKind::OutOfRangeReference,
                "freelist overflow range overflows",
            );
            return;
        };
        if last >= self.high_water {
            self.violation(
                ViolationKind::OutOfRangeReference,
                format!("freelist page {freelist} overflow ends at {last}"),
            );
            return;
        }
        let Some(body) = image.get(start..(last as usize + 1) * page_size) else {
            self.violation(
                ViolationKind::MalformedPage,
                "freelist overflow extends past the image",
            );
            return;
        };

        let (entry_count, ids_start) = if count == PAGE_COUNT_SENTINEL {
            let Some(real) = read_u64(body, PAGE_HEADER_SIZE) else {
                self.violation(
                    ViolationKind::MalformedPage,
                    "truncated extended freelist count",
                );
                return;
            };
            (real, PAGE_HEADER_SIZE + 8)
        } else {
            (u64::from(count), PAGE_HEADER_SIZE)
        };

        for index in 0..entry_count {
            let Some(offset) = usize::try_from(index)
                .ok()
                .and_then(|index| index.checked_mul(8))
                .and_then(|offset| offset.checked_add(ids_start))
            else {
                break;
            };
            let Some(id) = read_u64(body, offset) else {
                self.violation(
                    ViolationKind::MalformedPage,
                    "freelist entry extends past the freelist page",
                );
                break;
            };
            self.record_free(id, freelist);
        }
    }

    fn record_free(&mut self, id: u64, freelist_page: u64) {
        if id == 0 {
            self.violation(
                ViolationKind::PageZeroReference,
                "freelist lists reserved page 0",
            );
            return;
        }
        if id < FIRST_DATA_PGID || id >= self.high_water {
            self.violation(
                ViolationKind::OutOfRangeReference,
                format!("freelist page id {id} is outside [2, {})", self.high_water),
            );
            return;
        }
        if id == freelist_page {
            self.violation(
                ViolationKind::MalformedPage,
                format!("freelist page {freelist_page} lists itself as free"),
            );
            return;
        }
        let index = id as usize;
        if self.reachable[index] {
            self.violation(
                ViolationKind::ReachableFreeOverlap,
                format!("page {id} is reachable and also listed free"),
            );
        }
        self.free[index] = true;
    }

    fn check_leaks(&mut self) {
        if self.no_freelist {
            return;
        }
        let mut id = FIRST_DATA_PGID;
        while id < self.high_water {
            let index = id as usize;
            if Some(id) != self.freelist_page && !self.reachable[index] && !self.free[index] {
                self.violation(
                    ViolationKind::LeakedPage,
                    format!(
                        "page {id} is below high-water {} but neither reachable nor free",
                        self.high_water
                    ),
                );
            }
            id += 1;
        }
    }
}

fn discover_page_size(image: &[u8]) -> Option<usize> {
    let raw = usize::try_from(read_u32(image, PAGE_HEADER_SIZE + META_PAGE_SIZE_OFFSET)?).ok()?;
    if raw < MIN_PAGE_SIZE || !raw.is_power_of_two() {
        return None;
    }
    Some(raw)
}

fn decode_meta(image: &[u8], slot: usize, page_size: usize) -> Option<Meta> {
    let base = slot.checked_mul(page_size)?;
    let header = image.get(base..base.checked_add(PAGE_HEADER_SIZE)?)?;
    if read_u64(header, PAGE_ID_OFFSET)? != slot as u64 {
        return None;
    }
    if read_u16(header, PAGE_FLAGS_OFFSET)? != META_PAGE_FLAG {
        return None;
    }

    let body_start = base.checked_add(PAGE_HEADER_SIZE)?;
    let body = image.get(body_start..body_start.checked_add(META_PAGE_SIZE)?)?;
    if read_u32(body, META_MAGIC_OFFSET)? != MAGIC {
        return None;
    }
    if read_u32(body, META_VERSION_OFFSET)? != VERSION {
        return None;
    }
    if usize::try_from(read_u32(body, META_PAGE_SIZE_OFFSET)?).ok()? != page_size {
        return None;
    }
    let stored = read_u64(body, META_CHECKSUM_OFFSET)?;
    if fnv1a64(body.get(..META_CHECKSUM_OFFSET)?) != stored {
        return None;
    }

    Some(Meta {
        txid: read_u64(body, META_TXID_OFFSET)?,
        root: read_u64(body, META_ROOT_OFFSET)?,
        freelist: read_u64(body, META_FREELIST_OFFSET)?,
        high_water: read_u64(body, META_HIGH_WATER_OFFSET)?,
    })
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn read_u16(buf: &[u8], offset: usize) -> Option<u16> {
    let bytes = buf.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn read_u32(buf: &[u8], offset: usize) -> Option<u32> {
    let bytes = buf.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn read_u64(buf: &[u8], offset: usize) -> Option<u64> {
    let bytes = buf.get(offset..offset.checked_add(8)?)?;
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}
