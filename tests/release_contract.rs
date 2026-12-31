#![cfg(unix)]

#[path = "common/report.rs"]
mod report;

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn find_tool(name: &str) -> PathBuf {
    let output = Command::new("sh")
        .args(["-c", &format!("command -v {name}")])
        .output()
        .expect("locate tool");
    assert!(output.status.success(), "required tool not on PATH: {name}");
    PathBuf::from(String::from_utf8(output.stdout).expect("tool path").trim())
}

// The release gate runs again after the bump. Reconstruct the starting
// version in the temporary repository only. Leave all guarded code and
// evidence intact so stale reports still block publication.
fn seed_release_version(root: &Path) {
    let current = env!("CARGO_PKG_VERSION");
    if current == "0.0.1" {
        return;
    }
    for rel in [
        "Cargo.toml",
        "Cargo.lock",
        "fuzz/Cargo.lock",
        "README.md",
        "SECURITY.md",
        "docs/getting-started.md",
        "docs/src/introduction.md",
        "docs/src/getting-started.md",
        "docs/src/diagnostics.md",
    ] {
        let path = root.join(rel);
        let text = fs::read_to_string(&path).unwrap();
        let restored = match rel {
            "Cargo.toml" => text.replacen(
                &format!(r#"version = "{current}""#),
                r#"version = "0.0.1""#,
                1,
            ),
            "Cargo.lock" | "fuzz/Cargo.lock" => text.replacen(
                &format!("name = \"boltdb-rs\"\nversion = \"{current}\""),
                "name = \"boltdb-rs\"\nversion = \"0.0.1\"",
                1,
            ),
            _ => text.replace(current, "0.0.1"),
        };
        assert_ne!(text, restored, "missing version reference in {rel}");
        fs::write(path, restored).unwrap();
    }
    let path = root.join("CHANGELOG.md");
    let text = fs::read_to_string(&path).unwrap();
    let heading = format!("## [{current}] - ");
    if let Some(line) = text.lines().find(|line| line.starts_with(&heading)) {
        fs::write(path, text.replacen(line, "", 1)).unwrap();
    }
}

fn copy_tracked_tree(dest: &Path) {
    let output = Command::new("git")
        .args([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ])
        .current_dir(repo_root())
        .output()
        .expect("git ls-files");
    assert!(output.status.success(), "git ls-files failed");
    for entry in output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|e| !e.is_empty())
    {
        let rel = std::str::from_utf8(entry).expect("tracked path is UTF-8");
        let src = repo_root().join(rel);
        let dst = dest.join(rel);
        if !src.is_file() {
            continue;
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|error| {
                panic!("create {}: {error}", parent.display());
            });
        }
        // Untracked entries can be transient tooling artifacts (rustc rmeta
        // temp files) that vanish mid-copy; skip them, as the is_file probe does.
        if let Err(error) = fs::copy(&src, &dst) {
            if error.kind() != std::io::ErrorKind::NotFound {
                panic!("copy {rel}: {error}");
            }
            continue;
        }
        let mode = match fs::metadata(&src) {
            Ok(metadata) => metadata.permissions(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => panic!("read metadata {rel}: {error}"),
        };
        fs::set_permissions(&dst, mode).expect("copy permissions");
    }
}

fn write_executable(path: &Path, contents: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, contents).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("set executable bit");
}

fn sha256_prefixed(path: &Path) -> String {
    let output = Command::new("python3")
        .args([
            "-c",
            "import hashlib,sys;print('sha256:'+hashlib.sha256(open(sys.argv[1],'rb').read()).hexdigest())",
        ])
        .arg(path)
        .output()
        .expect("hash file");
    assert!(output.status.success(), "python3 sha256 failed");
    String::from_utf8(output.stdout)
        .expect("hash output")
        .trim()
        .to_owned()
}

struct ReleaseRepo {
    dir: TempDir,
    root: PathBuf,
    origin: PathBuf,
    bin: PathBuf,
    state: PathBuf,
    log: PathBuf,
    real_git: PathBuf,
    real_cargo: PathBuf,
}

impl ReleaseRepo {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("work");
        let origin = dir.path().join("origin.git");
        let bin = dir.path().join("bin");
        let state = dir.path().join("state");
        fs::create_dir_all(&root).expect("create work dir");
        fs::create_dir_all(&bin).expect("create bin dir");
        fs::create_dir_all(&state).expect("create state dir");
        let log = dir.path().join("stub.log");
        fs::write(&log, "").expect("create stub log");

