//! Snapshot-based `Tx::check` diagnostics over one transaction page view.

use std::collections::HashSet;

use crate::Error;
use crate::common::PgId;
use crate::common::bucket::{BUCKET_HEADER_SIZE, InBucket};
use crate::common::meta::Meta;
use crate::common::page::MappedPage;
use crate::common::page::{
    BUCKET_LEAF_FLAG, MappedBranchElement, MappedLeafElement, PAGE_HEADER_SIZE, PageHeader,
};
use crate::common::types::{FIRST_DATA_PGID, PGID_NO_FREELIST};
use crate::tx::{CheckError, CheckOptions, RawTx};

pub(crate) fn run(
    tx: &RawTx<'_>,
    options: CheckOptions,
    override_meta: Option<&Meta>,
) -> Vec<CheckError> {
    let mut checker = Checker {
        tx,
        meta: tx.check_meta(override_meta),
        options,
        errors: Vec::new(),
        freed: HashSet::new(),
        reachable: HashSet::new(),
    };
    checker.run();
    checker.errors
}

/// One materialized raw page image and its validated header for checking.
struct PageBytes {
    /// Raw page bytes including any overflow pages.
    bytes: Vec<u8>,
    /// Validated page header decoded from `bytes`.
    header: PageHeader,
}

/// Mutable state of one consistency-check run over a transaction page view.
struct Checker<'a, 'tx> {
    /// Owning transaction page view.
    tx: &'a RawTx<'tx>,
    /// Metadata generation being checked (transaction meta or commit candidate).
    meta: Meta,
    /// Check options including optional starting page id and renderers.
    options: CheckOptions,
    /// Findings collected in encounter order.
    errors: Vec<CheckError>,
    /// Set of page ids listed by the freelist (free and pending).
    freed: HashSet<PgId>,
    /// Set of page ids found reachable from metas, freelist, and buckets.
    reachable: HashSet<PgId>,
}

impl Checker<'_, '_> {
    fn push(&mut self, page_id: Option<u64>, message: String) {
        self.errors.push(CheckError { page_id, message });
    }

