// Test double for the d1-gateway Gateway entrypoint: records every
// pipeline call and answers from a scripted responder keyed by the
// SQL of the execute steps. Hand-rolled, in the house style of
// pm-stack/decision-events-worker's test fakes.
import { encodeValue, type GatewayBinding, type HranaExecuteResult, type HranaPipelineResult } from "../src/jobs.ts";

export interface RecordedCall {
  db: string;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  body: any;
}

export class FakeGateway implements GatewayBinding {
  calls: RecordedCall[] = [];

  constructor(private readonly responder: (sqls: string[]) => HranaExecuteResult[]) {}

  async pipeline(db: string, body: unknown): Promise<HranaPipelineResult> {
    this.calls.push({ db, body });
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const reqs = (body as any).requests as Array<any>;
    const sqls = reqs.filter((r) => r.type === "execute").map((r) => r.stmt.sql as string);
    const results = this.responder(sqls);
    return {
      baton: null,
      base_url: null,
      results: [
        ...results.map(
          (result) => ({ type: "ok" as const, response: { type: "execute" as const, result } }),
        ),
        { type: "ok" as const, response: { type: "close" as const } },
      ],
    };
  }

  /** The SQL of every execute step across all recorded calls. */
  allSql(): string[] {
    return this.calls.flatMap((c) =>
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      (c.body.requests as Array<any>).filter((r) => r.type === "execute").map((r) => r.stmt.sql as string),
    );
  }

  /** The args of the execute steps of one recorded call. */
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  argsOf(callIndex: number): any[][] {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    return (this.calls[callIndex].body.requests as Array<any>)
      .filter((r) => r.type === "execute")
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      .map((r) => r.stmt.args as any[]);
  }
}

export function executeResult(
  cols: string[],
  rows: Array<Array<string | number | null>>,
): HranaExecuteResult {
  return {
    cols: cols.map((name) => ({ name, decltype: null })),
    rows: rows.map((r) => r.map(encodeValue)),
    affected_row_count: 0,
    last_insert_rowid: null,
  };
}

export const JOB_ROW: Array<string | number | null> = [
  "dt-abc123",
  "2026-11-29T10:00:00.000Z",
  "nightly-build",
  "developing-today/fleet",
  "main",
  "cargo test",
  "dispatched",
  "46300000000",
  "https://github.com/developing-today/fleet/actions/runs/46300000000",
  0,
  "ok",
  "2026-11-29T10:05:00.000Z",
  null,
  "cargo test",
];
