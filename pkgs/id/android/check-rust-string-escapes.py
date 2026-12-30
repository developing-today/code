#!/usr/bin/env python3
# Scan .rs files for stripped-escape corruption.
#
# The corruption (developing-today/code#31894): generated sources
# land with the backslashes of \" escapes stripped from string
# literals. A literal written as "\"compute_fuel\"" in the source
# arrives as ""compute_fuel"" — text no Rust compiler accepts, so
# the file breaks the build of its whole crate and the damage is
# only found when some later lane builds that crate. The Java
# instances are #31845/#31887 (gate: check-java-string-escapes.py,
# #31899); the Rust instances are #32289 (id-caps quota_cap tests)
# and #32316 (id-sync envelope/fanout_answer), repaired by #32317.
#
# Detection is a string tokenizer, not a regex over raw text:
# comments (line, and block comments, which nest in Rust) and char
# literals carry quote characters that are not string delimiters,
# and raw strings (r"...", r#"..."#, br/cr prefixed forms) carry
# unescaped quotes that are content, not delimiters — the #32317
# repair form r#""friend_accept""# is valid and must pass. The
# signature, matching the stripped originals exactly:
#
#   1. a string literal immediately followed by an identifier
#      character (""compute_fuel — the stripped quote ends the
#      literal early and the former content continues as bare
#      code), or
#   2. a string literal immediately followed by an adjacent quote
#      (the other half of the ""word"" shape), or
#   3. an unterminated string literal (end of file before the
#      closing quote; Rust strings may span newlines, so a
#      newline alone never ends one).
#
# Char-vs-lifetime disambiguation: a ' that opens an escape ('\n',
# '\'', '\u{...}') or wraps a single character ('"', '\'') is a
# char literal and is consumed whole; any other ' is a lifetime
# tick and is skipped singly. Byte strings (b"...") and C strings
# (c"...") tokenize like regular strings; raw byte/C strings
# (br"...", cr#"..."#) like raw strings.
#
# Argument contract (#3352): the whole command line is
#
#   check-rust-string-escapes.py [ROOT ...]
#
# There are no flags or options. Every ROOT is accounted for before
# any file is read: an argument starting with "-" is a usage error,
# and each ROOT must name an existing directory or an existing
# regular .rs file. A usage error names the offending argument
# (repr-quoted, so a newline-bearing argument cannot forge output
# lines, cf. #23863) and exits 2. With no ROOT, the repository root
# (three levels above this script) is scanned. A directory ROOT is
# walked for *.rs. Exit 0 when clean, 1 when any finding is printed.
import pathlib
import stat
import sys


def usage_error(arg, why):
    print(
        f"check-rust-string-escapes.py: usage error: {why}: {arg!r}",
        file=sys.stderr,
    )
    print("usage: check-rust-string-escapes.py [ROOT ...]", file=sys.stderr)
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
        elif path.is_file() and path.suffix == ".rs":
            roots.append(path)
        else:
            return None, usage_error(arg, "not a directory or .rs file")
    if not roots:
        roots = [pathlib.Path(__file__).resolve().parents[3]]
    return roots, 0


def is_ident_char(ch):
    return ch == "_" or ch.isalnum()


def check_after_close(text, start, end, findings):
    # The two adjacency signatures, checked at the character just
    # past a closed string literal of any kind.
    if end < len(text):
        ch = text[end]
        if is_ident_char(ch):
            findings.append(
                (
                    start,
                    "string literal immediately followed by "
                    f"identifier character {ch!r} "
                    "(stripped \\\" escape?)",
                )
            )
        elif ch == '"':
            findings.append(
                (
                    start,
                    "string literal immediately followed by "
                    "an adjacent quote "
                    "(stripped \\\" escape?)",
                )
            )
    return end


def consume_string(text, start, findings):
    # Regular, byte (b"..") or C (c"..") string: text[start] is the
    # opening quote. Escapes consume two characters; newlines are
    # content; only end of file leaves a string unterminated.
    n = len(text)
    j = start + 1
    while j < n:
        ch = text[j]
        if ch == "\\":
            j += 2
        elif ch == '"':
            return check_after_close(text, start, j + 1, findings)
        else:
            j += 1
    findings.append((start, "unterminated string literal"))
    return n


def consume_raw_string(text, start, quote, hashes, findings):
    # Raw string: text[quote] is the opening quote, preceded by
    # r/br/cr and `hashes` '#' characters. The literal ends at a
    # quote followed by exactly `hashes` '#'; every other quote is
    # content (r#""friend_accept""# carries its quotes as content).
    n = len(text)
    j = quote + 1
    while j < n:
        if text[j] == '"':
            k = j + 1
            seen = 0
            while k < n and seen < hashes and text[k] == "#":
                seen += 1
                k += 1
            if seen == hashes:
                return check_after_close(text, start, k, findings)
            j += 1
        else:
            j += 1
    findings.append((start, "unterminated raw string literal"))
    return n


def consume_char_or_lifetime(text, i):
    # Returns the index just past a char literal, or i + 1 for a
    # lifetime tick. Char literals carry no finding of their own;
    # consuming them keeps a '"' or '\'' inside from ever being
    # mistaken for a string delimiter.
    n = len(text)
    if i + 1 < n and text[i + 1] == "\\":
        # Escape form: '\n', '\'', '\\', '\u{...}'. Consume
        # escape-aware to the closing quote; resync at a newline.
        j = i + 1
        while j < n:
            ch = text[j]
            if ch == "\\":
                j += 2
            elif ch == "'":
                return j + 1
            elif ch == "\n":
                return j
            else:
                j += 1
        return n
    if i + 2 < n and text[i + 1] not in "'\n" and text[i + 2] == "'":
        # Single-character form: 'a', '"', ' '.
        return i + 3
    return i + 1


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
            # Block comments nest in Rust: track depth so a quoted
            # string inside an inner comment is never code.
            depth = 1
            j = i + 2
            while j < n and depth:
                pair = text[j : j + 2]
                if pair == "/*":
                    depth += 1
                    j += 2
                elif pair == "*/":
                    depth -= 1
                    j += 2
                else:
                    j += 1
            i = j
        elif text[i] == '"':
            i = consume_string(text, i, findings)
        elif text[i] == "'":
            i = consume_char_or_lifetime(text, i)
        elif text[i] == "_" or text[i].isalpha():
            # Identifier (maximal munch, so the r/b/c of a longer
            # name is never a string prefix). Only the exact
            # prefixes r, br, cr (raw), b, c (byte/C) introduce a
            # string, and only when a quote (after any '#' run for
            # the raw forms) follows immediately.
            j = i + 1
            while j < n and is_ident_char(text[j]):
                j += 1
            ident = text[i:j]
            if ident in ("r", "br", "cr"):
                k = j
                hashes = 0
                while k < n and text[k] == "#":
                    hashes += 1
                    k += 1
                if k < n and text[k] == '"':
                    i = consume_raw_string(text, i, k, hashes, findings)
                else:
                    # r#name raw identifier, or a bare prefix word:
                    # the '#' run is inert; resume after the ident.
                    i = j
            elif ident in ("b", "c") and j < n and text[j] == '"':
                i = consume_string(text, j, findings)
            else:
                i = j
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
            for path in sorted(root.rglob("*.rs")):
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
            f"in {len(files)} Rust files scanned",
            file=sys.stderr,
        )
        return 1
    print(f"PASS: no stripped-escape corruption in {len(files)} Rust files")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
