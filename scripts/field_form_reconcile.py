#!/usr/bin/env python3
"""Offline field-form reconciliation core (#22589).

Versioned forms with required fields, branching questions and explicit
skip values; camera/location are opt-in and replaceable by typed notes.
Submitting twice across a lost acknowledgement yields one durable
response; a form revision never silently coerces an older draft; local
storage is bounded; JSON export is lossless and CSV keeps Unicode.
Host wiring stays on #22589.
"""

from __future__ import annotations

import csv
import io
import json
from copy import deepcopy

SKIP = {"__skip__": True}
MAX_DRAFT_BYTES = 256 * 1024


def _attachment_answer_allowed(answer):
    """A note replaces the attachment; it does not consent to its data."""
    if not isinstance(answer, dict):
        return False
    opt_in = answer.get("opt_in", False)
    if opt_in is True:
        return True
    note = answer.get("note")
    return (
        opt_in is False
        and answer.keys() <= {"note", "opt_in"}
        and isinstance(note, str)
        and bool(note.strip())
    )


class Form:
    def __init__(self, form_id, version, fields):
        # fields: [{name, required, kind, visible_if=(field, value)}]
        self.form_id, self.version, self.fields = form_id, version, fields

    def visible(self, answers):
        out = []
        for f in self.fields:
            cond = f.get("visible_if")
            if cond is None or answers.get(cond[0]) == cond[1]:
                out.append(f)
        return out

    def validate(self, answers):
        if not isinstance(answers, dict) or any(
            not isinstance(key, str) for key in answers
        ):
            return ["invalid-answer-map"]
        declared = {f["name"] for f in self.fields}
        errors = [f"unknown-field:{name}" for name in sorted(answers.keys() - declared)]
        visible = {f["name"] for f in self.visible(answers)}
        for f in self.fields:
            name, val = f["name"], answers.get(f["name"])
            if name in visible:
                if f.get("required") and (val is None or val == "" or val == SKIP):
                    errors.append(f"required:{name}")
                if f.get("kind") in ("camera", "location") and val not in (None, SKIP):
                    if not _attachment_answer_allowed(val):
                        errors.append(f"opt-in-or-note:{name}")
            elif val not in (None, SKIP):
                errors.append(f"hidden-answered:{name}")
        return errors


class Reconciler:
    def __init__(self, form, max_bytes=MAX_DRAFT_BYTES):
        self.form = form
        self.max_bytes = max_bytes
        self.responses = {}  # idempotency_key -> receipt

    def submit(self, draft_id, form_version, answers, idempotency_key, migrations=None):
        if idempotency_key in self.responses:
            receipt = deepcopy(self.responses[idempotency_key])
            receipt["duplicate"] = True
            return receipt
        if not isinstance(answers, dict) or any(
            not isinstance(key, str) for key in answers
        ):
            return {"ok": False, "refusal": "invalid", "errors": ["invalid-answer-map"]}
        if form_version != self.form.version:
            mig = (migrations or {}).get(form_version)
            if mig is None:
                return {"ok": False, "refusal": "form-revision-no-silent-coercion"}
            answers = mig(deepcopy(answers))
        # A migration must still produce a valid answer map. Do not accept
        # non-JSON values or silently coerce undeclared keys.
        if not isinstance(answers, dict) or any(
            not isinstance(key, str) for key in answers
        ):
            return {"ok": False, "refusal": "invalid", "errors": ["invalid-answer-map"]}
        try:
            blob = json.dumps(answers, ensure_ascii=False, allow_nan=False).encode()
            if json.loads(blob) != answers:
                raise ValueError("answer would be coerced by JSON")
        except (TypeError, ValueError, UnicodeError, RecursionError):
            return {
                "ok": False,
                "refusal": "invalid",
                "errors": ["invalid-json-answer"],
            }
        if len(blob) > self.max_bytes:
            return {"ok": False, "refusal": "draft-storage-bound"}
        errors = self.form.validate(answers)
        if errors:
            return {"ok": False, "refusal": "invalid", "errors": errors}
        receipt = {
            "ok": True,
            "duplicate": False,
            "draft_id": draft_id,
            "response_id": f"resp-{len(self.responses) + 1}",
            "answers": deepcopy(answers),
        }
        # The working draft and acknowledgments belong to the caller, not
        # the accepted snapshot retained for retry and export.
        self.responses[idempotency_key] = receipt
        return deepcopy(receipt)

    def export_json(self):
        return json.dumps(
            [r["answers"] for r in self.responses.values()],
            ensure_ascii=False,
            sort_keys=True,
        )

    def export_csv(self):
        names = [f["name"] for f in self.form.fields]
        out = io.StringIO()
        w = csv.DictWriter(out, fieldnames=names, extrasaction="ignore")
        w.writeheader()
        attachments = {
            f["name"]
            for f in self.form.fields
            if f.get("kind") in ("camera", "location")
        }
        for r in self.responses.values():
            row = {}
            for k, v in r["answers"].items():
                if k in attachments:
                    # The lossless JSON carries opted-in payloads. CSV keeps
                    # only the human-authored note, not a blob or coordinates.
                    if isinstance(v, dict) and isinstance(v.get("note"), str):
                        row[k] = v["note"]
                elif not isinstance(v, (dict, list)):
                    row[k] = "" if v == SKIP else v
            w.writerow(row)
        return out.getvalue()

    def attachment_omissions(self, answers):
        return [
            f["name"]
            for f in self.form.fields
            if f.get("kind") in ("camera", "location")
            and answers.get(f["name"]) in (None, SKIP)
        ]


def _demo_form():
    return Form(
        "inspection",
        2,
        [
            {"name": "site", "required": True},
            {"name": "hazard", "required": True},
            {
                "name": "hazard_detail",
                "required": True,
                "visible_if": ("hazard", "yes"),
            },
            {"name": "photo", "kind": "camera"},
        ],
    )


def _self_check():
    r = Reconciler(_demo_form())
    a = {"site": "café", "hazard": "no", "hazard_detail": SKIP, "photo": SKIP}
    assert r.submit("d1", 2, a, "k1")["ok"]
    assert r.submit("d1", 2, a, "k1")["duplicate"]
    assert len(r.responses) == 1
    print("field_form_reconcile self-check ok")


if __name__ == "__main__":
    _self_check()
