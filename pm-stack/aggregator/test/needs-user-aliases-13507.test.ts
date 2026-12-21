// #13507 item 4: the needsUser alias surface of the needs-drew
// module. Oracle: identity — every alias must be the same
// value/function as its needsDrew original, so a consumer switching
// identifiers changes no behavior during the alias window.
import { describe, expect, test } from "bun:test";
import * as drew from "../src/needs-drew.ts";
import * as answer from "../src/needs-drew-answer.ts";
import { validateNeedsUserChoice } from "../src/needs-drew-answer.ts";

import * as renderAttention from "../src/render-attention.ts";
import { needsUserCensusHtml } from "../src/render-attention.ts";
import {
  NEEDS_USER_ANSWER_TYPES,
  NEEDS_USER_LABELS,
  NEEDS_USER_OPEN_MAX_AGE_MS,
  NEEDS_USER_RESOLUTION_RULES,
  buildNeedsUserCensus,
  createNeedsUserSweeper,
  defaultNeedsUserFile,
  extractNeedsUserHands,
  extractNeedsUserReason,
  getNeedsUser,
  listOpenNeedsUser,
  needsUserAnswerHandle,
  needsUserIncidentKey,
  needsUserListUrl,
  needsUserOwnerItems,
  needsUserSweepTtlMs,
  needsUserWait,
  needsUserWaitCounts,
  raiseNeedsUser,
  shouldFetchNeedsUserCensus,
  validateNeedsUser,
} from "../src/needs-drew.ts";

describe("needsUser aliases are the needsDrew originals", () => {
  test("constants alias by identity", () => {
    expect(NEEDS_USER_LABELS).toBe(drew.NEEDS_DREW_LABELS);
    expect(NEEDS_USER_ANSWER_TYPES).toBe(drew.NEEDS_DREW_ANSWER_TYPES);
    expect(NEEDS_USER_RESOLUTION_RULES).toBe(drew.NEEDS_DREW_RESOLUTION_RULES);
    expect(NEEDS_USER_OPEN_MAX_AGE_MS).toBe(drew.NEEDS_DREW_OPEN_MAX_AGE_MS);
  });

  test("functions alias by identity", () => {
    expect(needsUserListUrl).toBe(drew.needsDrewListUrl);
    expect(extractNeedsUserReason).toBe(drew.extractNeedsDrewReason);
    expect(extractNeedsUserHands).toBe(drew.extractNeedsDrewHands);
    expect(needsUserWait).toBe(drew.needsDrewWait);
    expect(needsUserOwnerItems).toBe(drew.needsDrewOwnerItems);
    expect(needsUserWaitCounts).toBe(drew.needsDrewWaitCounts);
    expect(needsUserSweepTtlMs).toBe(drew.needsDrewSweepTtlMs);
    expect(shouldFetchNeedsUserCensus).toBe(drew.shouldFetchNeedsDrewCensus);
    expect(createNeedsUserSweeper).toBe(drew.createNeedsDrewSweeper);
    expect(buildNeedsUserCensus).toBe(drew.buildNeedsDrewCensus);
    expect(defaultNeedsUserFile).toBe(drew.defaultNeedsDrewFile);
    expect(validateNeedsUser).toBe(drew.validateNeedsDrew);
    expect(raiseNeedsUser).toBe(drew.raiseNeedsDrew);
    expect(needsUserAnswerHandle).toBe(drew.needsDrewAnswerHandle);
    expect(getNeedsUser).toBe(drew.getNeedsDrew);
    expect(listOpenNeedsUser).toBe(drew.listOpenNeedsDrew);
  });

  test("incident key: needsUser is the A3 spelling, needsDrew the legacy one", () => {
    expect(needsUserIncidentKey("ledger-42")).toBe("needs-user:ledger-42");
    expect(drew.needsDrewIncidentKey("ledger-42")).toBe("needs-drew:ledger-42");
  });

  test("an alias computes the same result as the original", () => {
    expect(needsUserListUrl("developing-today/code", "user/review", 2)).toBe(
      drew.needsDrewListUrl("developing-today/code", "user/review", 2),
    );
    expect(needsUserWaitCounts).toBe(drew.needsDrewWaitCounts);
  });
});

describe("needs-drew-answer module: needsUser aliases", () => {
  test("validateNeedsUserChoice is validateNeedsDrewChoice by identity", () => {
    expect(validateNeedsUserChoice).toBe(answer.validateNeedsDrewChoice);
  });

  test("the alias validates a choice the same way", () => {
    const item = {
      options: [
        { id: "red", label: "Red" },
        { id: "blue", label: "Blue" },
      ],
    } as Parameters<typeof validateNeedsUserChoice>[0];
    expect(validateNeedsUserChoice(item, { optionId: "red" })).toEqual({
      ok: true,
      value: { optionId: "red" },
    });
    expect(validateNeedsUserChoice(item, { optionId: "green" }).ok).toBe(false);
    expect(validateNeedsUserChoice(item, {}).ok).toBe(false);
  });
});

describe("server-decision-routes module: needsUser aliases", () => {
  test("afterNeedsUserAnswered is afterNeedsDrewAnswered by identity", async () => {
    // Dynamic import under the PM_AGG_DEV guard, the pattern the
    // edge-answers suite documents: server-decision-routes pulls in
    // server-wiring, whose top-level loadConfig() throws when
    // PM_AGG_SOURCE is unset outside dev mode, so a static import of
    // the routes module would take this whole file down at load time
    // in combined-suite runs. Set the dev switch just for the import
    // and restore the environment for the other suites sharing this
    // process.
    const prevDev = process.env.PM_AGG_DEV;
    const prevSource = process.env.PM_AGG_SOURCE;
    if (prevSource !== "live" && prevSource !== "fixtures" && prevDev !== "1") {
      process.env.PM_AGG_DEV = "1";
    }
    try {
      const decisionRoutes = await import("../src/server-decision-routes.ts");
      expect(decisionRoutes.afterNeedsUserAnswered).toBe(decisionRoutes.afterNeedsDrewAnswered);
    } finally {
      if (prevDev === undefined) delete process.env.PM_AGG_DEV;
      else process.env.PM_AGG_DEV = prevDev;
    }
  });
});

describe("render-attention module: needsUser aliases", () => {
  test("needsUserCensusHtml is needsDrewCensusHtml by identity", () => {
    expect(needsUserCensusHtml).toBe(renderAttention.needsDrewCensusHtml);
  });

  test("the alias renders the same unavailable answer as the original", () => {
    expect(needsUserCensusHtml(undefined)).toBe("");
    expect(needsUserCensusHtml(null)).toContain("Unavailable");
  });
});
