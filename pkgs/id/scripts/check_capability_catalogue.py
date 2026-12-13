"""Validate the historical ID capability catalogue without inventing support evidence."""

import argparse
import csv
import os
import re
import stat
import sys
from pathlib import Path
from urllib.parse import urlsplit

DEFAULT_CATALOGUE = (
    Path(__file__).resolve().parents[1] / "book/research/evidence/capability-catalogue.csv"
)
KINDS = {"Request", "Subscription", "Event", "PlatformModule"}
SOURCES = ("registry_url", "signature_url", "result_or_interface_source", "refusal_source")
TARGETS = ("linux", "android", "web", "macos", "windows", "embedded_esp32", "cloudflare_worker")
REQUIRED_COLUMNS = {"name", "kind", *SOURCES, *TARGETS}
# Dotted identifiers (#23993): segments start with a letter. The
# catalogue mixes dotted lowercase (time.now) with PascalCase
# single segments (Key, RocJson), so case is not restricted.
PROVIDER_NAME = re.compile(r"[A-Za-z][A-Za-z0-9]*(?:\.[A-Za-z][A-Za-z0-9]*)*")


def validate_catalogue(path: Path | str | os.PathLike[str]) -> int:
    """Return the count of validated provider rows or raise a diagnostic."""
    if not isinstance(path, (str, os.PathLike)):
        raise ValueError("catalogue path must be a filesystem path")
    text = os.fspath(path)
    if not isinstance(text, str) or not text or "\x00" in text:
        raise ValueError("catalogue path must be a non-empty filesystem path")
    try:
        size = len(text.encode("utf-8"))
    except UnicodeEncodeError:
        raise ValueError("catalogue path must be a non-empty filesystem path") from None
    if size > 4096:
        raise ValueError("catalogue path must be at most 4096 bytes")
    # Stat before opening (#23640): a FIFO would block indefinitely, and
    # missing/directory paths must fail closed, never leak OSError.
    try:
        mode = Path(text).stat().st_mode
    except OSError:
        raise ValueError("catalogue path must be a regular file") from None
    if not stat.S_ISREG(mode):
        raise ValueError("catalogue path must be a regular file")
    try:
        return _validate_rows(Path(text))
    except UnicodeDecodeError:
        raise ValueError("catalogue must be UTF-8 encoded CSV") from None
    except csv.Error as error:
        raise ValueError(f"catalogue is not valid CSV: {error}") from None
    except OSError:
        raise ValueError("catalogue path must be a readable regular file") from None


def _validate_rows(catalogue: Path) -> int:
    with catalogue.open(encoding="utf-8", newline="") as stream:
        reader = csv.reader(stream, strict=True)
        header = next(reader, [])
        if len(set(header)) != len(header):
            raise ValueError("duplicate catalogue columns")
        missing = REQUIRED_COLUMNS - set(header)
        if missing:
            raise ValueError(f"missing catalogue columns: {', '.join(sorted(missing))}")

        names: set[str] = set()
        for values in reader:
            prefix = f"line {reader.line_num}"
            if len(values) != len(header):
                raise ValueError(f"{prefix}: expected {len(header)} columns, found {len(values)}")
            row = dict(zip(header, values, strict=True))
            name = row["name"]
            if not name or name != name.strip() or any(
                ord(char) < 0x20 or ord(char) == 0x7F for char in name
            ):
                raise ValueError(
                    f"{prefix}: empty, padded or control-character provider name"
                )
            if PROVIDER_NAME.fullmatch(name) is None:
                raise ValueError(
                    f"{prefix}: provider name must be a dotted identifier"
                )
            # A case-variant row is the same provider twice (#23916).
            if name.casefold() in names:
                raise ValueError(f"{prefix}: duplicate provider {name}")
            names.add(name.casefold())
            prefix = f"{prefix} ({name})"
            if row["kind"] not in KINDS:
                raise ValueError(f"{prefix}: unknown kind {row['kind']!r}")
            for column in SOURCES:
                value = row[column]
                try:
                    url = urlsplit(value)
                except ValueError:
                    raise ValueError(
                        f"{prefix}: {column} needs a source URL"
                    ) from None
                try:
                    port = url.port
                except ValueError:
                    port = -1
                if (
                    value != value.strip()
                    or any(char.isspace() or ord(char) < 0x20 or ord(char) == 0x7F for char in value)
                    or url.scheme != "https"
                    or not url.hostname
                    or url.username is not None
                    or url.password is not None
                    or port == -1
                ):
                    raise ValueError(f"{prefix}: {column} needs a source URL")
            for target in TARGETS:
                disposition = row[target]
                if (
                    not disposition
                    or disposition != disposition.strip()
                    or not disposition.isprintable()
                ):
                    raise ValueError(f"{prefix}: {target} needs an explicit disposition")

    if not names:
        raise ValueError("catalogue has no provider rows")
    return len(names)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalogue", nargs="?", type=Path, default=DEFAULT_CATALOGUE)
    args = parser.parse_args()
    try:
        count = validate_catalogue(args.catalogue)
    except (OSError, UnicodeError, csv.Error, ValueError) as error:
        print(f"{args.catalogue!r}: {error}", file=sys.stderr)
        return 1
    print(f"validated {count} capability rows; target dispositions remain as recorded")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
