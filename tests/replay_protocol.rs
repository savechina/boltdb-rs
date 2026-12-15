mod common;

use common::replay::{self, ReplayOp};

#[test]
fn replay_generator_is_deterministic() {
    assert_eq!(replay::generate_ops(7, 40), replay::generate_ops(7, 40));
    assert_ne!(replay::generate_ops(7, 40), replay::generate_ops(8, 40));
    let ops = replay::generate_ops(7, 40);
    for kind in [
        "begin_write",
        "commit",
        "rollback",
        "create_bucket",
        "create_bucket_if_not_exists",
        "delete_bucket",
        "move_bucket",
        "put",
        "delete",
        "get",
        "seek",
        "first",
        "last",
        "next",
        "prev",
        "cursor_delete",
        "for_each",
        "next_sequence",
    ] {
        assert!(
            ops.iter().any(|op| op.kind() == kind),
            "generator omits {kind}"
        );
    }
}

#[test]
fn replay_reducer_returns_minimal_failing_subset() {
    let ops = replay::generate_ops(11, 24);
    let reduced = replay::reduce_ops(&ops, |candidate| {
        candidate
            .iter()
            .any(|op| matches!(op, ReplayOp::NextSequence(_)))
            && candidate.iter().any(|op| matches!(op, ReplayOp::Commit))
    });
    assert_eq!(
        reduced.len(),
        2,
        "reducer must minimize to the two required ops"
    );
    assert!(
        reduced
            .iter()
            .any(|op| matches!(op, ReplayOp::NextSequence(_)))
    );
    assert!(reduced.iter().any(|op| matches!(op, ReplayOp::Commit)));
}

#[test]
fn go_error_classes_match_reference_messages() {
    assert_eq!(
        replay::classify_go_error("bucket not found"),
        "BucketNotFound"
    );
    assert_eq!(
        replay::classify_go_error("bucket already exists"),
        "BucketExists"
    );
    assert_eq!(
        replay::classify_go_error("incompatible value"),
        "IncompatibleValue"
    );
    assert_eq!(replay::classify_go_error("tx closed"), "TxClosed");
}