        let real_git = find_tool("git");
        let real_cargo = find_tool("cargo");
        copy_tracked_tree(&root);
        seed_release_version(&root);

        let git = |args: &[&str]| {
            let output = Command::new(&real_git)
                .args(args)
                .current_dir(&root)
                .output()
                .expect("git setup");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        git(&["init", "-q"]);
        // Resolve historical weekly evidence without adding fixture ancestors.
        let objects = Command::new(&real_git)
            .args([
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "objects",
            ])
            .current_dir(repo_root())
            .output()
            .expect("locate source object database");
        assert!(objects.status.success());
        fs::write(root.join(".git/objects/info/alternates"), objects.stdout)
            .expect("share read-only access to historical objects");
        git(&["symbolic-ref", "HEAD", "refs/heads/master"]);
        for (key, value) in [
            ("user.name", "Release Test"),
            ("user.email", "release-test@example.com"),
            ("commit.gpgsign", "false"),
            ("tag.gpgsign", "false"),
        ] {
            git(&["config", key, value]);
        }
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "chore: test fixture"]);

        let output = Command::new(&real_git)
            .args(["init", "-q", "--bare"])
            .arg(&origin)
            .output()
            .expect("git init --bare");
        assert!(output.status.success(), "git init --bare failed");
        git(&[
            "remote",
            "add",
            "origin",
            origin.to_str().expect("origin path"),
        ]);
        git(&["push", "-q", "-u", "origin", "master"]);

        let repo = Self {
            dir,
            root,
            origin,
            bin,
            state,
            log,
            real_git,
            real_cargo,
        };
        repo.install_stubs();
        repo
    }

    fn install_stubs(&self) {
        write_executable(
            &self.bin.join("curl"),
            r#"#!/usr/bin/env bash
if [[ "$*" == *github.com* ]]; then
  echo "unexpected source download during version bump" >&2
  exit 1
fi
case "${RELEASE_TEST_INDEX:-absent}" in
  absent) echo 404 ;;
  unknown) exit 7 ;;
  *) printf '{"name":"boltdb-rs","vers":"0.0.2","cksum":"%s"}\n' "$RELEASE_TEST_INDEX" > "$2"; echo 200 ;;
esac
"#,
        );
        write_executable(
            &self.bin.join("cargo"),
            r#"#!/usr/bin/env bash
if [[ "${1:-}" == "--version" ]]; then
  exec "$RELEASE_TEST_REAL_CARGO" --version
fi
echo "cargo $*" >> "$RELEASE_TEST_STUB_LOG"
if [[ "${1:-}" == "package" ]]; then
  mkdir -p "$CARGO_TARGET_DIR/package"
  printf abc > "$CARGO_TARGET_DIR/package/boltdb-rs-0.0.2.crate"
fi
if [[ "${1:-}" == "publish" ]]; then
  if [[ -n "${RELEASE_TEST_FAIL_PUBLISH_ONCE:-}" && ! -f "$RELEASE_TEST_STATE/publish-failed" ]]; then
    : > "$RELEASE_TEST_STATE/publish-failed"
    echo "error: simulated publish failure" >&2
    exit 1
  fi
fi
exit 0
"#,
        );
        write_executable(
            &self.bin.join("git"),
            r#"#!/usr/bin/env bash
echo "git $*" >> "$RELEASE_TEST_STUB_LOG"
if [[ "${1:-}" == "push" && -n "${RELEASE_TEST_FAIL_PUSH_ONCE:-}" && ! -f "$RELEASE_TEST_STATE/push-failed" ]]; then
  : > "$RELEASE_TEST_STATE/push-failed"
  echo "error: simulated push failure" >&2
  exit 1
fi
exec "$RELEASE_TEST_REAL_GIT" "$@"
"#,
        );
        write_executable(
            &self.bin.join("gh"),
            r#"#!/usr/bin/env bash
echo "gh $*" >> "$RELEASE_TEST_STUB_LOG"
case "${1:-}:${2:-}" in
  auth:status) exit 0 ;;
  run:list)
    if [[ -n "${RELEASE_TEST_NO_CANDIDATE:-}" ]]; then echo '[]'; exit 0; fi
    printf '[{"headSha":"%s","databaseId":123,"conclusion":"success"}]\n' "$(git rev-list --max-parents=0 HEAD)"
    exit 0 ;;
  run:view)
    printf '{"headSha":"%s","jobs":[{"name":"candidate-qualification","conclusion":"success"}]}\n' "$(git rev-list --max-parents=0 HEAD)"
    exit 0 ;;
  release:view)
    if [[ -f "$RELEASE_TEST_STATE/release-created" ]]; then exit 0; else exit 1; fi ;;
  release:create)
    if [[ -n "${RELEASE_TEST_FAIL_RELEASE_ONCE:-}" && ! -f "$RELEASE_TEST_STATE/release-failed" ]]; then
      : > "$RELEASE_TEST_STATE/release-failed"
      echo "error: simulated gh release create failure" >&2
      exit 1
    fi
    shift 2
    prev=""
    for arg in "$@"; do
      if [[ "$prev" == "--notes-file" ]]; then
        cp "$arg" "$RELEASE_TEST_STATE/release-notes.txt"
      fi
      prev="$arg"
    done
    : > "$RELEASE_TEST_STATE/release-created"
    exit 0 ;;
