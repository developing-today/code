#!/usr/bin/env python3
"""PM-stack prompt widget submission core (#10032, slice S1).

Pure, host-independent policy behind the generic prompt widget:
scope/target/mode validation for the seven primary pages, async
submission records ({id, status: queued, queueItemId}) with
idempotency so a double submit enqueues once, status transitions
that never leave a terminal state, and a bounded sync-block mode.
Rendering, routes and the file-backed store are host wiring.
"""

from __future__ import annotations

PAGES = {"overview", "today", "needs-you", "program", "queue", "roadmap", "board"}
SCOPES = {"page", "section", "stack", "agent"}
TARGETS = {"claude", "muse", "pool:auto"}
MODES = {"async", "sync-block"}
MAX_TEXT = 8000
MAX_SYNC_TIMEOUT_S = 120
TRANSITIONS = {
    "queued": {"running", "failed"},
    "running": {"done", "failed"},
    "done": set(),
    "failed": set(),
}


class PromptWidgetError(ValueError):
    pass


def validate_submission(sub):
    if not isinstance(sub, dict):
        raise PromptWidgetError("submission must be an object")
    text = sub.get("text")
    if not isinstance(text, str) or not text.strip():
        raise PromptWidgetError("prompt text required")
    if len(text) > MAX_TEXT:
        raise PromptWidgetError(f"prompt text exceeds {MAX_TEXT} chars")
    scope = sub.get("scope", "page")
    if scope not in SCOPES:
        raise PromptWidgetError(f"unknown scope {scope!r}")
    if scope in ("page", "section"):
        if sub.get("page") not in PAGES:
            raise PromptWidgetError(f"page must be one of {sorted(PAGES)}")
    if scope == "section" and not sub.get("row_id"):
        raise PromptWidgetError("section scope requires a row_id")
    if scope == "agent" and not sub.get("agent"):
        raise PromptWidgetError("agent scope requires an agent")
    target = sub.get("target", "pool:auto")
    if target not in TARGETS:
        raise PromptWidgetError(f"unknown target {target!r}")
    mode = sub.get("mode", "async")
    if mode not in MODES:
        raise PromptWidgetError(f"unknown mode {mode!r}")
    if mode == "sync-block":
        timeout = sub.get("timeout_s")
        if (
            not isinstance(timeout, (int, float))
            or isinstance(timeout, bool)
            or not 0 < timeout <= MAX_SYNC_TIMEOUT_S
        ):
            raise PromptWidgetError(
                f"sync-block requires 0 < timeout_s <= {MAX_SYNC_TIMEOUT_S}"
            )
    if not sub.get("idempotency_key"):
        raise PromptWidgetError("idempotency_key required")
    return {
        "text": text.strip(),
        "scope": scope,
        "page": sub.get("page"),
        "row_id": sub.get("row_id"),
        "agent": sub.get("agent"),
        "target": target,
        "mode": mode,
        "idempotency_key": sub["idempotency_key"],
    }


class PromptStore:
    """In-memory model of the file-backed store's contract."""

    def __init__(self):
        self._by_id = {}
        self._by_key = {}
        self._seq = 0

    def submit(self, sub, queue_item_id=None):
        clean = validate_submission(sub)
        key = clean["idempotency_key"]
        if key in self._by_key:
            return dict(self._by_key[key])
        if clean["mode"] == "async" and not queue_item_id:
            raise PromptWidgetError("async submission requires a queue item id")
        self._seq += 1
        record = {
            "id": f"prompt-{self._seq}",
            "status": "queued",
            "queueItemId": queue_item_id,
            **clean,
        }
        self._by_id[record["id"]] = record
        self._by_key[key] = record
        return dict(record)

    def status(self, prompt_id):
        record = self._by_id.get(prompt_id)
        if record is None:
            raise PromptWidgetError("unknown prompt id")
        return {
            "id": record["id"],
            "status": record["status"],
            "queueItemId": record["queueItemId"],
        }

    def transition(self, prompt_id, new_status):
        record = self._by_id.get(prompt_id)
        if record is None:
            raise PromptWidgetError("unknown prompt id")
        if new_status not in TRANSITIONS[record["status"]]:
            raise PromptWidgetError(f"cannot move {record['status']} -> {new_status}")
        record["status"] = new_status
        return self.status(prompt_id)


def _self_check():
    store = PromptStore()
    rec = store.submit(
        {"text": "hi", "page": "today", "idempotency_key": "k1"}, queue_item_id="q1"
    )
    assert rec["status"] == "queued" and rec["queueItemId"] == "q1"
    assert (
        store.submit(
            {"text": "hi", "page": "today", "idempotency_key": "k1"}, queue_item_id="q2"
        )["id"]
        == rec["id"]
    )
    print("prompt_widget_policy self-check ok")


if __name__ == "__main__":
    _self_check()
