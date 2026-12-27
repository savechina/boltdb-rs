# Security Policy

## Supported versions

The current release is 0.0.1 (pre-beta). Security fixes target the current development line
and are tracked under Unreleased in CHANGELOG.md until publication.

CI runs `cargo audit --deny unsound --file Cargo.lock` and repeats the
check for `fuzz/Cargo.lock` and a fresh packaged consumer lockfile.
Downstream applications should audit their own lockfiles because they resolve dependencies independently.

## Reporting a vulnerability

Please do not open a public issue for a suspected vulnerability. Report it
privately through GitHub Security Advisories at
<https://github.com/savechina/boltdb-rs/security/advisories/new>.

Include the affected version or commit, a minimal reproduction, the impact, and
any proposed mitigation. We aim to acknowledge reports within 7 days and will
coordinate disclosure after a fix is available.
