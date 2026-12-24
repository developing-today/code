/**
 * In-browser REPL panel for the shell contract (#26246).
 *
 * TODO.md asked for access to the repl from the website; until now no web
 * surface evaluated shell-contract commands interactively. The shell
 * contract's command path on the web side is the checker in
 * shell-contract.ts, so a REPL line is one client frame as JSON, checked
 * through exactly that path (checkClientFrame, following the session
 * phase via Conformance): the panel renders the same verdict the
 * equivalent shell-contract call returns, in submission order.
 *
 * Safety boundary: a line whose `type` is not one of the contract's
 * client frames is refused before the checker runs, and nothing here
 * executes a command at all — the panel validates frames against the
 * contract allowlist, it does not send them. Output is rendered with
 * textContent only, never innerHTML.
 */

import { checkClientFrame, Conformance, type Phase, type ShellContract } from "./shell-contract";

/** One submitted line and the verdict it produced. */
export interface ReplEntry {
  /** The line as submitted (trimmed). */
  line: string;
  ok: boolean;
  /** Human rendering of the verdict, e.g. `ok: documents (phase query)`. */
  output: string;
}

const HISTORY_LIMIT = 100;

/**
 * One REPL session: ordered entries, arrow-key history with draft
 * preservation, and the contract phase the next frame is checked in.
 */
export class ReplSession {
  readonly entries: ReplEntry[] = [];
  readonly #contract: ShellContract;
  readonly #conformance: Conformance;
  #history: string[] = [];
  /** Index into #history while navigating; null when editing a draft. */
  #cursor: number | null = null;
  #draft = "";

  constructor(contract: ShellContract) {
    this.#contract = contract;
    this.#conformance = new Conformance(contract);
  }

  /** Frame types the contract allows a client to send — the allowlist. */
  get allowlist(): string[] {
    return Object.keys(this.#contract.client_frames).sort();
  }

  /** The session phase the next submitted frame will be checked in. */
  get phase(): Phase {
    return this.#conformance.phase;
  }

  /**
   * Submit one line: a client frame as JSON. Returns the entry recorded
   * for it, or null for a blank line (nothing recorded, no history).
   */
  submit(rawLine: string): ReplEntry | null {
    const line = rawLine.trim();
    if (!line) return null;
    this.#history.push(line);
    if (this.#history.length > HISTORY_LIMIT) this.#history.shift();
    this.#cursor = null;
    this.#draft = "";

    const entry = this.#evaluate(line);
    this.entries.push(entry);
    return entry;
  }

  #evaluate(line: string): ReplEntry {
    let frame: unknown;
    try {
      frame = JSON.parse(line);
    } catch (err) {
      return { line, ok: false, output: `error: not JSON (${(err as Error).message})` };
    }
    const type =
      typeof frame === "object" && frame !== null && "type" in frame
        ? (frame as { type: unknown }).type
        : undefined;
    if (typeof type !== "string" || !(type in this.#contract.client_frames)) {
      return {
        line,
        ok: false,
        output: `error: \`${String(type)}\` is not a contract client frame; refused without checking`,
      };
    }
    const phase = this.#conformance.phase;
    const check = checkClientFrame(this.#contract, frame, phase);
    if (!check.ok) return { line, ok: false, output: `error: ${check.error}` };
    // Advance the session exactly as the contract conformance checker
    // does, so the next line is judged in the phase this frame opens.
    this.#conformance.client(frame);
    return { line, ok: true, output: `ok: ${check.type} (phase ${phase} -> ${this.#conformance.phase})` };
  }

  /** ArrowUp: older history entry, preserving the in-progress draft. */
  historyPrev(currentDraft: string): string {
    if (this.#history.length === 0) return currentDraft;
    if (this.#cursor === null) {
      this.#draft = currentDraft;
      this.#cursor = this.#history.length - 1;
    } else if (this.#cursor > 0) {
      this.#cursor -= 1;
    }
    return this.#history[this.#cursor] ?? currentDraft;
  }

  /** ArrowDown: newer history entry, back to the preserved draft. */
  historyNext(): string {
    if (this.#cursor === null) return this.#draft;
    if (this.#cursor < this.#history.length - 1) {
      this.#cursor += 1;
      return this.#history[this.#cursor] ?? this.#draft;
    }
    this.#cursor = null;
    return this.#draft;
  }
}

/**
 * Mount the panel into `host`: an ordered output list and one input line.
 * Enter submits, ArrowUp/ArrowDown navigate history. Returns the session
 * so callers (and tests) can inspect entries. Idempotent per host: a
 * second call on an already-bound host returns the existing session.
 */
const bound = new WeakMap<HTMLElement, ReplSession>();

export function bindReplPanel(host: HTMLElement, contract: ShellContract): ReplSession {
  const existing = bound.get(host);
  if (existing) return existing;

  const session = new ReplSession(contract);
  const doc = host.ownerDocument;

  const output = doc.createElement("ol");
  output.className = "shell-repl-output";
  output.setAttribute("aria-live", "polite");

  const input = doc.createElement("input");
  input.className = "shell-repl-input";
  input.type = "text";
  input.placeholder = '{"type":"documents","capability":"…"}';
  input.setAttribute("aria-label", "Shell contract frame as JSON");
  input.autocomplete = "off";
  input.spellcheck = false;

  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      const entry = session.submit(input.value);
      if (!entry) return;
      input.value = "";
      const item = doc.createElement("li");
      item.className = entry.ok ? "shell-repl-ok" : "shell-repl-error";
      item.textContent = `> ${entry.line}\n${entry.output}`;
      output.append(item);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      input.value = session.historyPrev(input.value);
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      input.value = session.historyNext();
    }
  });

  host.append(output, input);
  bound.set(host, session);
  return session;
}
