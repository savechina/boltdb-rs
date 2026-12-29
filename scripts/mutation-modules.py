"""Local storage campaigns. Keep module results separate from the release budget."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def list_mutants(args, **kwargs):
    # CI forces ANSI colors. Compare plain identities with outcomes.json.
    return subprocess.check_output(
        [*args, "--list", "--colors", "never"], text=True, **kwargs
    ).splitlines()


# Pin the tested operators at each Gamma source location.
DELETE = "stmt.delete_call"
FALSE = "cond.always_false"
TRUE = "cond.always_true"
OK = "result.err_to_ok"
SITES = {
    "cursor": {127: FALSE, 128: OK},
    "freelist": {305: DELETE, 307: DELETE, 318: DELETE, 332: DELETE, 398: DELETE, 423: DELETE},
    "node": {447: TRUE, 581: TRUE, 594: TRUE, 711: FALSE},
    "page": {283: FALSE, 287: FALSE, 420: "expr.increment", 422: "expr.increment"},
    "meta": {100: FALSE, 552: OK, 576: FALSE, 584: OK},
    "tx": {2267: FALSE, 2270: OK, 2278: OK, 2564: "try.propagate_to_unwrap"},
    "check": {95: TRUE, 114: DELETE, 124: FALSE, 322: TRUE, 331: DELETE, 333: TRUE},
}
TESTS = {
    "cursor": ["mutation_guard_cursor"],
    "freelist": ["mutation_guard_freelist", "free_release_roundtrip", "free_double_free_errors", "rollback_restores",
                 "reader_pin_blocks_release", "release_pending_pages_extent_between_readers"],
    "node": ["mutation_guard_node", "leaf_split_creates_parent", "branch_split_moves_children",
             "rebalance_merges_sibling", "empty_non_root_rebalance", "root_collapse_returns"],
    "page": ["mapped_page_rejects_wrong", "mapped_leaf_decodes", "mapped_element_rejects"],
    "meta": ["init_buffer_selects", "select_meta_recovers", "select_meta_rejects_truncated",
             "select_meta_both_invalid", "zero_checksum_is_invalid"],
    "tx": ["data_sync_failure_keeps_previous_state", "no_sync_skips_commit_fsync",
           "failed_fsync_then_retry", "failed_fsync_preserves", "failed_meta_write_preserves", "rollback_after_commit_or_rollback"],
    "check": ["check_installs_lazily", "check_with_page_id_limits", "damaged_inline_value_fails"],
}


def source(name):
    return f"src/common/{name}.rs" if name in ("page", "meta") else f"src/{name}.rs"


def gamma_args(names):
    args = []
    for name in names:
        pattern = "|".join(f"{line}:.*{re.escape(op)}" for line, op in SITES[name].items())
        args.extend(["--file", source(name), "--re", f"^{re.escape(source(name))}:({pattern})"])
    return args


# cargo-mutants has different operators. Pin a small, independent selection.
MUTANTS = {
    "freelist": ("314:9", "397:69", "412:9", "372:23: replace += with *= "),
    "node": (
        "447:21", "711:56", "293:68: replace * with + ", "500:41: replace >= with < ",
        "593:50: replace / with * ", "594:24: replace > with >= ", "594:57: replace > with >= ",
        "711:30: replace || with && ", "981:27: replace > with == ", "981:27: replace > with < ",
        "981:27: replace > with >= ", "1026:60: replace > with >= ",
        "1056:47: replace + with * ", "1056:67: replace + with * ", "1057:51: replace > with >= ",
        "1176:27: replace < with > ", "1180:39: replace || with && ",
        "1236:31: replace != with == ", "1241:24: replace == with != ",
    ),
    "page": ("283:25", "287:26"),
    "meta": ("100:33", "576:29: replace > with < "),
    "tx": ("2267:12", "2564:9"),
    "check": ("117:54", "124:46"),
    "cursor": ("123:9", "127:47", "331:28: replace += with *= ",
               "584:24: replace += with *= ", "599:24: replace -= with /= ", "631:35: replace < with > "),
}


def check_gamma(names, files):
    if set(files) != {source(name) for name in names}:
        raise ValueError("unexpected Gamma file selection")
    for name in names:
        path = source(name)
        entry = files[path]
        if entry["source"] != (ROOT / path).read_text():
            raise ValueError(f"{path} changed during the run")
        rows = entry["mutants"]
        sites = [(r["location"]["start"]["line"], r["mutatorName"]) for r in rows]
        if sorted(sites) != sorted(SITES[name].items()) or len({r["id"] for r in rows}) != len(rows):
            raise ValueError(f"{name} Gamma site selection drifted")
        for row in rows:
            if row["status"] != "Killed" or not any(
                test in killer for test in TESTS[name] for killer in row.get("killedBy", [])
            ):
                raise ValueError(f"{path} {row['id']} needs a module test witness")


def run_gamma(names, tests, targets, out):
    jobs = os.environ.get("GAMMA_JOBS", "3")
    if jobs not in ("3", "4"):
        raise ValueError("GAMMA_JOBS must be 3 or 4")
    args = ["cargo", "gamma", "run", "-j", jobs, "--artifact-dir", out, "--progress", "never"]
    for target in targets:
        args.extend(["--include-test", target])
    subprocess.run([*args, *gamma_args(names), "--", *tests], check=True)
    check_gamma(names, json.loads((out / "gamma-report.json").read_text())["files"])
    subprocess.run(["cargo", "gamma", "hints"], check=True)


def run_mutants(names, tests, targets, out, compiler=False):
    sites = MUTANTS
    if compiler:
        reviews = json.loads((ROOT / "scripts/mutation-compiler-review.json").read_text())
        sites = {name: [key.removeprefix(source(name) + ":")
                        for key in reviews[source(name)]["replacements"]] for name in names}
    args = ["cargo", "mutants", "--gitignore", "true", "--test-tool", "nextest"]
    # In 27.1.0 --re alone also selects unrelated struct-field deletions.
    # Use a line selection diff as a second filter. No source is changed.
    selection = out / "sites.diff"
    lines = []
    for name in names:
        path = source(name)
        text = Path(path).read_text().splitlines()
        lines.extend([f"--- a/{path}", f"+++ b/{path}"])
        for line in sorted({int(site.split(":")[0]) for site in sites[name]}):
            lines.extend([f"@@ -{line},1 +{line},1 @@", "- ", "+" + text[line-1]])
        pattern = "|".join(re.escape(site) for site in sites[name])
        args.extend(["--file", source(name), "--re", f"^{re.escape(source(name))}:({pattern})"])
    selection.write_text("\n".join(lines) + "\n")
    args.extend(["--in-diff", selection])
    for target in targets:
        flag = "--lib" if target == "boltdb" else f"--test={target}"
        args.append(f"--cargo-arg={flag}")
    planned = list_mutants(args)
    if (len(planned) != sum(len(sites[name]) for name in names)
            or any(sum(row.startswith(f"{source(name)}:{site}") for row in planned) != 1
                   for name in names for site in sites[name])):
        raise ValueError(f"cargo-mutants module selection drifted: {planned}")
    expression = " or ".join(f"test({test})" for test in tests)
    jobs = os.environ.get("CARGO_MUTANTS_JOBS", "3")
    if jobs not in ("1", "2", "3", "4"):
        raise ValueError("CARGO_MUTANTS_JOBS must be 1 through 4")
    subprocess.run([*args, "--jobs", jobs, "--output", out, "--", "-E", expression], check=True)
    folder = out / "mutants.out"
    data = json.loads((folder / "outcomes.json").read_text())
    if compiler:
        check_compiler_replay(folder, data, planned, reviews)
    else:
        check_mutants(planned, data["outcomes"])


def check_compiler_replay(folder, data, planned, reviews):
    from qualification import check_compiler_failure

    rows = data["outcomes"]
    expected = {name for review in reviews.values() for name in review["replacements"]}
    if (not expected or sorted(planned) != sorted(expected)
            or data["cargo_mutants_version"] != "27.1.0"
            or len(rows) != len(expected) + 1 or rows[0]["scenario"] != "Baseline"
            or rows[0]["summary"] != "Success"):
        raise ValueError("incomplete compiler replay or failed baseline")
    for row in rows[1:]:
        name = row["scenario"]["Mutant"]["name"]
        path = (folder / row["log_path"]).resolve()
        if (name not in expected or row["summary"] != "Unviable"
                or not path.is_relative_to(folder.resolve())):
            raise ValueError(f"unexpected compiler replay outcome: {name}")
        phases = [(p["phase"], p["process_status"]) for p in row["phase_results"]]
        check_compiler_failure(name, phases, path.read_text(), reviews)
        expected.remove(name)
    print(f"Validated {len(planned)} compiler failures (zero test detections)")


def check_mutants(planned, outcomes):
    caught = [row["scenario"]["Mutant"]["name"] for row in outcomes
              if row["summary"] == "CaughtMutant"]
    if (not planned or len(set(planned)) != len(planned) or len(outcomes) != len(planned) + 1
            or sorted(caught) != sorted(planned)
            or outcomes[0]["scenario"] != "Baseline" or outcomes[0]["summary"] != "Success"):
        raise ValueError("expected a clean baseline and one detection per selected mutant")


def check_constructor(name, outcomes, log, kind):
    check_mutants([name], outcomes)
    if f"wrong backend from new_{kind}" not in log:
        raise ValueError(f"missing backend assertion for new_{kind}")


def run_constructors(out):
    # --in-place applies only to the temporary tree. Reuse its build between probes.
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        tree = Path(tmp)
        for path in ("Cargo.toml", "Cargo.lock"):
            shutil.copyfile(ROOT / path, tree / path)
        for path in ("src", "tests", "benches", "verify/formal/kani", "verify/formal/src", "verify/evidence/datasets"):
            shutil.copytree(ROOT / path, tree / path)
        path = tree / "src/freelist.rs"
        original = path.read_text()
        for kind, opposite, variant in (("array", "hashmap", "Array"),
                                        ("hashmap", "array", "HashMap")):
            path.write_text(original + f"""
