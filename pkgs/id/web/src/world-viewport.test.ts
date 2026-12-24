import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import {
  GraphZoomModel,
  MAX_GRAPH_SCALE,
  MIN_GRAPH_SCALE,
  viewportCellsForPane,
  type PaneMetrics,
  type ZoomInput,
} from "./world-viewport";

// Oracle: the cell-grid geometry itself — the reported viewport is the
// pane's content box divided by the cell size (0.6em by 1em), floored and
// clamped to the host's resize limits. The pixel inputs below are the
// values measured in a real Chromium against the served /world page
// (fleet-command run 45689663668, #15170).
const pane = (overrides: Partial<PaneMetrics>): PaneMetrics => ({
  clientWidth: 317,
  clientHeight: 104,
  fontSize: 14.625,
  paddingLeft: 16,
  paddingRight: 16,
  paddingTop: 16,
  paddingBottom: 16,
  ...overrides,
});

describe("world pane viewport measurement", () => {
  it("excludes the pane padding: the 320px-window pane reports 29 columns, not 32", () => {
    // At a 320px window the pane measures 289px including p-4 padding.
    // Counting the padding reported 32 columns, so the host kept the
    // program at its 30-column desktop layout and it never reflowed.
    const cells = viewportCellsForPane(pane({ clientWidth: 289 }));
    expect(cells.width).toBe(29);
  });

  it("fits 390px, 768px and desktop widths without horizontal overflow (#26295)", () => {
    // Oracle: the rendered grid is cells * 0.6em wide and must fit inside
    // the pane content box (clientWidth minus p-4 padding) at each width,
    // so no horizontal scrollbar appears and every cell stays tappable.
    for (const [clientWidth, columns] of [
      [390, 40],
      [768, 83],
      [1440, 160],
    ] as const) {
      const cells = viewportCellsForPane(pane({ clientWidth }));
      expect(cells.width).toBe(columns);
      const renderedPx = cells.width * 14.625 * 0.6;
      expect(renderedPx).toBeLessThanOrEqual(clientWidth - 32);
      // One more column would overflow: the fit is maximal, not padded.
      expect(renderedPx + 14.625 * 0.6).toBeGreaterThan(clientWidth - 32);
    }
  });

  it("reports the desktop pane at 32 columns and 4 rows", () => {
    const cells = viewportCellsForPane(pane({}));
    expect(cells).toEqual({ width: 32, height: 4 });
  });

  it("matches the unpadded measurement when the pane has no padding", () => {
    const cells = viewportCellsForPane(pane({ paddingLeft: 0, paddingRight: 0, paddingTop: 0, paddingBottom: 0 }));
    expect(cells).toEqual({ width: 36, height: 7 });
  });

  it("clamps to the host's resize limits and never reports zero", () => {
    expect(viewportCellsForPane(pane({ clientWidth: 100000, clientHeight: 100000 }))).toEqual({
      width: 500,
      height: 200,
    });
    expect(viewportCellsForPane(pane({ clientWidth: 20, clientHeight: 20 }))).toEqual({
      width: 1,
      height: 1,
    });
  });

  it("falls back to a 16px font size when the computed size is unusable", () => {
    const cells = viewportCellsForPane(pane({ fontSize: 0 }));
    expect(cells).toEqual({ width: 29, height: 4 });
    expect(viewportCellsForPane(pane({ fontSize: Number.NaN }))).toEqual({ width: 29, height: 4 });
    expect(viewportCellsForPane(pane({ fontSize: Number.POSITIVE_INFINITY }))).toEqual({ width: 29, height: 4 });
  });

  it("never emits NaN dimensions when pane metrics are non-finite", () => {
    expect(
      viewportCellsForPane(
        pane({
          clientWidth: Number.NaN,
          clientHeight: Number.NaN,
          paddingLeft: Number.NaN,
          paddingTop: Number.POSITIVE_INFINITY,
        }),
      ),
    ).toEqual({ width: 1, height: 1 });
  });
});

describe("local graph pinch zoom", () => {
  it("replays the shared Android and web trace without changing remote input", () => {
    // Oracle: graph-pinch-trace/v1 contains exact expected transform and
    // lifecycle checkpoints shared with id-worlds' Android-side model test.
    const fixture = JSON.parse(
      readFileSync(resolve(process.cwd(), "../contract/graph-pinch-trace.v1.json"), "utf8"),
    ) as {
      schema: string;
      cases: {
        name: string;
        events: ZoomInput[];
        checkpoints: { after: number; gesture: unknown; transform: unknown }[];
      }[];
    };
    expect(fixture.schema).toBe("graph-pinch-trace/v1");
    for (const scenario of fixture.cases) {
      const model = new GraphZoomModel();
      const snapshots = scenario.events.map((event) => model.handle(event));
      for (const checkpoint of scenario.checkpoints) {
        const snapshot = snapshots[checkpoint.after - 1]!;
        const gesture =
          snapshot.gesture.kind === "pinch"
            ? { kind: snapshot.gesture.kind, pointer_ids: snapshot.gesture.pointerIds }
            : snapshot.gesture.kind === "single"
              ? { kind: snapshot.gesture.kind, pointer_id: snapshot.gesture.pointerId }
              : { kind: snapshot.gesture.kind };
        expect(gesture, `${scenario.name} after ${checkpoint.after} events`).toEqual(checkpoint.gesture);
        expect(
          {
            offset_x: snapshot.transform.offsetX,
            offset_y: snapshot.transform.offsetY,
            scale: snapshot.transform.scale,
          },
          `${scenario.name} transform`,
        ).toEqual(checkpoint.transform);
      }
    }
  });

  it("supports bounded keyboard zoom around the graph viewport center", () => {
    const model = new GraphZoomModel();
    const first = model.zoomBy(1.2, { x: 50, y: 40 });
    expect(first.transform).toEqual({ offsetX: -10, offsetY: -8, scale: 1.2 });

    const maximum = model.zoomBy(100, { x: 50, y: 40 });
    expect(maximum.transform.scale).toBe(MAX_GRAPH_SCALE);
    expect(maximum.transform.offsetX).toBeCloseTo(50 - (MAX_GRAPH_SCALE / first.transform.scale) * 60);

    const minimum = model.zoomBy(0.001, { x: 50, y: 40 });
    expect(minimum.transform.scale).toBe(MIN_GRAPH_SCALE);
    const reset = model.resetZoom();
    expect(reset.transform).toEqual({ offsetX: 0, offsetY: 0, scale: 1 });
  });

  it("exposes defensive snapshots and finite-guarded panBy for non-touch parity", () => {
    const model = new GraphZoomModel();
    const initial = model.snapshot();
    initial.transform.offsetX = 999;
    expect(model.snapshot().transform).toEqual({ offsetX: 0, offsetY: 0, scale: 1 });

    const panned = model.panBy(24, -12);
    expect(panned.transform).toEqual({ offsetX: 24, offsetY: -12, scale: 1 });

    const ignored = model.panBy(Number.NaN, 10);
    expect(ignored.transform).toEqual({ offsetX: 24, offsetY: -12, scale: 1 });
  });
});
