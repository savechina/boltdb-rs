use std::io;

use boltdb::Error;

#[test]
fn every_public_error_variant_has_an_actionable_message() {
    let cases: &[(Error, &str)] = &[
        (Error::Io(io::Error::other("injected")), "injected"),
        (Error::DatabaseNotOpen, "database not open"),
        (Error::Invalid, "invalid database"),
        (Error::InvalidMapping, "database isn't correctly mapped"),
        (Error::VersionMismatch, "version mismatch"),
        (Error::Checksum, "checksum error"),
        (Error::Timeout, "timeout"),
        (Error::TxNotWritable, "tx not writable"),
        (Error::TxClosed, "tx closed"),
        (Error::FreePagesNotLoaded, "free pages are not pre-loaded"),
        (Error::DatabaseReadOnly, "database is in read-only mode"),
        (Error::BucketNotFound, "bucket not found"),
        (Error::BucketExists, "bucket already exists"),
        (Error::BucketNameRequired, "bucket name required"),
        (Error::KeyRequired, "key required"),
        (Error::KeyTooLarge, "key too large"),
        (Error::ValueTooLarge, "value too large"),
        (Error::IncompatibleValue, "incompatible value"),
        (
            Error::SameBuckets,
            "the source and target are the same bucket",
        ),
        (
            Error::CheckFailed("page 1: corrupt".to_owned()),
            "check fail: page 1: corrupt",
        ),
        (
            Error::DifferentDB,
            "the source and target buckets are in different database files",
        ),
        (Error::UnsupportedPlatform, "unsupported platform option"),
    ];

    for (error, expected) in cases {
        assert_eq!(
            &error.to_string(),
            expected,
            "unexpected display: {error:?}"
        );
        assert!(
            !error.to_string().trim().is_empty(),
            "error display must be actionable: {error:?}"
        );
    }
}

#[test]
fn dead_error_variants_are_absent_from_the_public_contract() {
    let source = include_str!("../src/errors.rs");
    assert!(
        !source.contains("ResizeFail"),
        "ResizeFail is not produced by the pinned v1.4.0 surface; remove it instead of keeping dead public API"
    );
}
