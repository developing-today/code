#!/usr/bin/env python3
"""Content-Disposition download guard (#23716).

Pure audit over declared file-download endpoints: every endpoint
must emit ``Content-Disposition: attachment`` plus
``X-Content-Type-Options: nosniff``, an ASCII-safe ``filename``
(no controls, quotes, or path separators) and an RFC 5987
``filename*`` UTF-8 form.  Returns finding strings.
"""

import re

UNSAFE = re.compile(r'[\x00-\x1f\x7f"\\/]')


def audit(endpoints):
    findings = []
    for e in endpoints:
        name = e.get("name", "<unnamed>")
        disp = (e.get("disposition") or "").lower()
        if disp != "attachment":
            findings.append(f"{name}: Content-Disposition {disp!r} != 'attachment'")
        if not e.get("nosniff"):
            findings.append(f"{name}: missing X-Content-Type-Options: nosniff")
        fn = e.get("filename") or ""
        if not fn:
            findings.append(f"{name}: missing ASCII filename")
        else:
            if UNSAFE.search(fn):
                findings.append(
                    f"{name}: filename {fn!r} has controls/quotes/separators"
                )
            if fn in (".", "..") or fn.startswith("../") or "/../" in fn:
                findings.append(f"{name}: filename {fn!r} is a traversal path")
            if any(ord(c) > 127 for c in fn):
                findings.append(
                    f"{name}: filename {fn!r} is not ASCII; "
                    "non-ASCII belongs in filename*"
                )
            if fn != fn.strip() or fn.endswith("."):
                findings.append(
                    f"{name}: filename {fn!r} has trailing space/dot "
                    "(Windows truncation hazard)"
                )
        star = e.get("filename_star") or ""
        if not star:
            findings.append(f"{name}: missing RFC 5987 filename*")
        elif not star.lower().startswith("utf-8''"):
            findings.append(f"{name}: filename* {star!r} does not start with utf-8''")
        elif UNSAFE.search(star[7:].replace("%2F", "").replace("%5C", "")):
            findings.append(
                f"{name}: filename* {star!r} carries unencoded "
                "controls/quotes/separators"
            )
        if e.get("user_controlled") and disp == "inline":
            findings.append(f"{name}: user-controlled download served inline")
    return findings


def _self_check():
    good = [
        {
            "name": "dl",
            "disposition": "attachment",
            "nosniff": True,
            "filename": "report.pdf",
            "filename_star": "utf-8''report.pdf",
        }
    ]
    assert audit(good) == [], audit(good)
    assert audit([{"name": "x", "disposition": "inline"}])
    print("content_disposition_guard self-check ok")


if __name__ == "__main__":
    _self_check()
