#!/usr/bin/env python3
"""Atlas batch enrichment runner (#37138).

After-the-fact enrichment over Atlas records: classification/topics/tags
via a hosted model, spend-capped in code.

HOLD (Drew, 2027-01-02 02:59 CST): leave this runner set up as-is —
it is free when not running — but do NOT wire it up for use. GCP
credit use is undecided. No schedule, Actions workflow, or other
automation may invoke it, and --execute must not be run, until Drew
decides otherwise. Constant Atlas enrichment runs on the separate
Workers AI Clef-flash loop (scripts/atlas/enrichment/enrich.py).

Hard rules enforced here, not by convention:
- Secret-tier records are never sent to a hosted model (refused, counted).
- Monthly budget cap (default $100 = the credit) and per-run cap are
  checked against a persistent ledger BEFORE each batch; a batch that
  would cross either cap is refused whole, never partially billed.
- Idempotent: records already stamped with the same model+prompt version
  are skipped, so reruns and backfill overlap safely.
- Dry-run is the default; --execute is required to call a provider.

Input: JSONL, one record per line: {"id", "text", "sensitivity",
optional "enrichment": {"model", "prompt_version", ...}}.
Output: JSONL of enriched records (input fields preserved, enrichment
stamped) plus a coverage/cost report on stdout as JSON.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import urllib.request
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path

PROMPT_VERSION = "enrich-v1"
DEFAULT_MODEL = "gemini-3.5-flash-lite"
# USD per 1M tokens, list price checked 2027-01-02 (Gemini Flash-Lite
# class). Conservative: over-estimating cost only tightens the cap.
PRICE_PER_MTOK = {"input": 0.10, "output": 0.40}
SECRET_TIERS = {"secret", "sensitive", "secret-bearing", "local-only"}
DEFAULT_MONTHLY_CAP_USD = 100.0  # the Ultra GCP credit; no top-ups
DEFAULT_RUN_CAP_USD = 5.0


@dataclass
class Ledger:
    """Persistent spend ledger; one JSON file, month-keyed totals."""

    path: Path
    months: dict = field(default_factory=dict)

    @classmethod
    def load(cls, path: Path) -> "Ledger":
        if path.exists():
            return cls(path, json.loads(path.read_text()).get("months", {}))
        return cls(path)

    def spent(self, month: str) -> float:
        return float(self.months.get(month, {}).get("usd", 0.0))

    def record(self, month: str, usd: float, records: int) -> None:
        entry = self.months.setdefault(month, {"usd": 0.0, "records": 0, "runs": 0})
        entry["usd"] = round(entry["usd"] + usd, 6)
        entry["records"] += records
        entry["runs"] += 1
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self.path.write_text(json.dumps({"months": self.months}, indent=2) + "\n")


def estimate_usd(records: list[dict]) -> float:
    """Conservative pre-flight estimate: ~4 chars/token in, 200 out each."""
    in_tok = sum(len(r.get("text", "")) for r in records) / 4 + 300 * len(records)
    out_tok = 200 * len(records)
    return (in_tok * PRICE_PER_MTOK["input"] + out_tok * PRICE_PER_MTOK["output"]) / 1e6


def actual_usd(usage: dict) -> float:
    return (
        usage.get("promptTokenCount", 0) * PRICE_PER_MTOK["input"]
        + usage.get("candidatesTokenCount", 0) * PRICE_PER_MTOK["output"]
    ) / 1e6


def eligible(records: list[dict], model: str) -> tuple[list[dict], dict]:
    """Split input into to-enrich vs skipped, with reasons counted."""
    todo, skipped = [], {"secret_tier": 0, "already_enriched": 0, "empty": 0}
    for r in records:
        if str(r.get("sensitivity", "")).lower() in SECRET_TIERS:
            skipped["secret_tier"] += 1
        elif not str(r.get("text", "")).strip():
            skipped["empty"] += 1
        else:
            stamp = r.get("enrichment") or {}
            if stamp.get("model") == model and stamp.get("prompt_version") == PROMPT_VERSION:
                skipped["already_enriched"] += 1
            else:
                todo.append(r)
    return todo, skipped


def gemini_enrich(records: list[dict], model: str, api_key: str) -> tuple[list[dict], float]:
    """One batched call: many records, one shared instruction prefix."""
    items = [{"id": r["id"], "text": r["text"][:4000]} for r in records]
    prompt = (
        "Classify each record. Reply with ONLY a JSON array, one object per "
        "record: {\"id\", \"topics\": [up to 5 short strings], \"tags\": [up to 8 "
        "short strings], \"summary\": one sentence}. Records:\n"
        + json.dumps(items)
    )
    body = json.dumps(
        {
            "contents": [{"parts": [{"text": prompt}]}],
            "generationConfig": {"responseMimeType": "application/json"},
        }
    ).encode()
    req = urllib.request.Request(
        f"https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent",
        data=body,
        headers={"x-goog-api-key": api_key, "Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=120) as resp:
        payload = json.load(resp)
    text = payload["candidates"][0]["content"]["parts"][0]["text"]
    by_id = {row["id"]: row for row in json.loads(text)}
    now = datetime.now(timezone.utc).isoformat()
    out = []
    for r in records:
        row = by_id.get(r["id"], {})
        out.append(
            {
                **r,
                "enrichment": {
                    "model": model,
                    "prompt_version": PROMPT_VERSION,
                    "topics": row.get("topics", []),
                    "tags": row.get("tags", []),
                    "summary": row.get("summary", ""),
                    "enriched_at": now,
                },
            }
        )
    return out, actual_usd(payload.get("usageMetadata", {}))


def run(args: argparse.Namespace) -> dict:
    records = [json.loads(line) for line in Path(args.input).read_text().splitlines() if line.strip()]
    todo, skipped = eligible(records, args.model)
    todo = todo[: args.batch_size]
    month = datetime.now(timezone.utc).strftime("%Y-%m")
    ledger = Ledger.load(Path(args.ledger))
    estimate = estimate_usd(todo)
    report = {
        "input": len(records),
        "skipped": skipped,
        "batch": len(todo),
        "estimate_usd": round(estimate, 6),
        "month": month,
        "month_spent_usd": ledger.spent(month),
        "monthly_cap_usd": args.monthly_cap,
        "run_cap_usd": args.run_cap,
        "executed": False,
    }
    if estimate > args.run_cap:
        report["refused"] = "estimate exceeds per-run cap"
        return report
    if ledger.spent(month) + estimate > args.monthly_cap:
        report["refused"] = "estimate exceeds monthly cap (credit); no top-ups"
        return report
    if not args.execute:
        report["refused"] = "dry-run (pass --execute to call the provider)"
        return report
    api_key = os.environ.get("GEMINI_API_KEY", "")
    if not api_key:
        report["refused"] = "GEMINI_API_KEY not set (fetch by name from the secrets door)"
        return report
    enriched, spent = gemini_enrich(todo, args.model, api_key)
    ledger.record(month, spent, len(enriched))
    if args.output:
        with open(args.output, "a") as fh:
            for row in enriched:
                fh.write(json.dumps(row) + "\n")
    report.update(executed=True, spent_usd=round(spent, 6), enriched=len(enriched))
    return report


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--input", required=True, help="JSONL records")
    p.add_argument("--output", help="append enriched JSONL here")
    p.add_argument("--ledger", default="enrich-ledger.json")
    p.add_argument("--model", default=DEFAULT_MODEL)
    p.add_argument("--batch-size", type=int, default=50)
    p.add_argument("--monthly-cap", type=float, default=DEFAULT_MONTHLY_CAP_USD)
    p.add_argument("--run-cap", type=float, default=DEFAULT_RUN_CAP_USD)
    p.add_argument("--execute", action="store_true", help="actually call the provider")
    print(json.dumps(run(p.parse_args()), indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
