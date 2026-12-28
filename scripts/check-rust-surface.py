"""Compare externally reachable Rust names with the reviewed API inventory."""
import csv
import hashlib
import json
import re
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
CONTRACTS = ROOT / "docs/specs/001-bolt-foundation/contracts"
TOOLCHAIN = "+nightly-2026-08-21"


def surface(document):
    if document["format_version"] != 61:
        raise ValueError("unreviewed rustdoc schema")
    index = document["index"]
    names = set()

    def visit(key, prefix):
        item = index[str(key)]
        kind, body = next(iter(item["inner"].items()))
        if kind == "use":
            if body["is_glob"] or body["name"] != index[str(body["id"])]["name"]:
                raise ValueError(f"review export {body}")
            visit(body["id"], prefix)
            return
        name = prefix + item["name"]
        if name in names:
            raise ValueError(f"duplicate API {name}")
        names.add(name)
        if kind in ("module", "trait"):
            for child in body["items"]:
                visit(child, name + "::")
        if kind == "enum":
            for variant in body["variants"]:
                visit(variant, name + "::")
        if kind == "struct":
            shape = body["kind"]
            if isinstance(shape, dict):
                for field in shape.get("plain", {}).get("fields", ()):
                    visit(field, name + "::")
                if any(k is not None for k in shape.get("tuple", ())):
                    raise ValueError(f"review exposed tuple {name}")
        if kind in ("struct", "enum"):
            for block in body["impls"]:
                impl = index[str(block)]["inner"]["impl"]
                if impl["trait"] is None:
                    for child in impl["items"]:
                        visit(child, name + "::")
        elif kind not in ("trait", "module", "struct_field", "function", "variant",
                          "type_alias", "constant", "assoc_const", "assoc_type"):
            raise ValueError(f"review {kind} {name}")

    for key in index[str(document["root"])]["inner"]["module"]["items"]:
        visit(key, "")
    return names


def build(features):
    subprocess.run(["cargo", TOOLCHAIN, "rustdoc", "--locked", "--lib", *features,
                    "--", "-Z", "unstable-options", "--output-format", "json"],
                   check=True, cwd=ROOT)
    metadata = subprocess.check_output(["cargo", TOOLCHAIN, "metadata", "--locked",
                                        "--format-version=1", "--no-deps"], cwd=ROOT)
    directory = Path(json.loads(metadata)["target_directory"])
    return surface(json.loads((directory / "doc/boltdb.json").read_bytes()))


def check(default, complete):
    ledger = (CONTRACTS / "reference-symbols.md").read_text()
    forms = {name for line in ledger.splitlines() if " | Provided | " in line
             for name in re.findall(r"`(?:boltdb::)?([\w:]+)",
                                    line.split(" | Provided | ")[1].split("|")[0])}
    spec = (CONTRACTS.parent / "spec.md").read_text()
    expected = {"default": set(), "surgery": set()}
    with (CONTRACTS / "rust-surface.csv").open() as file:
        for row in csv.DictReader(file):
            binary, test = row["witness"].split(":")
            source = (ROOT / "tests" / f"{binary}.rs").read_text()
            if not row["contract"] or row["contract"] not in spec or not re.search(
                    rf"^fn {re.escape(test)}\(", source, re.M):
                raise ValueError(f"missing contract or witness {row}")
            for name in row["names"].split():
                if name in forms or any(name in group for group in expected.values()):
                    raise ValueError(f"duplicate Rust link {name}")
                expected[row["feature"]].add(name)
    # Keep the exact set of Go-linked Rust names pinned. Losing a
    # previously mapped name must fail even if its ledger row remains.
    mapped = forms & default
    digest = hashlib.sha256("\n".join(sorted(mapped)).encode()).hexdigest()
    if digest != "e313dea780e20a0149ccff83e222dd225b78ab88da9710ef3dd5b15c2523d0c3":
        raise ValueError(f"review Go-linked Rust names {sorted(mapped)}")
    for actual, reviewed in ((default, mapped | expected["default"]),
                             (complete, default | expected["surgery"])):
        if actual != reviewed:
            raise ValueError(f"unmapped {sorted(actual - reviewed)}, orphaned {sorted(reviewed - actual)}")
    print(f"Rustdoc names matched for default ({len(default)}) and all features ({len(complete)})")


if __name__ == "__main__":
    default, complete = build([]), build(["--all-features"])
    check(default, complete)
    for a, b in ((default - {"DB::path"}, complete), (default, complete - {"surgery"}),
                 (default | {"unreviewed"}, complete | {"unreviewed"})):
        try:
            check(a, b)
        except ValueError:
            continue
        raise SystemExit("Rust surface deletion or addition went undetected")
