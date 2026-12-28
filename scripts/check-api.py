"""Review the exact source delta against v0.0.1, including pre-1.0 breaks."""
import os
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASELINE = "v0.0.1"
REVIEWED = {
    "enum_variant_added": "variant Error:TxManaged",
    "method_requires_different_generic_type_params":
        "boltdb::DefaultLogger::with_writer takes 1 generic types instead of 0,",
}


def validate(code, output):
    if code == 0 and re.search(r"Checked .* 0 fail,", output):
        return
    if code != 100 or "2 major and 0 minor checks failed" not in output:
        raise ValueError("incomplete or unreviewed API comparison")
    failures = re.findall(r"^--- failure (\w+):", output, re.M)
    items = re.findall(r"^  (.+) in .+/src/\w+.rs:\d+$", output, re.M)
    if (len(items) != len(REVIEWED) or len(failures) != len(items)
            or dict(zip(failures, items)) != REVIEWED):
        raise ValueError(f"unreviewed API difference {failures} {items}")


if __name__ == "__main__":
    commit = subprocess.check_output(["git", "rev-parse", BASELINE + "^{commit}"],
                                     cwd=ROOT, text=True).strip()
    if commit != "a06ac4f233b074cdf70811e48993f29afb9b12fe":
        raise SystemExit("unexpected v0.0.1 baseline")
    for features in (["--default-features"], ["--all-features"]):
        result = subprocess.run(["cargo", "semver-checks", "--baseline-rev", BASELINE,
                                 "--release-type", "patch", *features],
                                cwd=ROOT, text=True, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, env={**os.environ, "CARGO_TERM_COLOR": "never"})
        print(result.stdout, flush=True)
        validate(result.returncode, result.stdout)
        print("Reviewed pre-1.0 API delta matches migration notes")
