/** Viewport cell measurement for the world screen pane (#15170). */

export type PaneMetrics = {
  clientWidth: number;
  clientHeight: number;
  fontSize: number;
  paddingLeft: number;
  paddingRight: number;
  paddingTop: number;
  paddingBottom: number;
};

export type ViewportCells = { width: number; height: number };

export type ViewportTransform = { offsetX: number; offsetY: number; scale: number };
export const MIN_GRAPH_SCALE = 0.5;
export const MAX_GRAPH_SCALE = 4;
export type ZoomGesture =
  | { kind: "idle" }
  | { kind: "single"; pointerId: number }
  | { kind: "pinch"; pointerIds: [number, number] }
  | { kind: "cancelled" };
export type ZoomSnapshot = { gesture: ZoomGesture; transform: ViewportTransform };
export type ZoomInput =
  | { type: "down"; id: number; x: number; y: number }
  | { type: "move"; id: number; x: number; y: number }
  | { type: "up"; id: number }
  | { type: "cancel" };

/** Local-only pinch state; this never emits a remote input frame. */
export class GraphZoomModel {
  #snapshot: ZoomSnapshot = { gesture: { kind: "idle" }, transform: { offsetX: 0, offsetY: 0, scale: 1 } };
  #contacts = new Map<number, { x: number; y: number }>();
  #baseline: {
    pointerIds: [number, number];
    centroid: { x: number; y: number };
    distance: number;
    transform: ViewportTransform;
  } | null = null;
  #cancelledUntilEmpty = false;

  /** Return a defensive copy of the current local zoom snapshot. */
  snapshot(): ZoomSnapshot {
    return this.#current();
  }

  /** Pan the local viewport transform by finite screen-space deltas. */
  panBy(deltaX: number, deltaY: number): ZoomSnapshot {
    if (!Number.isFinite(deltaX) || !Number.isFinite(deltaY)) {
      return this.#current();
    }
    const current = this.#snapshot.transform;
    this.#baseline = null;
    this.#snapshot = {
      ...this.#snapshot,
      transform: {
        ...current,
        offsetX: current.offsetX + deltaX,
        offsetY: current.offsetY + deltaY,
      },
    };
    return this.#current();
  }

  /** Change local zoom around one point in the graph viewport. */
  zoomBy(factor: number, anchor: { x: number; y: number }): ZoomSnapshot {
    if (!Number.isFinite(factor) || factor <= 0 || !Number.isFinite(anchor.x) || !Number.isFinite(anchor.y)) {
      return this.#current();
    }
    const current = this.#snapshot.transform;
    const scale = Math.max(MIN_GRAPH_SCALE, Math.min(MAX_GRAPH_SCALE, current.scale * factor));
    const ratio = scale / current.scale;
    this.#baseline = null;
    this.#snapshot = {
      ...this.#snapshot,
      transform: {
        offsetX: anchor.x - ratio * (anchor.x - current.offsetX),
        offsetY: anchor.y - ratio * (anchor.y - current.offsetY),
        scale,
      },
    };
    return this.#current();
  }

  /** Restore the local viewport transform without changing world state. */
  resetZoom(): ZoomSnapshot {
    this.#baseline = null;
    this.#snapshot = {
      ...this.#snapshot,
      transform: { offsetX: 0, offsetY: 0, scale: 1 },
    };
    return this.#current();
  }

  handle(input: ZoomInput): ZoomSnapshot {
    switch (input.type) {
      case "down": {
        if (!Number.isFinite(input.x) || !Number.isFinite(input.y)) return this.#current();
        if (this.#cancelledUntilEmpty || this.#contacts.has(input.id)) {
          if (!this.#contacts.has(input.id)) this.#contacts.set(input.id, { x: input.x, y: input.y });
          this.#cancelledUntilEmpty = true;
          this.#baseline = null;
          this.#snapshot = { ...this.#snapshot, gesture: { kind: "cancelled" } };
          return this.#current();
        }
        this.#contacts.set(input.id, { x: input.x, y: input.y });
        if (this.#contacts.size === 1) {
          this.#snapshot = { ...this.#snapshot, gesture: { kind: "single", pointerId: input.id } };
        } else if (this.#contacts.size === 2) {
          this.#beginPinch();
        } else {
          this.#cancelledUntilEmpty = true;
          this.#baseline = null;
          this.#snapshot = { ...this.#snapshot, gesture: { kind: "cancelled" } };
        }
        return this.#current();
      }
      case "move": {
        if (!Number.isFinite(input.x) || !Number.isFinite(input.y) || this.#cancelledUntilEmpty) return this.#current();
        if (!this.#contacts.has(input.id)) return this.#current();
        this.#contacts.set(input.id, { x: input.x, y: input.y });
        if (this.#snapshot.gesture.kind === "pinch") this.#updatePinch();
        return this.#current();
      }
      case "up": {
        this.#contacts.delete(input.id);
        if (this.#cancelledUntilEmpty) {
          if (this.#contacts.size === 0) {
            this.#cancelledUntilEmpty = false;
            this.#snapshot = { ...this.#snapshot, gesture: { kind: "idle" } };
          }
          return this.#current();
        }
        const gesture = this.#snapshot.gesture;
        if (gesture.kind === "pinch" && gesture.pointerIds.includes(input.id)) {
          this.#baseline = null;
          const [pointerId] = this.#contacts.keys();
          this.#snapshot = {
            ...this.#snapshot,
            gesture: pointerId === undefined ? { kind: "idle" } : { kind: "single", pointerId },
          };
        } else if (gesture.kind === "single" && gesture.pointerId === input.id) {
          this.#snapshot = { ...this.#snapshot, gesture: { kind: "idle" } };
        }
        return this.#current();
      }
      case "cancel":
        this.#contacts.clear();
        this.#baseline = null;
        this.#cancelledUntilEmpty = false;
        this.#snapshot = { ...this.#snapshot, gesture: { kind: "idle" } };
        return this.#current();
    }
  }

  #beginPinch(): void {
    const pointerIds = [...this.#contacts.keys()].sort((a, b) => a - b) as [number, number];
    this.#snapshot = { ...this.#snapshot, gesture: { kind: "pinch", pointerIds } };
    this.#baseline = null;
    this.#updatePinch();
  }

  #updatePinch(): void {
    const gesture = this.#snapshot.gesture;
    if (gesture.kind !== "pinch") return;
    const first = this.#contacts.get(gesture.pointerIds[0]);
    const second = this.#contacts.get(gesture.pointerIds[1]);
    if (first === undefined || second === undefined) return;
    const centroid = { x: (first.x + second.x) / 2, y: (first.y + second.y) / 2 };
    const distance = Math.hypot(first.x - second.x, first.y - second.y);
    if (this.#baseline === null) {
      if (distance > 0)
        this.#baseline = { pointerIds: gesture.pointerIds, centroid, distance, transform: this.#snapshot.transform };
      return;
    }
    const baseline = this.#baseline;
    if (
      baseline.pointerIds[0] !== gesture.pointerIds[0] ||
      baseline.pointerIds[1] !== gesture.pointerIds[1] ||
      baseline.distance <= 0
    )
      return;
    const requestedScale = (baseline.transform.scale * distance) / baseline.distance;
    const scale = Math.max(MIN_GRAPH_SCALE, Math.min(MAX_GRAPH_SCALE, requestedScale));
    const ratio = scale / baseline.transform.scale;
    this.#snapshot = {
      ...this.#snapshot,
      transform: {
        offsetX: centroid.x - ratio * (baseline.centroid.x - baseline.transform.offsetX),
        offsetY: centroid.y - ratio * (baseline.centroid.y - baseline.transform.offsetY),
        scale,
      },
    };
  }

  #current(): ZoomSnapshot {
    const gesture = this.#snapshot.gesture;
    const copiedGesture =
      gesture.kind === "pinch"
        ? { kind: "pinch" as const, pointerIds: [...gesture.pointerIds] as [number, number] }
        : { ...gesture };
    return { gesture: copiedGesture, transform: { ...this.#snapshot.transform } };
  }
}

/**
 * Convert the pane's pixel size to the cell viewport reported to the host.
 *
 * The surface renders inside the pane's content box, so the pane's padding
 * must come off the client size first: clientWidth/clientHeight include
 * padding, and measuring with it overstates the viewport by the padding on
 * each axis. The pane's p-4 overstated the width by ~3.6 cells — at a
 * 320px-wide window the client reported 32 columns for a content box that
 * fits 29, so the host never saw a sub-30 width and the program never
 * reflowed to its narrow layout (#15170).
 *
 * A cell is estimated at 0.6em wide (the surface grid lays cells out at
 * 1ch) and 1em tall (leading-none rows). The clamps mirror the host's
 * resize validation (1..=500 by 1..=200).
 */
export function viewportCellsForPane(metrics: PaneMetrics): ViewportCells {
  const fontSize = Number.isFinite(metrics.fontSize) && metrics.fontSize > 0 ? metrics.fontSize : 16;
  const clientWidth = Number.isFinite(metrics.clientWidth) ? metrics.clientWidth : 0;
  const clientHeight = Number.isFinite(metrics.clientHeight) ? metrics.clientHeight : 0;
  const paddingLeft = Number.isFinite(metrics.paddingLeft) ? metrics.paddingLeft : 0;
  const paddingRight = Number.isFinite(metrics.paddingRight) ? metrics.paddingRight : 0;
  const paddingTop = Number.isFinite(metrics.paddingTop) ? metrics.paddingTop : 0;
  const paddingBottom = Number.isFinite(metrics.paddingBottom) ? metrics.paddingBottom : 0;
  const contentWidth = clientWidth - paddingLeft - paddingRight;
  const contentHeight = clientHeight - paddingTop - paddingBottom;
  const width = Math.max(1, Math.min(500, Math.floor(contentWidth / (fontSize * 0.6))));
  const height = Math.max(1, Math.min(200, Math.floor(contentHeight / fontSize)));
  return { width, height };
}
