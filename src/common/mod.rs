//! Shared durable-format primitives: page/meta/bucket-header/node-entry codecs and types.
//! All access goes through the checked codecs; no raw-pointer loaders.

pub(crate) mod bucket;
pub(crate) mod inode;
pub(crate) mod meta;
pub(crate) mod page;
pub(crate) mod types;

pub(crate) use self::types::PgId;
pub(crate) use self::types::TxId;
