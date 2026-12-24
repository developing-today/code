#!/usr/bin/env python3
"""Check Android native libraries for 16 KB page-size compatibility (#29451).

Android 15+ devices may use 16 KB memory pages. A native library loads on
them only if every loadable segment is aligned to at least 16 KB, and an
APK installs its stored (uncompressed) libraries in place only if each one
starts on a 16 KB boundary inside the archive. This checker verifies both,
plus that every library keeps a ``PT_GNU_RELRO`` segment, without needing
``readelf`` or ``zipalign`` on the host:

    python3 check-16kb-alignment.py app-debug.apk build/jniLibs/ libfoo.so

Each argument may be an APK (or any zip), a directory (searched for
``.so`` files and APKs) or a single ``.so``. The script prints one line per
library and exits 1 if any check fails, 2 on a usage error.
"""

from __future__ import annotations

import struct
import sys
import zipfile
from dataclasses import dataclass, field
from pathlib import Path

PAGE_16K = 0x4000
PT_LOAD = 1
PT_GNU_RELRO = 0x6474E552
ZIP_LOCAL_HEADER = 30


@dataclass
class Report:
    """Findings for one native library."""

    name: str
    problems: list[str] = field(default_factory=list)

    @property
    def ok(self) -> bool:
        return not self.problems


def elf_problems(data: bytes) -> list[str]:
    """Return what keeps this ELF image from loading on 16 KB pages."""
    if len(data) < 16 or data[:4] != b"\x7fELF":
        return ["not an ELF file"]
    elf_class, encoding = data[4], data[5]
    if elf_class not in (1, 2) or encoding not in (1, 2):
        return ["unknown ELF class or byte order"]
    end = "<" if encoding == 1 else ">"
    try:
        if elf_class == 2:
            (phoff,) = struct.unpack_from(end + "Q", data, 0x20)
            phentsize, phnum = struct.unpack_from(end + "HH", data, 0x36)
        else:
            (phoff,) = struct.unpack_from(end + "I", data, 0x1C)
            phentsize, phnum = struct.unpack_from(end + "HH", data, 0x2A)
    except struct.error:
        return ["truncated ELF header"]
    if phnum == 0:
        return ["no program headers"]
    if phoff + phentsize * phnum > len(data):
        return ["program headers run past the end of the file"]

    problems = []
    loads = 0
    relro = False
    for index in range(phnum):
        base = phoff + index * phentsize
        try:
            (p_type,) = struct.unpack_from(end + "I", data, base)
            if elf_class == 2:
                (p_align,) = struct.unpack_from(end + "Q", data, base + 0x30)
            else:
                (p_align,) = struct.unpack_from(end + "I", data, base + 0x1C)
        except struct.error:
            return ["truncated program header"]
        if p_type == PT_LOAD:
            loads += 1
            if p_align < PAGE_16K:
                problems.append(
                    f"LOAD segment {index} aligned to {p_align:#x}, needs >= {PAGE_16K:#x}"
                )
        elif p_type == PT_GNU_RELRO:
            relro = True
    if loads == 0:
        problems.append("no LOAD segments")
    if not relro:
        problems.append("no GNU_RELRO segment")
    return problems


def _data_offset(archive: zipfile.ZipFile, info: zipfile.ZipInfo) -> int:
    """Byte offset of an entry's data, read from its local file header."""
    fp = archive.fp
    assert fp is not None
    fp.seek(info.header_offset)
    header = fp.read(ZIP_LOCAL_HEADER)
    if len(header) < ZIP_LOCAL_HEADER or header[:4] != b"PK\x03\x04":
        raise ValueError("bad local file header")
    name_len, extra_len = struct.unpack_from("<HH", header, 26)
    return info.header_offset + ZIP_LOCAL_HEADER + name_len + extra_len


def check_apk(path: Path) -> list[Report]:
    """Check every native library inside an APK."""
    reports = []
    with zipfile.ZipFile(path) as archive:
        for info in archive.infolist():
            if not (info.filename.startswith("lib/") and info.filename.endswith(".so")):
                continue
            report = Report(f"{path.name}!{info.filename}")
            report.problems.extend(elf_problems(archive.read(info)))
            if info.compress_type == zipfile.ZIP_STORED:
                try:
                    offset = _data_offset(archive, info)
                except ValueError as error:
                    report.problems.append(str(error))
                else:
                    if offset % PAGE_16K:
                        report.problems.append(
                            f"stored at offset {offset:#x}, not on a 16 KB boundary (run zipalign -P 16)"
                        )
            reports.append(report)
    return reports


def check_path(path: Path) -> list[Report]:
    """Check an APK, a directory or a single library."""
    if path.is_dir():
        reports = []
        for child in sorted(path.rglob("*")):
            if child.is_file() and (child.suffix in (".so", ".apk")):
                reports.extend(check_path(child))
        return reports
    if path.suffix == ".so":
        return [Report(str(path), elf_problems(path.read_bytes()))]
    if zipfile.is_zipfile(path):
        return check_apk(path)
    return [Report(str(path), ["neither an APK nor a .so file"])]


def main(argv: list[str]) -> int:
    if not argv:
        print(__doc__.strip().splitlines()[0], file=sys.stderr)
        print("usage: check-16kb-alignment.py APK|DIR|LIB.so ...", file=sys.stderr)
        return 2
    reports = []
    for arg in argv:
        path = Path(arg)
        if not path.exists():
            print(f"check-16kb-alignment: no such file: {arg}", file=sys.stderr)
            return 2
        reports.extend(check_path(path))
    if not reports:
        print("check-16kb-alignment: FAIL no native libraries found", file=sys.stderr)
        return 1
    failed = 0
    for report in reports:
        if report.ok:
            print(f"ok    {report.name}")
        else:
            failed += 1
            print(f"FAIL  {report.name}: " + "; ".join(report.problems))
    print(
        f"check-16kb-alignment: {len(reports) - failed}/{len(reports)} libraries 16 KB-ready"
    )
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
