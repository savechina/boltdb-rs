use crate::tx::{TxStats, checked_mapped_page_span};

#[kani::proof]
fn mapped_page_span_is_checked() {
    let pgid: u64 = kani::any();
    let page_size = u64::from(kani::any::<u32>());
    let overflow: u32 = kani::any();
    kani::assume(page_size != 0);

    // The largest start and length here fit in 96 and 64 bits respectively.
    let start = u128::from(pgid) * u128::from(page_size);
    let end = start + (u128::from(overflow) + 1) * u128::from(page_size);
    match checked_mapped_page_span(pgid, page_size, overflow) {
        Ok((actual_start, actual_end)) => {
            assert_eq!(u128::from(actual_start), start);
            assert_eq!(u128::from(actual_end), end);
        }
        Err(_) => assert!(end > u128::from(u64::MAX)),
    }
}

#[kani::proof]
fn tx_stats_difference_is_signed() {
    let left: i16 = kani::any();
    let right: i16 = kani::any();
    let left_time: i16 = kani::any();
    let right_time: i16 = kani::any();
    let a = TxStats {
        page_count: left as i64,
        split: left as i64,
        write_time_ns: left_time as i64,
        ..Default::default()
    };
    let b = TxStats {
        page_count: right as i64,
        split: right as i64,
        write_time_ns: right_time as i64,
        ..Default::default()
    };
    let difference = a.difference(&b);
    assert_eq!(difference.page_count, left as i64 - right as i64);
    assert_eq!(difference.split, left as i64 - right as i64);
    assert_eq!(
        difference.write_time_ns,
        left_time as i64 - right_time as i64
    );
}
