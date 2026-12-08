// Outcome label registry (D6-S7, #20677): loader, validator and lookup
// for `pm-stack/outcome-labels.json`, the registry the D6 outcomes
// design (designs/D6-outcomes-review.md §4.5 and §4.9, #19507) names as
// the source of truth for the outcome vocabulary.
//
// The registry file is the source; this module is its only reader in
// the aggregator. Every later D6 piece (the `fleet outcome` writer, the
// sweep, the review panel, the drift guard) reads the vocabulary
// through here so a label that is not in the registry cannot be
// written under a second spelling.
//
// Validation is deliberately strict about the properties the design
// pins: a registry with no `version` is rejected (every observation
// records the registry version, so an unversioned registry is
// unusable), duplicate names are rejected, polarity and detection
// kinds are closed enums, and a severity may ride on a negative label
// only — the §4.5 scale (0–5) applies to negative polarity; positive
// and neutral labels carry none.

import { readFileSync } from "node:fs";

export type OutcomePolarity = "negative" | "positive" | "neutral";

export type OutcomeGroup = "lifecycle" | "impact" | "judgement";

/** Detection kinds (§4.5): auto-gh and auto-git come from mechanical
 * sweeps, auto-queue from queue state, reported from `fleet outcome
 * report`, reviewed from the PM review surface or a reviewer
 * subsession. A label may state a mix (e.g. ["auto-queue", "auto-gh"]). */
export type OutcomeDetectionKind = "auto-gh" | "auto-git" | "auto-queue" | "reported" | "reviewed";

export const OUTCOME_POLARITIES: readonly OutcomePolarity[] = ["negative", "positive", "neutral"];

export const OUTCOME_GROUPS: readonly OutcomeGroup[] = ["lifecycle", "impact", "judgement"];

export const OUTCOME_DETECTION_KINDS: readonly OutcomeDetectionKind[] = [
  "auto-gh",
  "auto-git",
  "auto-queue",
  "reported",
  "reviewed",
];

export interface OutcomeLabel {
  name: string;
  polarity: OutcomePolarity;
  group: OutcomeGroup;
  definition: string;
  /** One or more detection kinds; the first is the primary kind. */
  detection: OutcomeDetectionKind[];
  /** The table's qualifier on the detection cell, where it has one
   * (e.g. "confirm: reviewed", "auto hint", "auto candidate"). */
  detectionNote?: string;
  /** The automatic rule text, where the label has one. */
  rule?: string;
  /** A design aside that is part of the label's meaning (e.g. for
   * `perfect`: an absence of `rework` is not evidence). */
  note?: string;
  /** Whether the label projects onto the board by default. True only
   * for caused-incident, data-loss, pr-reverted, misunderstood and
   * duplicate-work (§4.5 / #20677). */
  project: boolean;
  /** Optional per-label severity on the 0–5 scale. Negative labels
   * only; positive and neutral labels carry none. */
  severity?: number;
}

export interface OutcomeSeverityLevel {
  level: number;
  meaning: string;
  examples: string;
}

export interface OutcomeLabelRegistry {
  version: number;
  severityScale: {
    /** The scale applies to this polarity only ("negative"). */
    appliesTo: OutcomePolarity;
    provisional: boolean;
    levels: OutcomeSeverityLevel[];
  };
  reworkWindow: {
    days: number;
    fileOverlapPercent: number;
    sameLinkedIssue: boolean;
    provisional: boolean;
  };
  thresholds: {
    quotaBand: { provisional: boolean; note: string };
    prSizeNorm: { provisional: boolean; note: string };
  };
  labels: OutcomeLabel[];
}

export class OutcomeLabelRegistryError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "OutcomeLabelRegistryError";
  }
}