esac
exit 0
"#,
        );
    }

    fn base_command(&self, args: &[&str]) -> Command {
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut command = Command::new("bash");
        command
            .arg(self.root.join("scripts/release.sh"))
            .args(args)
            .current_dir(&self.root)
            .env("PATH", path)
            .env("CARGO_REGISTRY_TOKEN", "dummy")
            .env("RELEASE_TEST_REAL_GIT", &self.real_git)
            .env("RELEASE_TEST_REAL_CARGO", &self.real_cargo)
            .env("RELEASE_TEST_STUB_LOG", &self.log)
            .env("BBOLT_ROOT", &self.root)
            .env("RELEASE_TEST_STATE", &self.state)
            .env("TMPDIR", self.dir.path());
        // A version-only refresh must work without a checkout or download.
        command.env_remove("BBOLT_SRC_DIR");
        command
    }

    fn command(&self, args: &[&str]) -> Output {
        self.command_with_env(args, &[])
    }

    fn command_with_env(&self, args: &[&str], extra: &[(&str, &str)]) -> Output {
        let mut command = self.base_command(args);
        for (key, value) in extra {
            command.env(key, value);
        }
        command.output().expect("run scripts/release.sh")
    }

    fn run_git(&self, args: &[&str]) -> String {
        let output = Command::new(&self.real_git)
            .args(args)
            .current_dir(&self.root)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("git output")
            .trim()
            .to_owned()
    }

    fn run_git_dir(&self, git_dir: &Path, args: &[&str]) -> String {
        let output = Command::new(&self.real_git)
            .arg("--git-dir")
            .arg(git_dir)
            .args(args)
            .output()
            .expect("run bare git");
        assert!(
            output.status.success(),
            "git --git-dir {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("git output")
            .trim()
            .to_owned()
    }

    fn log_text(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.root.join(rel))
            .unwrap_or_else(|error| panic!("read {rel}: {error}"))
    }
}

#[test]
fn release_help_and_invalid_arguments_fail_cleanly() {
    let repo = ReleaseRepo::new();

    let help = repo.command(&["--help"]);
    assert!(help.status.success(), "--help must exit 0");
    assert!(stdout(&help).contains("usage:"));
    assert!(stdout(&help).contains("--finish"));

    for args in [
        vec![],
        vec!["--version"],
        vec!["--bump"],
        vec!["--finish"],
        vec!["--bump", "patch", "--version", "1.0.0"],
        vec!["--finish", "v0.0.2", "--bump", "patch"],
        vec!["--bump", "medium"],
        vec!["--version", "1.2"],
        vec!["--finish", "v1.2"],
        vec!["--unknown"],
    ] {
        let output = repo.command(&args);
        assert_eq!(output.status.code(), Some(2), "args {args:?} must exit 2");
        assert!(
            stderr(&output).contains("error:"),
            "args {args:?} must print an error: {}",
            stderr(&output)
        );
    }

    let not_greater = repo.command(&["--version", "0.0.1", "--dry-run"]);
    assert_eq!(not_greater.status.code(), Some(1));
    assert!(stderr(&not_greater).contains("must be greater than"));

    let wrong_head = repo.command(&["--finish", "v0.0.1"]);
    assert_eq!(wrong_head.status.code(), Some(1));
    assert!(stderr(&wrong_head).contains("--finish expects HEAD"));

    let finish_untagged = repo.command(&["--finish", "v0.0.2"]);
    assert_eq!(finish_untagged.status.code(), Some(1));
    assert!(stderr(&finish_untagged).contains("Cargo.toml is at 0.0.1"));

    repo.run_git(&["commit", "--allow-empty", "-qm", "chore(release): v0.0.1"]);
    repo.run_git(&["tag", "-a", "v0.0.1", "-m", "legacy"]);
    let below_floor = repo.command(&["--finish", "v0.0.1", "--dry-run"]);
    assert_eq!(below_floor.status.code(), Some(1));
    assert!(stderr(&below_floor).contains("minimum release is 0.0.2"));

    let log = repo.log_text();
    assert!(
        !log.lines().any(|line| line.starts_with("cargo ")),
        "unexpected cargo call: {log}"
    );
    assert!(
        !log.lines().any(|line| line.starts_with("gh ")),
        "unexpected gh call: {log}"
    );
}

