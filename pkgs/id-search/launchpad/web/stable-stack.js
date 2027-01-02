// Stable scrolling stack — JS mirror of pkgs/id-search/src/id_search/ux.py.
// Results never reload/jump under the user: seen items keep (freeze) their
// slot, promoted seen items duplicate upward (duplicate_of), unseen items
// animate up/down, the majority-visible anchor is scroll-compensated, and
// previously-seen items drop below the visible window but never vanish.
// Pure, dependency-free: shared by the web page, worker, APK WebView, tests.
export class StackItem {
  constructor(id, score = 0, provenance = [], seen = false, duplicate_of = null) {
    Object.assign(this, {id, score, provenance, seen, duplicate_of});
  }
  toDict() {
    return {id: this.id, score: this.score, provenance: this.provenance,
      seen: this.seen, duplicate_of: this.duplicate_of};
  }
}

export class StableStack {
  constructor({promoteGap = 5} = {}) {
    this.items = [];            // background list, rank order
    this.promoteGap = promoteGap; // slots jumped to earn a duplicate
    this.anchorId = null;       // majority-visible item
    this.highestSeen = -1;
  }
  // Visible window [start, end): mark seen, anchor on its majority.
  markSeen(start, end) {
    for (let i = Math.max(0, start); i < Math.min(end, this.items.length); i++) {
      this.items[i].seen = true;
      this.highestSeen = Math.max(this.highestSeen, i);
    }
    if (this.items.length && start < this.items.length) {
      const mid = Math.min(Math.floor((start + end) / 2), this.items.length - 1);
      this.anchorId = this.items[mid].id;
    }
  }
  // Merge a reranked batch; return animation plan, never a reload.
  merge(batch) {
    const newItems = batch.map((b) => new StackItem(String(b.id), Number(b.score ?? 0),
      Array.isArray(b.provenance) ? [...b.provenance] : [String(b.provenance ?? "")].filter(Boolean)));
    const oldPos = new Map();
    this.items.forEach((it, i) => { if (!it.duplicate_of) oldPos.set(it.id, i); });
    const seenIds = new Set(this.items.filter((it) => it.seen).map((it) => it.id));
    const merged = [], moves = [];
    newItems.forEach((item, rank) => {
      const was = oldPos.get(item.id);
      if (seenIds.has(item.id) && was !== undefined && was - rank >= this.promoteGap) {
        merged.push(new StackItem(item.id, item.score, item.provenance, false, item.id));
        moves.push({id: item.id, from: was, to: rank, kind: "duplicate-promote"});
        return;
      }
      if (seenIds.has(item.id)) item.seen = true;
      merged.push(item);
      if (was !== undefined && was !== rank) {
        moves.push({id: item.id, from: was, to: rank, kind: rank < was ? "animate-up" : "animate-down"});
      }
    });
    // Seen originals of duplicated promotions + seen absent from ranking:
    // reinsert (relative order frozen, never vanish mid-scroll).
    const present = new Set(merged.filter((it) => !it.duplicate_of).map((it) => it.id));
    for (const it of this.items) {
      if (it.seen && !it.duplicate_of && !present.has(it.id)) merged.push(it);
    }
    // Anchor compensation: keep the majority-visible item at its screen slot.
    let adjust = 0;
    if (this.anchorId && oldPos.has(this.anchorId)) {
      const newAnchor = merged.findIndex((it) => it.id === this.anchorId && !it.duplicate_of);
      if (newAnchor !== -1) adjust = newAnchor - oldPos.get(this.anchorId);
    }
    this.items = merged;
    return {reload: false, anchor_id: this.anchorId, anchor_offset_adjust: adjust,
      moves, items: merged.map((it) => it.toDict())};
  }
}