function fail(message: string): never {
  throw new OutcomeLabelRegistryError(message);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function requireRecord(value: unknown, what: string): Record<string, unknown> {
  if (!isRecord(value)) fail(`outcome-labels registry: ${what} must be an object`);
  return value;
}

function requireNonEmptyString(value: unknown, what: string): string {
  if (typeof value !== "string" || value.length === 0) {
    fail(`outcome-labels registry: ${what} must be a non-empty string`);
  }
  return value;
}

function validateLabel(raw: unknown, index: number): OutcomeLabel {
  const where = `labels[${index}]`;
  const row = requireRecord(raw, where);
  const name = requireNonEmptyString(row.name, `${where}.name`);

  if (!OUTCOME_POLARITIES.includes(row.polarity as OutcomePolarity)) {
    fail(`outcome-labels registry: ${where} ("${name}") has unknown polarity ${JSON.stringify(row.polarity)}`);
  }
  const polarity = row.polarity as OutcomePolarity;

  if (!OUTCOME_GROUPS.includes(row.group as OutcomeGroup)) {
    fail(`outcome-labels registry: ${where} ("${name}") has unknown group ${JSON.stringify(row.group)}`);
  }

  const definition = requireNonEmptyString(row.definition, `${where} ("${name}").definition`);

  if (!Array.isArray(row.detection) || row.detection.length === 0) {
    fail(`outcome-labels registry: ${where} ("${name}").detection must be a non-empty array of detection kinds`);
  }
  const detection: OutcomeDetectionKind[] = [];
  for (const kind of row.detection) {
    if (!OUTCOME_DETECTION_KINDS.includes(kind as OutcomeDetectionKind)) {
      fail(`outcome-labels registry: ${where} ("${name}") has unknown detection kind ${JSON.stringify(kind)}`);
    }
    detection.push(kind as OutcomeDetectionKind);
  }

  if (typeof row.project !== "boolean") {
    fail(`outcome-labels registry: ${where} ("${name}").project must be a boolean`);
  }

  const label: OutcomeLabel = {
    name,
    polarity,
    group: row.group as OutcomeGroup,
    definition,
    detection,
    project: row.project,
  };

  if (row.detectionNote !== undefined) {
    label.detectionNote = requireNonEmptyString(row.detectionNote, `${where} ("${name}").detectionNote`);
  }
  if (row.rule !== undefined) {
    label.rule = requireNonEmptyString(row.rule, `${where} ("${name}").rule`);
  }
  if (row.note !== undefined) {
    label.note = requireNonEmptyString(row.note, `${where} ("${name}").note`);
  }
  if (row.severity !== undefined) {
    if (polarity !== "negative") {
      fail(
        `outcome-labels registry: ${where} ("${name}") carries a severity on a ${polarity} label; ` +
          `the 0–5 severity scale applies to negative labels only`,
      );
    }
    if (!Number.isInteger(row.severity) || (row.severity as number) < 0 || (row.severity as number) > 5) {
      fail(`outcome-labels registry: ${where} ("${name}").severity must be an integer on the 0–5 scale`);
    }
    label.severity = row.severity as number;
  }
  return label;
}

/** Validate parsed registry data and return it typed. Throws
 * OutcomeLabelRegistryError on the first defect found. */
export function validateOutcomeLabels(data: unknown): OutcomeLabelRegistry {
  const root = requireRecord(data, "the registry root");

  if (root.version === undefined) {
    fail(
      "outcome-labels registry has no version: every observation records the registry version, so a version is required",
    );
  }
  if (!Number.isInteger(root.version) || (root.version as number) < 1) {
    fail(`outcome-labels registry: version must be a positive integer, got ${JSON.stringify(root.version)}`);
  }
  const version = root.version as number;

  const scale = requireRecord(root.severityScale, "severityScale");
  if (scale.appliesTo !== "negative") {
    fail(`outcome-labels registry: severityScale.appliesTo must be "negative", got ${JSON.stringify(scale.appliesTo)}`);
  }
  if (!Array.isArray(scale.levels)) fail("outcome-labels registry: severityScale.levels must be an array");
  const levels: OutcomeSeverityLevel[] = [];
  const seenLevels = new Set<number>();
  for (const rawLevel of scale.levels) {
    const row = requireRecord(rawLevel, "severityScale level");
    if (!Number.isInteger(row.level) || (row.level as number) < 0 || (row.level as number) > 5) {
      fail(
        `outcome-labels registry: severity level must be an integer on the 0–5 scale, got ${JSON.stringify(row.level)}`,
      );
    }
    if (seenLevels.has(row.level as number)) {
      fail(`outcome-labels registry: duplicate severity level ${row.level}`);
    }
    seenLevels.add(row.level as number);
    levels.push({
      level: row.level as number,
      meaning: requireNonEmptyString(row.meaning, `severityScale level ${row.level}.meaning`),
      examples: requireNonEmptyString(row.examples, `severityScale level ${row.level}.examples`),
    });
  }
  if (seenLevels.size !== 6) {
    fail(
      `outcome-labels registry: severityScale must define every level 0–5, got ${[...seenLevels].sort().join(", ")}`,
    );
  }

  const window = requireRecord(root.reworkWindow, "reworkWindow");
  if (typeof window.days !== "number" || !(window.days > 0)) {
    fail("outcome-labels registry: reworkWindow.days must be a positive number");
  }
  if (
    typeof window.fileOverlapPercent !== "number" ||
    window.fileOverlapPercent < 0 ||
    window.fileOverlapPercent > 100
  ) {
    fail("outcome-labels registry: reworkWindow.fileOverlapPercent must be a number between 0 and 100");
  }
  if (typeof window.sameLinkedIssue !== "boolean" || typeof window.provisional !== "boolean") {
    fail("outcome-labels registry: reworkWindow.sameLinkedIssue and reworkWindow.provisional must be booleans");
  }

  const thresholds = requireRecord(root.thresholds, "thresholds");
  const threshold = (key: string): { provisional: boolean; note: string } => {
    const row = requireRecord(thresholds[key], `thresholds.${key}`);
    if (typeof row.provisional !== "boolean") {
      fail(`outcome-labels registry: thresholds.${key}.provisional must be a boolean`);
    }
    return { provisional: row.provisional, note: requireNonEmptyString(row.note, `thresholds.${key}.note`) };
  };

  if (!Array.isArray(root.labels) || root.labels.length === 0) {
    fail("outcome-labels registry: labels must be a non-empty array");
  }
  const labels: OutcomeLabel[] = [];
  const seenNames = new Set<string>();
  root.labels.forEach((raw, index) => {
    const label = validateLabel(raw, index);
    if (seenNames.has(label.name)) {
      fail(`outcome-labels registry: duplicate label name "${label.name}"`);
    }
    seenNames.add(label.name);
    labels.push(label);
  });

  return {
    version,
    severityScale: {
      appliesTo: "negative",
      provisional: scale.provisional === true,
      levels: levels.sort((a, b) => a.level - b.level),
    },
    reworkWindow: {
      days: window.days as number,
      fileOverlapPercent: window.fileOverlapPercent as number,
      sameLinkedIssue: window.sameLinkedIssue as boolean,
      provisional: window.provisional as boolean,
    },
    thresholds: {
      quotaBand: threshold("quotaBand"),
      prSizeNorm: threshold("prSizeNorm"),
    },
    labels,
  };
}

/** Parse registry JSON text and validate it. */
export function parseOutcomeLabels(text: string): OutcomeLabelRegistry {
  let data: unknown;
  try {
    data = JSON.parse(text);
  } catch (err) {
    fail(`outcome-labels registry is not valid JSON: ${err instanceof Error ? err.message : String(err)}`);
  }
  return validateOutcomeLabels(data);
}

/** The shipped registry file: pm-stack/outcome-labels.json, two
 * directories above this module (pm-stack/aggregator/src/). */
export const OUTCOME_LABELS_DEFAULT_PATH = new URL("../../outcome-labels.json", import.meta.url).pathname;

/** Load and validate the registry from disk (the shipped file unless
 * a path is given). */
export function loadOutcomeLabels(path: string = OUTCOME_LABELS_DEFAULT_PATH): OutcomeLabelRegistry {
  let text: string;
  try {
    text = readFileSync(path, "utf8");
  } catch (err) {
    fail(`outcome-labels registry cannot be read at ${path}: ${err instanceof Error ? err.message : String(err)}`);
  }
  return parseOutcomeLabels(text);
}

/** The label names in registry order. */
export function outcomeLabelNames(registry: OutcomeLabelRegistry): string[] {
  return registry.labels.map((label) => label.name);
}

/** Look up one label by name. An unknown name fails with an error
 * that names the registry version, so a bad write attempt is
 * diagnosable from the error alone. */
export function outcomeLabel(registry: OutcomeLabelRegistry, name: string): OutcomeLabel {
  const found = registry.labels.find((label) => label.name === name);
  if (!found) {
    fail(`unknown outcome label "${name}" (outcome-labels registry version ${registry.version})`);
  }
  return found;
}