#[test]
fn release_dry_run_reports_bump_versions_without_changes() {
    let repo = ReleaseRepo::new();
    let head_before = repo.run_git(&["rev-parse", "HEAD"]);

    for (level, expected) in [("patch", "0.0.2"), ("minor", "0.1.0"), ("major", "1.0.0")] {
        let output = repo.command(&["--version", level, "--dry-run"]);
        assert!(
            output.status.success(),
            "--version {level} --dry-run failed: {}",
            stderr(&output)
        );
        let text = stdout(&output);
        assert!(
            text.contains(&format!("release v{expected} (current 0.0.1)")),
            "{text}"
        );
        assert!(text.contains("[dry-run] no changes made"), "{text}");
    }

    let bump = repo.command(&["--bump", "minor", "--dry-run"]);
    assert!(bump.status.success());
    assert!(stdout(&bump).contains("release v0.1.0 (current 0.0.1)"));

    let explicit = repo.command(&["--version", "2.3.4", "--dry-run"]);
    assert!(explicit.status.success());
    assert!(stdout(&explicit).contains("release v2.3.4 (current 0.0.1)"));
    assert!(
        stdout(&explicit).contains("CI candidate qualification: required"),
        "{}",
        stdout(&explicit)
    );
    let local = repo.command(&["--version", "0.0.2", "--dry-run", "--local"]);
    assert!(local.status.success(), "{}", stderr(&local));
    let local_plan = stdout(&local);
    assert!(
        local_plan.contains("CI candidate qualification: skipped, --local"),
        "{local_plan}"
    );
    assert!(
        local_plan.contains("run gates: fmt --check, clippy"),
        "--local must still plan every local gate:\n{local_plan}"
    );

    assert_eq!(repo.run_git(&["rev-parse", "HEAD"]), head_before);
    assert_eq!(repo.run_git(&["status", "--porcelain"]), "");
    assert_eq!(repo.run_git(&["tag", "--list"]), "");
}

