//! Verus model of the transaction lifecycle in `src/tx.rs`.
//!
//! The model isolates the observable state machine from I/O: writable/read-only
//! mode, open/closed lifetime, the next txid, whether a successful commit
//! published metadata, and whether an aborted write rolled back. The mirror
//! proves the legal transition outcomes that the production `RawTx` path relies
//! on; `src/formal_pin.rs` exercises the same transitions through the public
//! `DB`/`Tx` API.

#![allow(unused_imports)]
#![allow(dead_code)]
use vstd::prelude::*;

verus! {

pub const TX_READ: u8 = 0;
pub const TX_WRITE: u8 = 1;

/// Abstract transaction state. `txid` is the id exposed by `Tx::id`.
pub struct TxState {
    pub mode: u8,
    pub open: bool,
    pub txid: int,
    pub published: bool,
    pub rolled_back: bool,
}

pub enum TxEvent {
    CommitOk,
    CommitErr,
    Rollback,
    Drop,
}

/// A read-only begin preserves the committed txid.
pub open spec fn begin_read(txid: int) -> TxState {
    TxState { mode: TX_READ, open: true, txid, published: false, rolled_back: false }
}

/// A writable begin increments the committed txid, matching `meta.inc_txid()`.
pub open spec fn begin_write(txid: int) -> TxState {
    TxState {
        mode: TX_WRITE,
        open: true,
        txid: txid + 1,
        published: false,
        rolled_back: false,
    }
}

/// Apply one lifecycle event. A read-only commit error leaves the state open:
/// production returns `TxNotWritable` before closing; the handle is closed by
/// `Drop` after `Tx::commit(self)` consumes it.
pub open spec fn step(state: TxState, event: TxEvent) -> TxState {
    match event {
        TxEvent::CommitOk => {
            if state.open && state.mode == TX_WRITE {
                TxState {
                    mode: state.mode,
                    open: false,
                    txid: state.txid,
                    published: true,
                    rolled_back: false,
                }
            } else {
                state
            }
        },
        TxEvent::CommitErr => {
            if state.open && state.mode == TX_WRITE {
                TxState {
                    mode: state.mode,
                    open: false,
                    txid: state.txid,
                    published: false,
                    rolled_back: true,
                }
            } else {
                state
            }
        },
        TxEvent::Rollback => {
            if !state.open {
                state
            } else {
                TxState {
                    mode: state.mode,
                    open: false,
                    txid: state.txid,
                    published: false,
                    rolled_back: state.mode == TX_WRITE,
                }
            }
        },
        TxEvent::Drop => {
            if !state.open {
                state
            } else {
                TxState {
                    mode: state.mode,
                    open: false,
                    txid: state.txid,
                    published: false,
                    rolled_back: state.mode == TX_WRITE,
                }
            }
        },
    }
}

pub proof fn lemma_read_begin_preserves_txid(txid: int)
    ensures
        begin_read(txid).txid == txid,
{
}

pub proof fn lemma_write_begin_increments_txid(txid: int)
    ensures
        begin_write(txid).txid == txid + 1,
{
}

pub proof fn lemma_commit_ok_closes_and_publishes(state: TxState)
    requires
        state.open,
        state.mode == TX_WRITE,
    ensures
        step(state, TxEvent::CommitOk).open == false,
        step(state, TxEvent::CommitOk).published,
        step(state, TxEvent::CommitOk).rolled_back == false,
        step(state, TxEvent::CommitOk).txid == state.txid,
{
}

pub proof fn lemma_commit_ok_rejects_readonly(state: TxState)
    requires
        state.open,
        state.mode == TX_READ,
    ensures
        step(state, TxEvent::CommitOk) == state,
{
}

pub proof fn lemma_commit_err_closes_writable(state: TxState)
    requires
        state.open,
        state.mode == TX_WRITE,
    ensures
        step(state, TxEvent::CommitErr).open == false,
        step(state, TxEvent::CommitErr).published == false,
        step(state, TxEvent::CommitErr).rolled_back,
        step(state, TxEvent::CommitErr).txid == state.txid,
{
}

pub proof fn lemma_commit_err_keeps_readonly_open(state: TxState)
    requires
        state.open,
        state.mode == TX_READ,
    ensures
        step(state, TxEvent::CommitErr) == state,
{
}

pub proof fn lemma_rollback_closes(state: TxState)
    requires
        state.open,
    ensures
        step(state, TxEvent::Rollback).open == false,
        step(state, TxEvent::Rollback).published == false,
        step(state, TxEvent::Rollback).rolled_back == (state.mode == TX_WRITE),
        step(state, TxEvent::Rollback).txid == state.txid,
{
}

pub proof fn lemma_drop_closes(state: TxState)
    requires
        state.open,
    ensures
        step(state, TxEvent::Drop).open == false,
        step(state, TxEvent::Drop).published == false,
        step(state, TxEvent::Drop).rolled_back == (state.mode == TX_WRITE),
        step(state, TxEvent::Drop).txid == state.txid,
{
}

pub proof fn lemma_closed_is_absorbing_for_rollback(state: TxState)
    requires
        !state.open,
    ensures
        step(state, TxEvent::Rollback) == state,
        step(state, TxEvent::Drop) == state,
{
}

} // verus!