#[cfg(test)]
impl Default for Freelist {{
    fn default() -> Self {{ Self::new_{opposite}() }}
}}

#[test]
fn constructor_backend() {{
    assert!(matches!(Freelist::new_{kind}().backend, Backend::{variant} {{ .. }}),
            "wrong backend from new_{kind}");
}}
""")
            run = out / kind
            expected = f"replace Freelist::new_{kind} -> Self with Default::default()"
            args = ["cargo", "mutants", "--in-place", "--cargo-arg=--lib",
                    "--file", "src/freelist.rs", "--re", re.escape(expected)]
            planned = list_mutants(args, cwd=tree)
            if len(planned) != 1 or not planned[0].endswith(expected):
                raise ValueError(f"constructor selection drifted: {planned}")
            subprocess.run([*args, "--output", run, "--", "--", "freelist::constructor_backend",
                            "--exact"], cwd=tree, check=True)
            results = run / "mutants.out"
            rows = json.loads((results / "outcomes.json").read_text())["outcomes"]
            log = (results / rows[-1]["log_path"]).read_text()
            check_constructor(planned[0], rows, log, kind)
            print(f"Opposite backend detected for new_{kind}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tool", choices=["gamma", "mutants"])
    parser.add_argument("module", choices=["all", "storage", "compiler", "constructors", *SITES], default="all", nargs="?")
    options = parser.parse_args()
    names = list(SITES) if options.module == "all" else [options.module]

    if options.module == "compiler" and options.tool != "mutants":
        parser.error("compiler replay requires mutants")
    if options.module in ("storage", "compiler"):
        names = ["freelist", "node", "cursor"]

    targets = []
    if names != ["check"]:
        targets.append("boltdb")
    if "check" in names or "tx" in names:
        targets.append("transaction")
    if "tx" in names:
        targets.append("commit_order")
    os.chdir(ROOT)
    os.environ.pop("CARGO_GAMMA", None)
    os.environ.setdefault("CARGO_PROFILE_TEST_DEBUG", "0")
    base = ROOT / "target/mutation-modules"
    base.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix=f"{options.tool}-{options.module}.", dir=base))
    print(f"Module results in {out}", flush=True)
    if options.module == "constructors":
        if options.tool != "mutants":
            parser.error("constructor replacements require mutants")
        return run_constructors(out)
    tests = [test for name in names for test in TESTS[name]]
    if options.tool == "gamma":
        run_gamma(names, tests, targets, out)
    else:
        run_mutants(names, tests, targets, out, compiler=options.module == "compiler")


if __name__ == "__main__":
    main()