#[test]
fn release_bump_commit_tag_notes_and_errors() {
    let repo = ReleaseRepo::new();
    let blocked =
        repo.command_with_env(&["--bump", "patch"], &[("RELEASE_TEST_NO_CANDIDATE", "1")]);
    assert!(!blocked.status.success());
    assert!(stderr(&blocked).contains("candidate qualification"));
    assert_eq!(repo.run_git(&["rev-list", "--count", "HEAD"]), "1");
    let output = repo.command(&["--bump", "patch"]);
    assert!(
        output.status.success(),
        "release run failed:\nstdout:\n{}\nstderr:\n{}",
        stdout(&output),
        stderr(&output)
    );

    let subjects = repo.run_git(&["log", "--format=%s", "-n", "3"]);
    assert_eq!(
        subjects.lines().collect::<Vec<_>>(),
        vec![
            "chore: refresh verification evidence",
            "chore(release): v0.0.2",
            "chore: test fixture",
        ]
    );
    let head = repo.run_git(&["rev-parse", "HEAD"]);
    let bump_commit = repo.run_git(&["rev-parse", "HEAD~1"]);
    assert_eq!(repo.run_git(&["cat-file", "-t", "v0.0.2"]), "tag");
    assert_eq!(repo.run_git(&["rev-parse", "v0.0.2^{commit}"]), head);
    assert_eq!(
        repo.run_git_dir(&repo.origin, &["rev-parse", "refs/heads/master"]),
        head
    );
    assert_eq!(
        repo.run_git_dir(&repo.origin, &["rev-parse", "refs/tags/v0.0.2^{commit}"]),
        head
    );

    let manifest = repo.read("Cargo.toml");
    assert!(manifest.contains("\nversion = \"0.0.2\"\n"));
    assert!(!manifest.contains("version = \"0.0.1\""));
    for file in ["Cargo.lock", "fuzz/Cargo.lock"] {
        let lock = repo.read(file);
        assert!(lock.contains("name = \"boltdb-rs\"\nversion = \"0.0.2\""));
    }
    for file in [
        "README.md",
        "SECURITY.md",
        "docs/getting-started.md",
        "docs/src/introduction.md",
        "docs/src/getting-started.md",
        "docs/src/diagnostics.md",
    ] {
        let text = repo.read(file);
        assert!(text.contains("0.0.2"), "{file} lacks the bumped version");
        assert!(!text.contains("0.0.1"), "{file} still has the old version");
    }

    let changelog = repo.read("CHANGELOG.md");
    assert!(
        changelog.contains("## [Unreleased]\n\n## [0.0.2] - "),
        "CHANGELOG roll missing:\n{changelog}"
    );
    assert!(changelog.contains("Pre-beta embedded key-value foundation"));

    let evidence_manifest: Value =
        serde_json::from_str(&repo.read("verify/evidence/manifest.json")).expect("parse manifest");
    assert_eq!(
        evidence_manifest["package"]["revision"],
        bump_commit.as_str()
    );
    let report = report::read(&repo.root);
    assert_eq!(report["package"]["revision"], bump_commit.as_str());
    assert_eq!(
        report["inputs"]["manifest_sha256"],
        sha256_prefixed(&repo.root.join("verify/evidence/manifest.json")).as_str()
    );

    let log = repo.log_text();
    assert!(log.contains("cargo --locked publish --dry-run"));
    assert!(
        log.lines().any(|line| line == "cargo nextest run"),
        "default gates must run:\n{log}"
    );
    assert!(
        log.lines()
            .any(|line| line == "cargo nextest run --features surgery"),
        "surgery gates must run:\n{log}"
    );
    assert!(
        log.contains("cargo publish --locked"),
        "publish must run:\n{log}"
    );
    assert!(
        log.contains("gh release create v0.0.2 --verify-tag --title v0.0.2 --notes-file"),
        "GitHub release must be created:\n{log}"
    );

    let notes =
        fs::read_to_string(repo.state.join("release-notes.txt")).expect("capture release notes");
    assert!(!notes.trim().is_empty(), "release notes must be non-empty");
    assert!(notes.contains("Pre-beta embedded key-value foundation"));
    assert!(
        !notes.contains("## [Unreleased]"),
        "notes leak Unreleased heading:\n{notes}"
    );
    assert!(
        !notes.contains("## [0.0.2]"),
        "notes leak version heading:\n{notes}"
    );
}

