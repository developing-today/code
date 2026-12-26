#!/usr/bin/env python3
# Scan .java files for stripped-escape corruption.
#
# The corruption (developing-today/code#31894): generated Java tests
# have landed three times with the backslashes of \" escapes stripped
# from string literals (#31845 via fc34ee1d45, #31887 via 6083aeaaf78,
# plus a sibling observation). A literal written as "{\"id\":\"chess\"}"
# in the source arrives as "{"id":"chess"}" — text no Java compiler
# accepts, so the file breaks the build of every test in its module and
# the damage is only found when some later lane runs the Android suite.
#
# Detection is a string tokenizer, not a regex over raw text (comments
# and char literals carry quote characters that are not string
# delimiters). The signature, proven by the #31845 repair lane — it
# flagged exactly the corrupted lines of the pre-fix originals and was
# clean on the repaired tree:
#
#   1. a string literal immediately followed by an identifier
#      character ("{"id — the stripped quote ends the literal early
#      and the former content continues as bare code), or
#   2. an unterminated string literal (newline or end of file before
#      the closing quote).
#
# Argument contract (#3352): the whole command line is
#
#   check-java-string-escapes.py [ROOT ...]
#
# There are no flags or options. Every ROOT is accounted for before
# any file is read: an argument starting with "-" is a usage error,
# and each ROOT must name an existing directory or an existing regular
# .java file. A usage error names the offending argument (repr-quoted,
# so a newline-bearing argument cannot forge output lines, cf. #23863)
# and exits 2. With no ROOT, the repository root (three levels above
# this script) is scanned. A directory ROOT is walked for *.java.
# Exit 0 when clean, 1 when any finding is printed.
import pathlib
import stat
import sys

IDENT_EXTRA = "_$"


def usage_error(arg, why):
    print(
        f"check-java-string-escapes.py: usage error: {why}: {arg!r}",
        file=sys.stderr,
    )
    print("usage: check-java-string-escapes.py [ROOT ...]", file=sys.stderr)
    return 2


def parse_roots(argv):
    # Validate the whole command line before anything is read.
    roots = []
    for arg in argv:
        if arg.startswith("-"):
            return None, usage_error(arg, "unknown flag (this tool takes no flags)")
        path = pathlib.Path(arg)
        if not path.exists():
            return None, usage_error(arg, "no such file or directory")
        if path.is_dir():
            roots.append(path)
        elif path.is_file() and path.suffix == ".java":
            roots.append(path)
        else:
            return None, usage_error(arg, "not a directory or .java file")
    if not roots:
        roots = [pathlib.Path(__file__).resolve().parents[3]]
    return roots, 0


def is_ident_char(ch):
    return ch.isalnum() or ch in IDENT_EXTRA


def scan_text(text):
    # Yield (offset, message) findings for one file's text.
    findings = []
    i, n = 0, len(text)
    while i < n:
        two = text[i : i + 2]
        if two == "//":
            end = text.find("\n", i)
            i = n if end < 0 else end
        elif two == "/*":
            end = text.find("*/", i + 2)
            i = n if end < 0 else end + 2
        elif text[i : i + 3] == '"""':
            # Text block: consume through the closing delimiter so its
            # contents (quotes included) are never mistaken for code.
            j = i + 3
            while j < n:
                if text[j] == "\\":
                    j += 2
                elif text[j : j + 3] == '"""':
                    j += 3
                    break
                else:
                    j += 1
            i = j
        elif text[i] == '"':
            start = i
            j = i + 1
            closed = False
            while j < n:
                ch = text[j]
                if ch == "\\":
                    j += 2
                elif ch == '"':
                    closed = True
                    j += 1
                    break
                elif ch == "\n":
                    break
                else:
                    j += 1
            if not closed:
                findings.append((start, "unterminated string literal"))
                i = j
            else:
                if j < n and is_ident_char(text[j]):
                    findings.append(
                        (
                            start,
                            "string literal immediately followed by "
                            f"identifier character {text[j]!r} "
                            "(stripped \\\" escape?)",
                        )
                    )
                i = j
        elif text[i] == "'":
            # Char literal: consume it so a '"' inside ('"') is never
            # mistaken for a string delimiter. Char literals carry no
            # finding of their own; on a newline, resync at the newline.
            j = i + 1
            while j < n and text[j] not in "'\n":
                j += 2 if text[j] == "\\" else 1
            i = j + 1 if j < n and text[j] == "'" else j
        else:
            i += 1
    return findings


def line_of(text, offset):
    return text.count("\n", 0, offset) + 1


def collect_files(roots):
    files = []
    for root in roots:
        if root.is_file():
            files.append(root)
        else:
            for path in sorted(root.rglob("*.java")):
                if ".git" in path.parts:
                    continue
                # A FIFO/device in place of a source file would hang
                # read_text() forever instead of failing the gate
                # (#23863, the sibling check's guard).
                if stat.S_ISREG(path.stat().st_mode):
                    files.append(path)
    return files


def main(argv):
    roots, rc = parse_roots(argv)
    if roots is None:
        return rc
    files = collect_files(roots)
    bad = 0
    for path in files:
        text = path.read_text(encoding="utf-8", errors="replace")
        for offset, message in scan_text(text):
            print(f"{path}:{line_of(text, offset)}: {message}", file=sys.stderr)
            bad += 1
    if bad:
        print(
            f"FAIL: {bad} stripped-escape corruption finding(s) "
            f"in {len(files)} Java files scanned",
            file=sys.stderr,
        )
        return 1
    print(f"PASS: no stripped-escape corruption in {len(files)} Java files")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
