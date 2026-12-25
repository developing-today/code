import type { GrantPageWorld } from "./world-http";

/**
 * Capability-gated run refusals (#26198).
 *
 * WEB.md §6.2: a run missing a required capability is refused with
 * 403 naming it. The server (crates/id-web runs loader) answers with
 * a JSON body whose `error` reads:
 *   app "notes" requires capabilities the client does not grant: net, fs.write
 * Parse the named capabilities out of that body — JSON envelope or
 * plain text — so the UI can name the exact missing capability
 * instead of showing a generic failure. Unnamed or malformed bodies
 * yield no names, never an exception and never a guessed name.
 */

const CAPABILITY_NAME = /^[a-z0-9][a-z0-9._-]*$/i;

function dedupeStrings(items: string[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const item of items) {
    if (seen.has(item)) continue;
    seen.add(item);
    out.push(item);
  }
  return out;
}

function namesFromList(list: string): string[] {
  return dedupeStrings(
    list
      .replace(/[.\s]+$/, "")
      .split(",")
      .map((name) => name.trim())
      .filter((name) => name.length > 0 && name.length <= 64 && CAPABILITY_NAME.test(name)),
  );
}

function namesFromMessage(message: string): string[] {
  const grant = /does not grant:\s*(.+)$/i.exec(message);
  if (grant) return namesFromList(grant[1]);
  const missing = /missing capabilities?:\s*(.+)$/i.exec(message);
  if (missing) return namesFromList(missing[1]);
  return [];
}

export function parseMissingCapabilities(body: unknown): string[] {
  let value: unknown = body;
  if (typeof body === "string") {
    const trimmed = body.trim();
    if (trimmed.startsWith("{")) {
      try {
        value = JSON.parse(trimmed) as unknown;
      } catch {
        return [];
      }
    } else {
      return namesFromMessage(trimmed);
    }
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) return [];
  const record = value as Record<string, unknown>;
  for (const field of ["missing_capabilities", "missing"] as const) {
    const list = record[field];
    if (Array.isArray(list)) {
      return dedupeStrings(
        list.filter(
          (name): name is string =>
            typeof name === "string" && name.length > 0 && name.length <= 64 && CAPABILITY_NAME.test(name),
        ),
      );
    }
  }
  for (const field of ["error", "message"] as const) {
    const message = record[field];
    if (typeof message === "string") {
      const names = namesFromMessage(message);
      if (names.length > 0) return names;
    }
  }
  return [];
}

/** The refusal line the web shell renders for a capability-gated 403. */
/** Return true when a 403 refusal body names the given capability. */
export function hasMissingCapability(body: unknown, capability: string): boolean {
  const target = capability.trim();
  if (target.length === 0) return false;
  return parseMissingCapabilities(body).includes(target);
}

export function capabilityRefusalMessage(body: unknown): string {
  const missing = parseMissingCapabilities(body);
  if (missing.length === 0) {
    return "Run refused: a required capability was not granted. Check the app's required capabilities, request the grant, and try again.";
  }
  const quoted = missing.map((name) => `"${name}"`).join(", ");
  const noun = missing.length === 1 ? "capability" : "capabilities";
  return `Run refused: missing ${noun} ${quoted}. Request a grant for ${quoted} and try again.`;
}

const UNKNOWN_HISTORY_LABEL = "Permission decision updated";

const HISTORY_LABELS: Record<GrantPageWorld["history"][number]["kind"], string> = {
  accept: "Remembered after connecting",
  narrow: "Narrowed after a permission was removed",
  pin: "Pinned by an invite",
  "grant-page-edit": "Edited from this page",
  "yolo-auto-accept": "Updated while automatic approval was enabled",
};

/** Resolve a grant transition kind to user-facing copy with a safe fallback. */
export function formatGrantHistoryLabel(kind: string): string {
  return Object.hasOwn(HISTORY_LABELS, kind)
    ? HISTORY_LABELS[kind as GrantPageWorld["history"][number]["kind"]]
    : UNKNOWN_HISTORY_LABEL;
}

/** Render only the Rust listing's client-facing messages and transition history. */
export function renderCapabilityGrants(root: HTMLElement, worlds: GrantPageWorld[]): void {
  root.replaceChildren();
  if (worlds.length === 0) {
    const empty = document.createElement("p");
    empty.className = "text-sm opacity-70";
    empty.textContent = "No remembered permission decisions yet.";
    root.append(empty);
    return;
  }

  for (const world of worlds) {
    const article = document.createElement("article");
    article.className = "rounded border border-base-300 p-3 space-y-2";
    const heading = document.createElement("h3");
    heading.className = "font-semibold";
    heading.textContent = world.world_id;
    article.append(heading);

    const permissions = document.createElement("ul");
    permissions.className = "list-disc pl-5";
    if (world.current.length === 0) {
      const none = document.createElement("li");
      none.textContent = "No remembered permissions";
      permissions.append(none);
    } else {
      for (const line of world.current) {
        const item = document.createElement("li");
        item.textContent = line.message;
        permissions.append(item);
      }
    }
    article.append(permissions);

    const history = document.createElement("details");
    const summary = document.createElement("summary");
    summary.textContent = `Decision history (${world.history.length})`;
    history.append(summary);
    const entries = document.createElement("ol");
    entries.className = "list-decimal pl-5";
    for (const entry of world.history) {
      const item = document.createElement("li");
      const count = entry.message_set.length;
      item.textContent = `${entry.at}: ${formatGrantHistoryLabel(entry.kind)} (${count} permission${count === 1 ? "" : "s"})`;
      entries.append(item);
    }
    history.append(entries);
    article.append(history);
    root.append(article);
  }
}