#[test]
fn release_preflight_fails_closed_when_origin_is_unreachable_or_tag_exists() {
    let repo = ReleaseRepo::new();
    let missing = repo.dir.path().join("missing-origin.git");
    repo.run_git(&[
        "remote",
        "set-url",
        "origin",
        missing.to_str().expect("missing path"),
    ]);

    let output = repo.command(&["--bump", "patch"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "unreachable origin must exit 1: {}",
        stderr(&output)
    );
    assert!(
        stderr(&output).contains("could not query origin for tag v0.0.2"),
        "{}",
        stderr(&output)
    );
    assert_eq!(repo.run_git(&["status", "--porcelain"]), "");
    assert_eq!(repo.run_git(&["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(repo.run_git(&["tag", "--list"]), "");
    assert!(!repo.log_text().contains("cargo publish"));

    let dry = repo.command(&["--bump", "patch", "--dry-run"]);
    assert_eq!(dry.status.code(), Some(1));
    assert!(stderr(&dry).contains("could not query origin for tag v0.0.2"));

    let repo = ReleaseRepo::new();
    repo.run_git(&["tag", "-a", "v0.0.2", "-m", "v0.0.2"]);
    repo.run_git(&["push", "-q", "origin", "refs/tags/v0.0.2"]);
    repo.run_git(&["tag", "-d", "v0.0.2"]);
    let existing = repo.command(&["--bump", "patch", "--dry-run"]);
    assert_eq!(existing.status.code(), Some(1));
    assert!(
        stderr(&existing).contains("remote tag v0.0.2 already exists on origin"),
        "{}",
        stderr(&existing)
    );
    assert_eq!(repo.run_git(&["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn release_local_publishes_from_local_gates_without_candidate_qualification() {
    let repo = ReleaseRepo::new();
    // Without --local this host stays blocked (see the bump test above);
    // --local is the explicit operator decision to rely on the local gates.
    let output = repo.command_with_env(
        &["--bump", "patch", "--local"],
        &[("RELEASE_TEST_NO_CANDIDATE", "1")],
    );
    assert!(
        output.status.success(),
        "--local release failed:\nstdout:\n{}\nstderr:\n{}",
        stdout(&output),
        stderr(&output)
    );
    assert!(
        stderr(&output).contains("--local skips CI candidate qualification"),
        "the skipped check must be announced:\n{}",
        stderr(&output)
    );
    let log = repo.log_text();
    for query in ["gh run list", "gh run view"] {
        assert!(
            !log.contains(query),
            "qualification must not query CI:\n{log}"
        );
    }
    for gate in [
        "cargo fmt --check",
        "cargo clippy --all-targets -- -D warnings",
        "cargo clippy --all-targets --all-features -- -D warnings",
        "cargo nextest run",
        "cargo nextest run --features surgery",
        "cargo test --doc",
        "cargo test --doc --features surgery",
        "cargo --locked publish --dry-run",
        "cargo publish --locked",
        "gh release create v0.0.2 --verify-tag --title v0.0.2",
    ] {
        assert!(
            log.contains(gate),
            "local publication must keep gate {gate:?}:\n{log}"
        );
    }
    assert_eq!(repo.run_git(&["cat-file", "-t", "v0.0.2"]), "tag");
}

#[test]
fn release_finish_local_resumes_without_candidate_qualification() {
    let repo = ReleaseRepo::new();
    let blocked =
        repo.command_with_env(&["--bump", "patch"], &[("RELEASE_TEST_NO_CANDIDATE", "1")]);
    assert!(!blocked.status.success());
    assert!(stderr(&blocked).contains("candidate qualification"));
    assert_eq!(repo.run_git(&["rev-list", "--count", "HEAD"]), "1");

    let failed = repo.command_with_env(
        &["--bump", "patch", "--local"],
        &[
            ("RELEASE_TEST_NO_CANDIDATE", "1"),
            ("RELEASE_TEST_FAIL_PUSH_ONCE", "1"),
        ],
    );
    assert!(!failed.status.success());
    assert!(stderr(&failed).contains("simulated push failure"));
    assert!(!repo.log_text().contains("cargo publish --locked"));

    let strict = repo.command_with_env(
        &["--finish", "v0.0.2"],
        &[("RELEASE_TEST_NO_CANDIDATE", "1")],
    );
    assert!(!strict.status.success());
    assert!(
        stderr(&strict).contains("candidate qualification"),
        "--finish without --local must still require the CI receipt:\n{}",
        stderr(&strict)
    );
    assert!(!repo.log_text().contains("cargo publish --locked"));

    let before_finish = repo.log_text().len();
    let finished = repo.command_with_env(
        &["--finish", "v0.0.2", "--local"],
        &[("RELEASE_TEST_NO_CANDIDATE", "1")],
    );
    assert!(
        finished.status.success(),
        "--finish --local failed:\nstdout:\n{}\nstderr:\n{}",
        stdout(&finished),
        stderr(&finished)
    );
    let log = repo.log_text();
    let resume_log = log
        .get(before_finish..)
        .expect("stub log must grow monotonically");
    for query in ["gh run list", "gh run view"] {
        assert!(
            !resume_log.contains(query),
            "resume must not query CI:\n{resume_log}"
        );
    }
    assert!(
        resume_log.contains("cargo publish --locked"),
        "{resume_log}"
    );
    assert!(
        resume_log.contains("gh release create v0.0.2 --verify-tag"),
        "{resume_log}"
    );
}

#[test]
fn release_finish_resumes_from_failed_push_without_rebumping() {
    let repo = ReleaseRepo::new();
    let failed = repo.command_with_env(
        &["--bump", "patch"],
        &[("RELEASE_TEST_FAIL_PUSH_ONCE", "1")],
    );
    assert!(
        !failed.status.success(),
        "simulated push failure must fail the release:\n{}",
        stdout(&failed)
    );
    assert!(
        stderr(&failed).contains("simulated push failure"),
        "release stopped before the injected push failure\n{}\n{}",
        stdout(&failed),
        stderr(&failed)
    );
    assert_eq!(repo.run_git(&["rev-list", "--count", "HEAD"]), "3");
    let head = repo.run_git(&["rev-parse", "HEAD"]);
    let initial = repo.run_git(&["rev-parse", "HEAD~2"]);
    assert_eq!(repo.run_git(&["rev-parse", "v0.0.2^{commit}"]), head);
    assert_eq!(repo.run_git_dir(&repo.origin, &["tag", "--list"]), "");
    assert_eq!(
        repo.run_git_dir(&repo.origin, &["rev-parse", "refs/heads/master"]),
        initial
    );
    let before_finish = repo.log_text();
    assert!(
        !before_finish.contains("cargo publish"),
        "publish ran before push succeeded"
    );
    assert!(
        !before_finish.contains("gh release create"),
        "release create ran before publish"
    );

    let finished = repo.command(&["--finish", "v0.0.2"]);
    assert!(
        finished.status.success(),
        "--finish failed:\nstdout:\n{}\nstderr:\n{}",
        stdout(&finished),
        stderr(&finished)
    );
    assert_eq!(repo.run_git(&["rev-parse", "HEAD"]), head);
    assert_eq!(repo.run_git(&["rev-list", "--count", "HEAD"]), "3");
    assert_eq!(repo.run_git(&["status", "--porcelain"]), "");
    assert_eq!(
        repo.run_git_dir(&repo.origin, &["rev-parse", "refs/heads/master"]),
        head
    );
    assert_eq!(
        repo.run_git_dir(&repo.origin, &["rev-parse", "refs/tags/v0.0.2^{commit}"]),
        head
    );
    let log = repo.log_text();
    assert_eq!(log.matches("cargo publish --locked").count(), 1);
    assert_eq!(log.matches("gh release create v0.0.2").count(), 1);
    let notes =
        fs::read_to_string(repo.state.join("release-notes.txt")).expect("capture release notes");
    assert!(notes.contains("Pre-beta embedded key-value foundation"));
}

#[test]
fn release_finish_skips_push_when_remote_tag_already_exists() {
    let repo = ReleaseRepo::new();
    let failed = repo.command_with_env(
        &["--bump", "patch"],
        &[("RELEASE_TEST_FAIL_PUBLISH_ONCE", "1")],
    );
    assert!(
        !failed.status.success(),
        "simulated publish failure must fail the release"
    );
    // Pin the failure cause before the commit-count assertion: any earlier
    // exit (preflight or gate) must name itself instead of looking like the
    // simulated publish failure.
    let log_before = repo.log_text();
    assert_eq!(
        log_before.matches("cargo publish --locked").count(),
        1,
        "--bump must fail at the simulated publish, not earlier\nstdout:\n{}\nstderr:\n{}\nlog:\n{log_before}",
        stdout(&failed),
        stderr(&failed)
    );
    assert_eq!(
        repo.run_git(&["rev-list", "--count", "HEAD"]),
        "3",
        "release bump must land the version commit and the evidence commit\nlog:\n{log_before}"
    );
    let head = repo.run_git(&["rev-parse", "HEAD"]);
    assert_eq!(
        repo.run_git_dir(&repo.origin, &["rev-parse", "refs/tags/v0.0.2^{commit}"]),
        head
    );
    assert!(!log_before.contains("gh release create"));
    let offset = log_before.len();

    let finished = repo.command(&["--finish", "v0.0.2"]);
    assert!(
        finished.status.success(),
        "--finish failed:\nstdout:\n{}\nstderr:\n{}",
        stdout(&finished),
        stderr(&finished)
    );
    let log_after = repo.log_text();
    let delta = &log_after[offset..];
    assert!(
        !delta.lines().any(|line| line.starts_with("git push")),
        "--finish must skip push when the tag is already on origin:\n{delta}"
    );
    assert!(delta.contains("cargo publish --locked"), "{delta}");
    assert!(delta.contains("gh release create v0.0.2"), "{delta}");
    assert_eq!(repo.run_git(&["rev-parse", "HEAD"]), head);
    assert_eq!(repo.run_git(&["rev-list", "--count", "HEAD"]), "3");
    assert_eq!(repo.run_git(&["status", "--porcelain"]), "");
}

#[test]
fn release_finish_requires_release_commit_and_annotated_tag() {
    let repo = ReleaseRepo::new();
    let manifest_path = repo.root.join("Cargo.toml");
    let bumped = fs::read_to_string(&manifest_path)
        .expect("read Cargo.toml")
        .replace("version = \"0.0.1\"", "version = \"0.0.2\"");
    fs::write(&manifest_path, bumped).expect("write Cargo.toml");
    repo.run_git(&["commit", "-q", "-am", "chore(release): v0.0.2"]);

    let missing = repo.command(&["--finish", "v0.0.2"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        stderr(&missing).contains("annotated tag v0.0.2 is missing"),
        "{}",
        stderr(&missing)
    );

    repo.run_git(&["tag", "v0.0.2"]);
    let lightweight = repo.command(&["--finish", "v0.0.2"]);
    assert_eq!(lightweight.status.code(), Some(1));
    assert!(
        stderr(&lightweight).contains("annotated tag v0.0.2 is missing"),
        "{}",
        stderr(&lightweight)
    );

    repo.run_git(&["tag", "-d", "v0.0.2"]);
    repo.run_git(&["tag", "-a", "v0.0.2", "-m", "v0.0.2"]);
    let dry = repo.command(&["--finish", "v0.0.2", "--dry-run"]);
    assert!(dry.status.success(), "dry finish failed: {}", stderr(&dry));
    assert!(stdout(&dry).contains("[dry-run] resume release v0.0.2"));
    assert!(stdout(&dry).contains("not on origin (will push)"));
    assert_eq!(repo.run_git(&["rev-list", "--count", "HEAD"]), "2");
    assert_eq!(repo.run_git(&["status", "--porcelain"]), "");

    repo.run_git(&["push", "origin", "refs/tags/v0.0.2"]);
    repo.run_git(&["tag", "-fa", "v0.0.2", "-m", "different annotation"]);
    let conflict = repo.command(&["--finish", "v0.0.2", "--dry-run"]);
    assert!(
        stderr(&conflict).contains("remote tag differs"),
        "{}",
        stderr(&conflict)
    );
    repo.run_git(&[
        "fetch",
        "--force",
        "origin",
        "refs/tags/v0.0.2:refs/tags/v0.0.2",
    ]);
    for index in ["unknown", "conflict"] {
        let result =
            repo.command_with_env(&["--finish", "v0.0.2"], &[("RELEASE_TEST_INDEX", index)]);
        assert!(!result.status.success());
    }
    fs::write(repo.state.join("release-created"), "").unwrap();
    let matched = repo.command_with_env(
        &["--finish", "v0.0.2"],
        &[(
            "RELEASE_TEST_INDEX",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        )],
    );
    assert!(matched.status.success(), "{}", stderr(&matched));
    assert!(!repo.log_text().contains("cargo publish"));
}

#[test]
fn release_rejects_stale_evidence_before_mutating_the_version() {
    let repo = ReleaseRepo::new();
    let path = repo.root.join("src/lib.rs");
    let mut source = repo.read("src/lib.rs");
    source.push_str("\n// Simulate an implementation change after verification.\n");
    fs::write(path, source).unwrap();
    repo.run_git(&["commit", "-qam", "test: invalidate guarded source"]);
    let head = repo.run_git(&["rev-parse", "HEAD"]);
    let result = repo.command(&["--bump", "patch"]);
    assert!(!result.status.success());
    assert!(stderr(&result).contains("stale"), "{}", stderr(&result));
    assert_eq!(repo.run_git(&["rev-parse", "HEAD"]), head);
    assert!(repo.run_git(&["status", "--porcelain"]).is_empty());
    assert!(repo.run_git(&["tag", "--list"]).is_empty());
    assert!(!repo.log_text().contains("cargo publish"));
}