    fn load_page(&mut self, pgid: PgId) -> Option<PageBytes> {
        let bytes = match self.tx.check_page_bytes(pgid) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.push(
                    Some(pgid),
                    format!("page {pgid}: failed to read page: {error}"),
                );
                return None;
            }
        };
        let header = match PageHeader::from_bytes(&bytes) {
            Ok(header) => header,
            Err(error) => {
                self.push(
                    Some(pgid),
                    format!("page {pgid}: invalid page header: {error}"),
                );
                return None;
            }
        };
        Some(PageBytes { bytes, header })
    }

    fn run(&mut self) {
        let free_ids = match self.tx.check_free_ids(&self.meta) {
            Ok(ids) => ids,
            Err(error) => {
                self.push(None, format!("failed to load freelist: {error}"));
                return;
            }
        };
        for id in free_ids {
            if !self.freed.insert(id) {
                self.push(Some(id), format!("page {id}: already freed"));
            }
        }

        self.reachable.insert(0);
        self.reachable.insert(1);
        let freelist_id = self.meta.freelist();
        if freelist_id != PGID_NO_FREELIST {
            if let Some(page) = self.load_page(freelist_id) {
                for index in 0..=page.header.overflow() {
                    self.reachable.insert(freelist_id + index as PgId);
                }
            }
        }

        match self.options.page_id {
            None => {
                let root_page = self.meta.root_bucket().root_page();
                self.recursively_check_bucket(root_page);
                let high_water = self.meta.pgid();
                for id in 0..high_water {
                    if !self.reachable.contains(&id) && !self.freed.contains(&id) {
                        self.push(Some(id), format!("page {id}: unreachable unfreed"));
                    }
                }
            }
            Some(page_id) => {
                let high_water = self.meta.pgid();
                if page_id < FIRST_DATA_PGID || page_id >= high_water {
                    self.push(
                        Some(page_id),
                        format!(
                            "page ID ({page_id}) out of range [{FIRST_DATA_PGID}, {high_water})"
                        ),
                    );
                    return;
                }
                self.recursively_check_page(page_id as PgId);
            }
        }
    }

    fn recursively_check_page(&mut self, page_id: PgId) {
        if !self.check_invariant_properties(page_id) {
            return;
        }
        self.recursively_check_bucket_in_page(page_id);
    }

    fn recursively_check_bucket_in_page(&mut self, page_id: PgId) {
        let Some(page) = self.load_page(page_id) else {
            return;
        };
        if page.header.is_branch_page() {
            let count = usize::from(page.header.count());
            let mut children = Vec::with_capacity(count);
            for index in 0..count {
                match MappedBranchElement::from_page_bytes(&page.bytes, index) {
                    Ok(element) => children.push(element.pgid()),
                    Err(_) => return,
                }
            }
            for child in children {
                self.recursively_check_bucket_in_page(child);
            }
        } else if page.header.is_leaf_page() {
            let count = usize::from(page.header.count());
            let mut bucket_roots = Vec::new();
            for index in 0..count {
                let Ok(element) = MappedLeafElement::from_page_bytes(&page.bytes, index) else {
                    return;
                };
                if !element.is_bucket() {
                    continue;
                }
                let Ok(value) = element.value() else {
                    return;
                };
                if let Ok(header) = InBucket::from_value(value) {
                    if header.root_page() != 0 {
                        bucket_roots.push(header.root_page());
                    }
                }
            }
            for root in bucket_roots {
                self.recursively_check_bucket(root);
            }
        } else {
            self.push(
                Some(page_id),
                format!(
                    "unexpected page type (flags: {:x}) for pgId:{page_id}",
                    page.header.flags().bits()
                ),
            );
        }
    }

    fn recursively_check_bucket(&mut self, root_page: PgId) {
        if root_page == 0 {
            return;
        }
        if !self.check_invariant_properties(root_page) {
            return;
        }
        let mut child_roots = Vec::new();
        self.collect_bucket_roots(root_page, &mut child_roots);
        for root in child_roots {
            self.recursively_check_bucket(root);
        }
    }

    fn collect_bucket_roots(&mut self, page_id: PgId, output: &mut Vec<PgId>) {
        let Some(page) = self.load_page(page_id) else {
            return;
        };
        if page.header.is_branch_page() {
            let count = usize::from(page.header.count());
            let mut children = Vec::with_capacity(count);
            for index in 0..count {
                match MappedBranchElement::from_page_bytes(&page.bytes, index) {
                    Ok(element) => children.push(element.pgid()),
                    Err(_) => return,
                }
            }
            for child in children {
                self.collect_bucket_roots(child, output);
            }
        } else if page.header.is_leaf_page() {
            let count = usize::from(page.header.count());
            for index in 0..count {
                let Ok(element) = MappedLeafElement::from_page_bytes(&page.bytes, index) else {
                    return;
                };
                if !element.is_bucket() {
                    continue;
                }
                let Ok(value) = element.value() else {
                    return;
                };
                if let Ok(header) = InBucket::from_value(value) {
                    if header.root_page() != 0 {
                        output.push(header.root_page());
                    }
                }
            }
        }
    }

    // Only follow links in the later recursive passes once the graph is
    // known to be acyclic and its elements have been decoded successfully.
    fn check_invariant_properties(&mut self, page_id: PgId) -> bool {
        if !self.walk_pages_for_reachability(page_id, &mut Vec::new()) {
            return false;
        }
        self.recursively_check_page_key_order(page_id, None, None, &mut Vec::new());
        true
    }

    fn walk_pages_for_reachability(&mut self, page_id: PgId, stack: &mut Vec<PgId>) -> bool {
        let Some(page) = self.load_page(page_id) else {
            return false;
        };
        if page.header.id() != page_id {
            self.push(
                Some(page_id),
                format!("page {page_id}: unexpected page id {}", page.header.id()),
            );
            return false;
        }
        stack.push(page_id);
        let repeated = self.reachable.contains(&page_id);
        self.verify_page_reachable(&page, stack);
        let valid = !repeated && self.check_elements(&page, stack);
        stack.pop();
        valid
    }

    fn check_elements(&mut self, page: &PageBytes, stack: &mut Vec<PgId>) -> bool {
        let id = page.header.id();
        for index in 0..usize::from(page.header.count()) {
            let result = if page.header.is_branch_page() {
                MappedBranchElement::from_page_bytes(&page.bytes, index).and_then(|element| {
                    if element.key()?.is_empty() {
                        return Err(Error::Invalid);
                    }
                    Ok(Some(element.pgid()))
                })
            } else if page.header.is_leaf_page() {
                check_leaf_record(&page.bytes, index, false).map(|()| None)
            } else {
                return false;
            };
            match result {
                Ok(Some(child)) => {
                    if !self.walk_pages_for_reachability(child, stack) {
                        return false;
                    }
                }
                Ok(None) => (),
                Err(error) => {
                    self.push(
                        Some(id),
                        format!("page {id}: invalid element {index}: {error}"),
                    );
                    return false;
                }
            }
        }
        true
    }

    fn verify_page_reachable(&mut self, page: &PageBytes, stack: &[PgId]) {
        let id = page.header.id();
        let high_water = self.meta.pgid();
        if id > high_water {
            self.push(
                Some(id),
                format!(
                    "page {id}: out of bounds: {high_water} (stack: {})",
                    format_stack(stack)
                ),
            );
        }
        for index in 0..=page.header.overflow() {
            let page_id = id + index as PgId;
            if self.reachable.contains(&page_id) {
                self.push(
                    Some(page_id),
                    format!(
                        "page {page_id}: multiple references (stack: {})",
                        format_stack(stack)
                    ),
                );
            }
            self.reachable.insert(page_id);
        }
        if self.freed.contains(&id) {
            self.push(Some(id), format!("page {id}: reachable freed"));
        } else if !page.header.is_branch_page() && !page.header.is_leaf_page() {
            self.push(
                Some(id),
                format!(
                    "page {id}: invalid type: {} (stack: {})",
                    page.header.typ(),
                    format_stack(stack)
                ),
            );
        }
    }

    fn recursively_check_page_key_order(
        &mut self,
        page_id: PgId,
        min_key_closed: Option<Vec<u8>>,
        max_key_open: Option<Vec<u8>>,
        pages_stack: &mut Vec<PgId>,
    ) -> Option<Vec<u8>> {
        let page = self.load_page(page_id)?;
        pages_stack.push(page_id);
        let result = if page.header.is_branch_page() {
            let count = usize::from(page.header.count());
            let mut running_min = min_key_closed.clone();
            let mut max_key_in_subtree = None;
            for index in 0..count {
                let Ok(element) = MappedBranchElement::from_page_bytes(&page.bytes, index) else {
                    break;
                };
                let Ok(key) = element.key() else {
                    break;
                };
                let key = key.to_vec();
                self.verify_key_order(
                    element.pgid(),
                    "branch",
                    index,
                    &key,
                    running_min.as_deref(),
                    max_key_open.as_deref(),
                    pages_stack,
                );
                let next_key = if index + 1 < count {
                    MappedBranchElement::from_page_bytes(&page.bytes, index + 1)
                        .ok()
                        .and_then(|next| next.key().ok().map(ToOwned::to_owned))
                } else {
                    max_key_open.clone()
                };
                max_key_in_subtree = self.recursively_check_page_key_order(
                    element.pgid(),
                    Some(key),
                    next_key,
                    pages_stack,
                );
                running_min = max_key_in_subtree.clone();
            }
            max_key_in_subtree
        } else if page.header.is_leaf_page() {
            let count = usize::from(page.header.count());
            let mut running_min = min_key_closed.clone();
            let mut last_key = None;
            for index in 0..count {
                let Ok(element) = MappedLeafElement::from_page_bytes(&page.bytes, index) else {
                    break;
                };
                let Ok(key) = element.key() else {
                    break;
                };
                let key = key.to_vec();
                self.verify_key_order(
                    page_id,
                    "leaf",
                    index,
                    &key,
                    running_min.as_deref(),
                    max_key_open.as_deref(),
                    pages_stack,
                );
                running_min = Some(key.clone());
                last_key = Some(key);
            }
            if count > 0 { last_key } else { None }
        } else {
            self.push(
                Some(page_id),
                format!(
                    "unexpected page type (flags: {:x}) for pgId:{page_id}",
                    page.header.flags().bits()
                ),
            );
            None
        };
        pages_stack.pop();
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn verify_key_order(
        &mut self,
        page_id: PgId,
        page_type: &str,
        index: usize,
        key: &[u8],
        previous_key: Option<&[u8]>,
        max_key_open: Option<&[u8]>,
        pages_stack: &[PgId],
    ) {
        let render = self.options.key_to_string;
        let stack = format_stack(pages_stack);
        if index == 0 && previous_key.is_some_and(|previous| previous > key) {
            let previous = previous_key.unwrap_or(&[]);
            self.push(
                Some(page_id),
                format!(
                    "the first key[{index}]=(hex){} on {page_type} page({page_id}) needs to be >= the key in the ancestor ({}). Stack: {stack}",
                    render(key),
                    render(previous)
                ),
            );
        }
        if index > 0 {
            let previous = previous_key.unwrap_or(&[]);
            match previous.cmp(key) {
                std::cmp::Ordering::Greater => self.push(
                    Some(page_id),
                    format!(
                        "key[{index}]=(hex){} on {page_type} page({page_id}) needs to be > (found <) than previous element (hex){}. Stack: {stack}",
                        render(key),
                        render(previous)
                    ),
                ),
                std::cmp::Ordering::Equal => self.push(
                    Some(page_id),
                    format!(
                        "key[{index}]=(hex){} on {page_type} page({page_id}) needs to be > (found =) than previous element (hex){}. Stack: {stack}",
                        render(key),
                        render(previous)
                    ),
                ),
                std::cmp::Ordering::Less => {}
            }
        }
        if let Some(max_key) = max_key_open {
            if key >= max_key {
                let previous = previous_key.unwrap_or(&[]);
                self.push(
                    Some(page_id),
                    format!(
                        "key[{index}]=(hex){} on {page_type} page({page_id}) needs to be < than key of the next element in ancestor (hex){}. Pages stack: {stack}",
                        render(key),
                        render(previous)
                    ),
                );
            }
        }
    }
}

