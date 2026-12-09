//! Trusted-computing-base ledger. Every `#[verifier::external_body]` /
//! `assume_specification` bridge in this crate MUST be listed here with its
//! justification. The base only shrinks: adding an entry requires owner sign-off
//! in the PR description and a matching runtime congruence pin when reachable.
//!
//! | # | Entry (file:lemma/fn) | Kind | Why trusted | Date |
//! |---|-----------------------|------|-------------|------|
//! | — | (none yet)            | —    | —           | —    |

pub fn trusted_base_is_empty() {}
