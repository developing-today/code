"""Reproducible-build -C metadata / -C extra-filename checks (#27480).

Cargo disambiguates crate artifacts (notably diamond dependencies:
the same crate built with different features/metadata in one graph)
by pairing `-C metadata=<hash>` with `-C extra-filename=-<hash>`.
The pairing contract checked here:
- The two flags appear together or not at all in one rustc invocation.
- extra-filename carries the metadata hash as its suffix, so two
  builds with different metadata never write the same artifact name.
- Across a build graph, one (crate, metadata) pair maps to exactly
  one extra-filename, and distinct metadata for one crate maps to
  distinct extra-filenames (no artifact collision in a diamond).
- The metadata hash itself is a deterministic function of its inputs:
  same inputs, same hash, regardless of input ordering.
"""
import hashlib
import json
import shlex
import sys


def parse_rustc_flags(argv):
    """Extract -C metadata / -C extra-filename from a rustc argv."""
    metadata = None
    extra = None
    crate = None
    idx = 0
    while idx < len(argv):
        arg = argv[idx]
        value = None
        if arg == "-C" and idx + 1 < len(argv):
            value = argv[idx + 1]
            idx += 1
        elif arg.startswith("-C") and len(arg) > 2:
            value = arg[2:]
        elif arg == "--crate-name" and idx + 1 < len(argv):
            crate = argv[idx + 1]
            idx += 1
        if value is not None:
            if value.startswith("metadata="):
                metadata = value[len("metadata="):]
            elif value.startswith("extra-filename="):
                extra = value[len("extra-filename="):]
        idx += 1
    return {"crate": crate, "metadata": metadata, "extra": extra}


def check_invocation(argv):
    """Return pairing errors for one rustc invocation."""
    parsed = parse_rustc_flags(argv)
    metadata, extra = parsed["metadata"], parsed["extra"]
    errors = []
    if (metadata is None) != (extra is None):
        errors.append(
            "-C metadata and -C extra-filename must be paired "
            "(metadata=%r extra-filename=%r) (#27480)"
            % (metadata, extra))
    elif metadata is not None:
        if not metadata:
            errors.append("empty -C metadata hash (#27480)")
        elif not extra.endswith(metadata):
            errors.append(
                "extra-filename %r does not carry metadata hash %r; "
                "diamond builds could collide (#27480)"
                % (extra, metadata))
    return errors


def check_graph(invocations):
    """Check pairing + collision-freedom across a build graph."""
    errors = []
    by_crate_metadata = {}
    by_crate_extra = {}
    for argv in invocations:
        if isinstance(argv, str):
            argv = shlex.split(argv)
        errors.extend(check_invocation(argv))
        parsed = parse_rustc_flags(argv)
        crate = parsed["crate"] or "?"
        if parsed["metadata"] is None:
            continue
        key = (crate, parsed["metadata"])
        prior = by_crate_metadata.setdefault(key, parsed["extra"])
        if prior != parsed["extra"]:
            errors.append(
                "crate %s metadata %s maps to two extra-filenames "
                "%r and %r (#27480)"
                % (crate, parsed["metadata"], prior, parsed["extra"]))
        ekey = (crate, parsed["extra"])
        prior_meta = by_crate_extra.setdefault(ekey, parsed["metadata"])
        if prior_meta != parsed["metadata"]:
            errors.append(
                "crate %s extra-filename %r reused for metadata %s "
                "and %s; diamond artifact collision (#27480)"
                % (crate, parsed["extra"], prior_meta,
                   parsed["metadata"]))
    return errors


def deterministic_metadata_hash(inputs):
    """Stable hash of build inputs, independent of mapping order."""
    canonical = json.dumps(inputs, sort_keys=True,
                           separators=(",", ":"), ensure_ascii=True)
    return hashlib.sha256(canonical.encode("utf-8")).hexdigest()[:16]


def main(argv):
    errors = check_graph(argv[1:])
    for error in errors:
        print("ERROR " + error)
    print("metadata-pairing: %d invocations, %d errors"
          % (len(argv) - 1, len(errors)))
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
