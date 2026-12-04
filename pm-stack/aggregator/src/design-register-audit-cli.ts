import type { RegisterAuditReport } from "./design-register-audit.ts";
import { join } from "node:path";

export type DesignRegisterAuditCliArgs = {
  feedPath: string;
  repoRoot: string;
  outPath?: string;
  outDir?: string;
  jsonPath?: string;
};

export type DesignRegisterAuditParse =
  | { ok: true; args: DesignRegisterAuditCliArgs }
  | { ok: false; error: string };

const VALUE_OPTIONS = new Set(["--feed", "--repo-root", "--out", "--out-dir", "--json"]);

/** Parse the entire operator command line without touching files or services. */
export function parseDesignRegisterAuditArgs(argv: readonly string[]): DesignRegisterAuditParse {
  const values = new Map<string, string>();
  for (let i = 0; i < argv.length; i++) {
    const token = argv[i]!;
    const equals = token.indexOf("=");
    const option = equals < 0 ? token : token.slice(0, equals);
    if (!VALUE_OPTIONS.has(option)) {
      return { ok: false, error: `unknown argument ${JSON.stringify(token)}` };
    }
    if (values.has(option)) return { ok: false, error: `duplicate option ${option}` };

    const value = equals < 0 ? argv[i + 1] : token.slice(equals + 1);
    if (value === undefined || value.trim() === "" || value.startsWith("-")) {
      return {
        ok: false,
        error: `${option} requires a non-empty value (got ${JSON.stringify(value)})`,
      };
    }
    if (equals < 0) i++;
    values.set(option, value);
  }

  for (const required of ["--feed", "--repo-root"]) {
    if (!values.has(required)) return { ok: false, error: `missing required option ${required}` };
  }
  const outPath = values.get("--out");
  const outDir = values.get("--out-dir");
  if (Boolean(outPath) === Boolean(outDir)) {
    return { ok: false, error: "provide exactly one of --out <report.md> or --out-dir <directory>" };
  }
  if (outDir && values.has("--json")) {
    return {
      ok: false,
      error: "--json cannot be combined with --out-dir (JSON is written beside the dated report)",
    };
  }

  return {
    ok: true,
    args: {
      feedPath: values.get("--feed")!,
      repoRoot: values.get("--repo-root")!,
      ...(outPath ? { outPath } : { outDir: outDir! }),
      ...(values.has("--json") ? { jsonPath: values.get("--json")! } : {}),
    },
  };
}

/** Incomplete input is a failed scheduled run; complete findings remain a valid audit result. */
export function exitCodeForAuditStatus(status: RegisterAuditReport["status"]): number {
  return status === "incomplete" ? 1 : 0;
}

export function reportPaths(
  args: DesignRegisterAuditCliArgs,
  status: RegisterAuditReport["status"],
  runAt: string,
): { markdown: string; json?: string } {
  if (args.outDir) {
    const day = new Date(runAt).toISOString().slice(0, 10);
    const stem = `design-register-audit-${day}-${status}`;
    return {
      markdown: join(args.outDir, `${stem}.md`),
      json: join(args.outDir, `${stem}.json`),
    };
  }
  return {
    markdown: args.outPath!,
    ...(args.jsonPath ? { json: args.jsonPath } : {}),
  };
}
