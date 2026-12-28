"""Stream the checked-in report as its original UTF-8 JSON on stdout."""
import gzip
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
from typing import BinaryIO
import zlib

ARCHIVE = Path("verify/evidence/verification-report.json.gz")


def publish(path: Path, source: BinaryIO) -> None:
    """Publish only after the gzip trailer has been written successfully."""
    output = tempfile.NamedTemporaryFile(dir=path.parent, delete=False)
    pending = Path(output.name)
    try:
        with output:
            with gzip.GzipFile(filename="", mode="wb", fileobj=output,
                               compresslevel=6, mtime=0) as archive:
                shutil.copyfileobj(source, archive)
        os.replace(pending, path)
    finally:
        pending.unlink(missing_ok=True)


def load(path: Path) -> dict:
    """Read the entire archive, including its CRC, before returning a report."""
    try:
        with gzip.open(path, "rb") as stream:
            value = json.load(stream)
    except (gzip.BadGzipFile, EOFError, zlib.error, ValueError) as error:
        raise ValueError(f"invalid verification report {path}: {error}") from error
    if not isinstance(value, dict):
        raise ValueError(f"expected an object in {path}")
    return value


if __name__ == "__main__":
    with gzip.open(Path(__file__).resolve().parents[1] / ARCHIVE, "rb") as stream:
        shutil.copyfileobj(stream, sys.stdout.buffer)
