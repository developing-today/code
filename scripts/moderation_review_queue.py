#!/usr/bin/env python3
"""Moderation review-queue and appeal core (#21550).

Pure, deterministic state machine for the Level 4 moderation apps on
top of the landed id.label/1 records and shared mute-list model:
review queues (enqueue -> claim -> decide) and delist-transparency
appeals (actioned -> appealed -> upheld/overturned), with an
append-only transparency feed recording every transition.

Guards: one active item per (target, label value); decisions and
appeal resolutions require a reason; an appeal is resolved by someone
other than the original reviewer.  Roc app packaging and labeler
subscription wiring stay with the umbrella issue.
"""

ACTIONS = ("hide", "blur", "warn", "collapse", "allow")
ACTIVE_STATES = ("queued", "in_review", "appealed")


class QueueError(ValueError):
    """Invalid queue operation or transition."""


class ReviewQueue:
    def __init__(self):
        self._items = {}
        self._feed = []
        self._seq = 0

    def _record(self, item_id, actor, event, detail):
        self._seq += 1
        entry = {
            "seq": self._seq,
            "item": item_id,
            "actor": actor,
            "event": event,
            "detail": detail,
        }
        self._feed.append(entry)
        return entry

    def _get(self, item_id):
        if item_id not in self._items:
            raise QueueError(f"unknown review item {item_id!r}")
        return self._items[item_id]

    @staticmethod
    def _require_reason(reason, what):
        if not isinstance(reason, str) or not reason.strip():
            raise QueueError(f"{what} requires a non-empty reason")

    def enqueue(self, item_id, target_uri, label_val, reporter, priority=0):
        if item_id in self._items:
            raise QueueError(f"duplicate review item {item_id!r}")
        if not target_uri or not label_val or not reporter:
            raise QueueError("target_uri, label_val and reporter are required")
        for item in self._items.values():
            if (
                item["target_uri"] == target_uri
                and item["label_val"] == label_val
                and item["state"] in ACTIVE_STATES
            ):
                raise QueueError(
                    f"active item already exists for {target_uri} {label_val}"
                )
        item = {
            "id": item_id,
            "target_uri": target_uri,
            "label_val": label_val,
            "reporter": reporter,
            "priority": priority,
            "state": "queued",
            "reviewer": None,
            "action": None,
            "appeal": None,
            "enqueued_seq": self._seq + 1,
        }
        self._items[item_id] = item
        self._record(item_id, reporter, "enqueued", f"{label_val} on {target_uri}")
        return dict(item)

    def claim_next(self, reviewer):
        """Highest priority, then oldest; None when the queue is empty."""
        queued = [i for i in self._items.values() if i["state"] == "queued"]
        if not queued:
            return None
        item = sorted(queued, key=lambda i: (-i["priority"], i["enqueued_seq"]))[0]
        item["state"] = "in_review"
        item["reviewer"] = reviewer
        self._record(item["id"], reviewer, "claimed", "")
        return dict(item)

    def decide(self, item_id, reviewer, action, reason):
        item = self._get(item_id)
        if item["state"] != "in_review":
            raise QueueError(f"cannot decide item in state {item['state']}")
        if item["reviewer"] != reviewer:
            raise QueueError("only the claiming reviewer may decide")
        if action not in ACTIONS + ("dismiss",):
            raise QueueError(f"unknown moderation action {action!r}")
        self._require_reason(reason, "decision")
        item["action"] = action
        item["state"] = "dismissed" if action == "dismiss" else "actioned"
        self._record(item_id, reviewer, "decided", f"{action}: {reason}")
        return dict(item)

    def appeal(self, item_id, appellant, grounds):
        item = self._get(item_id)
        if item["state"] != "actioned":
            raise QueueError(f"cannot appeal item in state {item['state']}")
        self._require_reason(grounds, "appeal")
        item["state"] = "appealed"
        item["appeal"] = {"appellant": appellant, "grounds": grounds}
        self._record(item_id, appellant, "appealed", grounds)
        return dict(item)

    def resolve_appeal(self, item_id, resolver, uphold, reason):
        item = self._get(item_id)
        if item["state"] != "appealed":
            raise QueueError(f"cannot resolve appeal in state {item['state']}")
        if resolver == item["reviewer"]:
            raise QueueError(
                "appeal must be resolved by someone other than the reviewer"
            )
        self._require_reason(reason, "appeal resolution")
        item["state"] = "upheld" if uphold else "overturned"
        if not uphold:
            item["action"] = "allow"
        self._record(
            item_id,
            resolver,
            "appeal_upheld" if uphold else "appeal_overturned",
            reason,
        )
        return dict(item)

    def transparency_feed(self, since_seq=0):
        """Append-only feed entries after since_seq, in order."""
        return [dict(e) for e in self._feed if e["seq"] > since_seq]

    def counts(self):
        out = {}
        for item in self._items.values():
            out[item["state"]] = out.get(item["state"], 0) + 1
        return out


if __name__ == "__main__":
    queue = ReviewQueue()
    queue.enqueue("r1", "id://world/post/1", "spam", "reporter-a", priority=1)
    claimed = queue.claim_next("mod-a")
    queue.decide(claimed["id"], "mod-a", "hide", "unsolicited bulk links")
    queue.appeal("r1", "author", "links are to my own project")
    print(
        queue.resolve_appeal(
            "r1", "mod-b", uphold=False, reason="project links verified"
        )
    )
    print(queue.transparency_feed())
