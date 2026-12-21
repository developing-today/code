#!/usr/bin/env python3
"""Compare explicit firmware baselines with offline captures (#1081/#1102).

Contract: firmware_audit.py --baseline FILE --captures FILE
Only these required value options and -h/--help are accepted. Parse strictly
(no abbreviations) before reading files; no subprocess, network or hardware IO.
JSON report goes to stdout. Exit 0: compliant; 1: drift/missing evidence;
2: usage, unreadable input, or invalid configuration (diagnostic on stderr).
"""

import argparse
import json
import math
from pathlib import Path
import re
import sys

VERSION_FIELDS = ("system.bios.version", "system.bmc.firmware_version")
SETTING_FIELD = re.compile(r"settings\.[A-Za-z0-9_-]+\Z")


class ConfigError(ValueError):
    """Input cannot safely be interpreted as an audit contract."""


def require(condition, message):
    if not condition:
        raise ConfigError(message)


def nonblank(value):
    return isinstance(value, str) and bool(value.strip())


def known(value):
    """False/zero are evidence; null/blank/empty lists are not."""
    if value is None:
        return False
    if isinstance(value, str):
        return nonblank(value)
    if isinstance(value, list):
        return bool(value) and all(known(item) for item in value)
    return True


def validate_value(value, field):
    if field in VERSION_FIELDS:
        require(
            value is None or isinstance(value, str),
            f"{field}: firmware versions must be strings or null",
        )
    elif isinstance(value, list):
        for item in value:
            require(
                not isinstance(item, (dict, list)),
                f"{field}: settings lists must contain only scalar values",
            )
            validate_value(item, field)
    else:
        require(
            value is None or type(value) in (str, bool, int, float),
            f"{field}: expected a JSON scalar or scalar list",
        )
        require(
            not isinstance(value, float) or math.isfinite(value),
            f"{field}: non-finite numbers are not allowed",
        )


def exact_equal(left, right):
    """JSON value equality with type identity (not Python's False == 0)."""
    if type(left) is not type(right):
        return False
    if isinstance(left, list):
        return len(left) == len(right) and all(
            exact_equal(a, b) for a, b in zip(left, right)
        )
    return left == right


def machines(document, label, *, baseline=False):
    require(isinstance(document, dict), f"{label}: expected an object")
    require(
        set(document) == {"schema_version", "machines"},
        f"{label}: only schema_version and machines are supported",
    )
    require(
        type(document["schema_version"]) is int and document["schema_version"] == 1,
        f"{label}: schema_version must be integer 1",
    )
    rows = document["machines"]
    require(isinstance(rows, list), f"{label}: machines must be an array")
    require(not baseline or bool(rows), "baseline: select at least one machine")
    result = {}
    for row in rows:
        require(isinstance(row, dict), f"{label}: machine must be an object")
        host = row.get("hostname")
        require(
            nonblank(host) and host == host.strip(),
            f"{label}: hostname must be a nonblank, unpadded string",
        )
        require(host not in result, f"{label}: duplicate machine {host}")
        result[host] = row
    return result


def validate_baseline(row):
    require(
        set(row) <= {"hostname", "expected", "exceptions"},
        f"{row['hostname']}: unknown baseline machine key",
    )
    expected = row.get("expected")
    require(isinstance(expected, dict), "expected must be a field/value object")
    require(
        all(field in expected for field in VERSION_FIELDS),
        "expected must explicitly select BIOS and BMC firmware versions",
    )
    require(
        any(SETTING_FIELD.fullmatch(field) for field in expected),
        "expected must explicitly select at least one settings field",
    )
    for field, value in expected.items():
        require(
            field in VERSION_FIELDS or SETTING_FIELD.fullmatch(field),
            f"unsupported baseline field: {field}",
        )
        validate_value(value, field)
        require(known(value), f"{field}: baseline values cannot be absent or empty")
    exceptions = row.get("exceptions", [])
    require(isinstance(exceptions, list), "exceptions must be an array")
    by_field = {}
    for exception in exceptions:
        require(
            isinstance(exception, dict)
            and set(exception) == {"field", "value", "reason"},
            "exception requires exactly field, value, reason",
        )
        field = exception["field"]
        require(
            isinstance(field, str) and field in expected,
            "exception must name a selected field",
        )
        require(field not in by_field, f"duplicate exception for {field}")
        require(nonblank(exception["reason"]), "exception requires a nonblank reason")
        validate_value(exception["value"], field)
        require(known(exception["value"]), "exception cannot excuse absent evidence")
        by_field[field] = exception
    return expected, by_field


def captured_value(row, field):
    value = row
    for part in field.split("."):
        if value is None:
            return None
        require(
            isinstance(value, dict), f"{field}: intermediate value must be an object"
        )
        value = value.get(part)
    validate_value(value, field)
    return value


def screenshot_refs(row):
    refs = row.get("screenshots")
    require(
        refs is None or isinstance(refs, list),
        "screenshots must be an array of reference strings or null",
    )
    if refs is not None:
        require(
            all(isinstance(ref, str) for ref in refs),
            "screenshots must contain only reference strings",
        )
    return refs


def compare(baseline, captures):
    """Return deterministic findings, or raise ConfigError; never invent values."""
    targets = machines(baseline, "baseline", baseline=True)
    observations = machines(captures, "captures")
    require(
        set(observations) <= set(targets),
        "captures contain machines not selected by baseline",
    )
    findings = []
    for host in sorted(targets):
        expected, exceptions = validate_baseline(targets[host])
        observed = observations.get(host, {})
        for field in sorted(expected):
            value = captured_value(observed, field)
            finding = {
                "machine": host,
                "field": field,
                "expected": expected[field],
                "observed": value,
            }
            if not known(value):
                finding.update(
                    status="missing-evidence", reason="value absent or empty"
                )
            elif exact_equal(value, expected[field]):
                finding["status"] = "match"
            elif field in exceptions and exact_equal(value, exceptions[field]["value"]):
                finding.update(
                    status="named-exception", reason=exceptions[field]["reason"]
                )
            else:
                finding.update(
                    status="drift", reason="value differs from explicit baseline"
                )
            findings.append(finding)
        refs = screenshot_refs(observed)
        finding = {
            "machine": host,
            "field": "screenshots",
            "expected": "nonempty reference strings",
            "observed": refs,
        }
        if known(refs):
            finding["status"] = "match"
        else:
            finding.update(
                status="missing-evidence",
                reason="screenshot references absent or empty",
            )
        findings.append(finding)
    return {
        "schema_version": 1,
        "compliant": all(f["status"] in ("match", "named-exception") for f in findings),
        "findings": findings,
    }


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate JSON key: {key}")
        result[key] = value
    return result


def reject_constant(value):
    raise ConfigError(f"non-finite JSON constant: {value}")


def load_json(path):
    return json.loads(
        Path(path).read_text(encoding="utf-8"),
        object_pairs_hook=unique_object,
        parse_constant=reject_constant,
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--baseline", required=True, metavar="FILE")
    parser.add_argument("--captures", required=True, metavar="FILE")
    args = parser.parse_args(argv)
    try:
        report = compare(load_json(args.baseline), load_json(args.captures))
    except (OSError, UnicodeError, ValueError, RecursionError) as error:
        print(f"firmware-audit: {error}", file=sys.stderr)
        return 2
    print(json.dumps(report, indent=2, allow_nan=False))
    return 0 if report["compliant"] else 1


if __name__ == "__main__":
    sys.exit(main())
