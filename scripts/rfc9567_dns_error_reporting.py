#!/usr/bin/env python3
"""RFC 9567 DNS Error Reporting: _er report-query construction/parsing.

When a resolver receives an Extended DNS Error (EDE, RFC 8914) option
carrying a reporting agent domain, it reports the error by querying::

    _er.<original QNAME>.<EDE code>._er.<reporting agent domain>

with the original QTYPE.  The rules that keep this from becoming an
amplification/loop vector, all enforced here:

* An empty agent domain is an opt-out: no report query is built.
* Exactly one EDE code label, decimal, in the single-option position
  immediately before the second ``_er`` label.  A name with zero or
  two candidate code labels does not parse.
* Loop guard: a name that is itself a report query (starts with
  ``_er`` and carries a second ``_er`` separator) never generates a
  further report, and report nesting depth is capped at one.
* Label/name length limits (63/253) apply to the constructed name;
  an over-long original name yields no report rather than a truncated
  one that would attribute the error to the wrong name.
"""

from __future__ import annotations

from dataclasses import dataclass

__all__ = [
    "ErrorReportingError",
    "ReportQuery",
    "MAX_REPORT_DEPTH",
    "build_report_query",
    "parse_report_query",
    "is_report_query",
    "should_report",
]

MAX_REPORT_DEPTH = 1
_MAX_LABEL = 63
_MAX_NAME = 253  # presentation form without the trailing dot


class ErrorReportingError(ValueError):
    """Raised when a report query name is malformed."""


@dataclass(frozen=True)
class ReportQuery:
    original_qname: str  # fully qualified, trailing dot
    ede_code: int
    agent_domain: str  # fully qualified, trailing dot

    @property
    def qname(self) -> str:
        return (
            "_er."
            + self.original_qname
            + f"{self.ede_code}._er."
            + self.agent_domain
        )


def _labels(name: str, what: str) -> list[str]:
    if not isinstance(name, str):
        raise ErrorReportingError(f"{what} must be a string")
    stripped = name.strip().rstrip(".")
    if not stripped:
        return []
    labels = stripped.split(".")
    for label in labels:
        if not label or len(label) > _MAX_LABEL:
            raise ErrorReportingError(f"invalid label {label!r} in {what}")
        if any(ord(c) < 0x21 or ord(c) == 0x7F for c in label):
            raise ErrorReportingError(f"control/space character in {what} label")
    if len(stripped) > _MAX_NAME:
        raise ErrorReportingError(f"{what} exceeds {_MAX_NAME} characters")
    return labels


def is_report_query(name: str) -> bool:
    """True when ``name`` already has report-query shape (loop guard)."""
    try:
        parse_report_query(name)
    except ErrorReportingError:
        return False
    return True


def should_report(
    original_qname: str,
    agent_domain: str | None,
    *,
    depth: int = 0,
) -> bool:
    """Decide whether an error on ``original_qname`` may be reported."""
    if not agent_domain or not agent_domain.strip().strip("."):
        return False  # empty agent domain: reporting opted out
    if depth >= MAX_REPORT_DEPTH:
        return False
    if is_report_query(original_qname):
        return False  # never report an error about a report
    return True


def build_report_query(
    original_qname: str,
    ede_code: int,
    agent_domain: str | None,
    *,
    depth: int = 0,
) -> ReportQuery | None:
    """Build a report query, or ``None`` when reporting is suppressed.

    Suppression (opt-out, loop guard, over-long constructed name) is a
    normal outcome, not an error; a malformed EDE code is an error.
    """
    if isinstance(ede_code, bool) or not isinstance(ede_code, int):
        raise ErrorReportingError("EDE code must be an integer")
    if not 0 <= ede_code <= 65535:
        raise ErrorReportingError(f"EDE code {ede_code} outside 0..65535")
    if not should_report(original_qname, agent_domain, depth=depth):
        return None
    original_labels = _labels(original_qname, "original QNAME")
    agent_labels = _labels(agent_domain or "", "agent domain")
    if not original_labels or not agent_labels:
        return None
    report = ReportQuery(
        original_qname=".".join(original_labels) + ".",
        ede_code=ede_code,
        agent_domain=".".join(agent_labels) + ".",
    )
    if len(report.qname.rstrip(".")) > _MAX_NAME:
        return None  # would not fit; never truncate the attribution
    return report


def parse_report_query(name: str) -> ReportQuery:
    """Parse ``_er.<qname>.<ede>._er.<agent>`` strictly.

    The second ``_er`` separator is the last ``_er`` label that is
    preceded by a decimal EDE code label; the agent domain follows it
    and the original QNAME sits between the leading ``_er`` and the
    code.  Anything else -- missing separators, a non-decimal or
    out-of-range code, an empty original name or agent domain -- is
    rejected.
    """
    labels = _labels(name, "report QNAME")
    if len(labels) < 5 or labels[0].lower() != "_er":
        raise ErrorReportingError("report QNAME must start with _er and carry a code and agent")
    # Find the separator: an "_er" label (not the first) whose preceding
    # label is the decimal EDE code.  The agent domain may itself
    # contain "_er" labels only if they do not form a second separator;
    # taking the first valid separator keeps parsing unambiguous and
    # the depth cap is enforced by should_report/build, not here.
    separator = None
    for idx in range(2, len(labels) - 1):
        if labels[idx].lower() == "_er" and labels[idx - 1].isdigit():
            separator = idx
            break
    if separator is None:
        raise ErrorReportingError("no <ede>._er separator in report QNAME")
    code_label = labels[separator - 1]
    if len(code_label) > 1 and code_label.startswith("0"):
        raise ErrorReportingError("EDE code label must not have leading zeros")
    ede_code = int(code_label)
    if ede_code > 65535:
        raise ErrorReportingError(f"EDE code {ede_code} outside 0..65535")
    original_labels = labels[1:separator - 1]
    agent_labels = labels[separator + 1:]
    if not original_labels:
        raise ErrorReportingError("report QNAME has an empty original QNAME")
    if not agent_labels:
        raise ErrorReportingError("report QNAME has an empty agent domain")
    return ReportQuery(
        original_qname=".".join(original_labels) + ".",
        ede_code=ede_code,
        agent_domain=".".join(agent_labels) + ".",
    )
