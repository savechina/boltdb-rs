# Changelog

All notable changes to this project are documented in this file. The format is
based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- Pre-beta embedded key-value foundation compatible with the pinned etcd-io/bbolt
  v1.4.0 standard-engine surface, including transactions, nested buckets,
  ordered cursors, sequences, statistics, and copy/write-to workflows.
- Byte-compatible persistent format, recovery, and deterministic verification
  harnesses.

### Compatibility boundary

- The compatibility claim is limited to the pinned bbolt v1.4.0 standard-engine
  surface; administrative, diagnostic, surgery, compaction, command-line,
  deep-inspection, page-level, repair, and pluggable-logging workflows are
  intentionally excluded.
- Bounded workload deviations and the writable-transaction staged statistics
  boundary are recorded in the parity matrix and API contract.