// An inline bucket has one leaf and cannot contain another bucket.
fn check_leaf_record(bytes: &[u8], index: usize, inline: bool) -> crate::Result<()> {
    let element = MappedLeafElement::from_page_bytes(bytes, index)?;
    if element.key()?.is_empty() {
        return Err(Error::Invalid);
    }
    let value = element.value()?;
    if element.is_bucket() {
        if inline {
            return Err(Error::Invalid);
        }
        if InBucket::from_value(value)?.root_page() == 0 {
            let bytes = value.get(BUCKET_HEADER_SIZE..).ok_or(Error::Invalid)?;
            let page = MappedPage::from_node_bytes(bytes, 0)?;
            if !page.header().is_leaf_page() || page.header().overflow() != 0 {
                return Err(Error::Invalid);
            }
            for slot in 0..usize::from(page.header().count()) {
                check_leaf_record(bytes, slot, true)?;
            }
        }
    }
    Ok(())
}

fn format_stack(stack: &[PgId]) -> String {
    let mut output = String::from("[");
    for (index, page_id) in stack.iter().enumerate() {
        if index > 0 {
            output.push(' ');
        }
        output.push_str(&page_id.to_string());
    }
    output.push(']');
    output
}

const _: () = ::core::assert!(PAGE_HEADER_SIZE == 16);
const _: () = ::core::assert!(BUCKET_LEAF_FLAG == 0x01);
