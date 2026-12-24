#!/usr/bin/env python3
"""Guard for secret-bearing chunk remediation (#12406).

Every Atlas chunk is classified; secret-bearing chunks are never
exported unredacted, redaction carries a proof hash, and no copy of a
secret-bearing chunk survives in the monolith or a local replica
without being named in the remediation record.
"""

from __future__ import annotations

CLASSIFICATIONS = ("public", "internal", "secret")


def check_chunks(record: dict) -> list[str]:
    findings: list[str] = []
    for chunk in record.get("chunks") or ():
        cls = chunk.get("classification")
        if cls not in CLASSIFICATIONS:
            findings.append(f"chunk {chunk.get('id')} is unclassified")
            continue
        if cls == "secret":
            if chunk.get("exported") and not chunk.get("redacted"):
                findings.append(
                    f"secret chunk {chunk.get('id')} exported unredacted"
                )
            if chunk.get("redacted") and not chunk.get("redaction_proof_hash"):
                findings.append(
                    f"redacted chunk {chunk.get('id')} has no proof hash"
                )
            for copy in chunk.get("copies") or ():
                if not copy.get("named_in_remediation"):
                    findings.append(
                        f"secret chunk {chunk.get('id')} copy in "
                        f"{copy.get('location')} is unnamed in remediation"
                    )
    if not record.get("remediation_receipt"):
        findings.append("remediation run has no receipt")
    return findings


def _good() -> dict:
    return {
        "chunks": [
            {"id": "a", "classification": "public", "exported": True},
            {
                "id": "b",
                "classification": "secret",
                "exported": True,
                "redacted": True,
                "redaction_proof_hash": "sha256:x",
                "copies": [{"location": "monolith", "named_in_remediation": True}],
            },
        ],
        "remediation_receipt": "rem-r1",
    }


if __name__ == "__main__":
    assert check_chunks(_good()) == []
    print("secret_chunk_redaction_proof_guard self-check OK")
