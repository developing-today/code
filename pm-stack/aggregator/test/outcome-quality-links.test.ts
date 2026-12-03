import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, test } from "bun:test";
import {
  appendOutcomeQualityLink,
  FileOutcomeQualityLinkSource,
  type OutcomeQualityLink,
} from "../src/outcome-quality-links.ts";

const tempDirs: string[] = [];

async function sourceFor(rows: unknown[]): Promise<FileOutcomeQualityLinkSource> {
  const dir = await mkdtemp(join(tmpdir(), "outcome-quality-links-"));
  tempDirs.push(dir);
  const file = join(dir, "quality.jsonl");
  await writeFile(file, rows.map((row) => JSON.stringify(row)).join("\n"), "utf8");
  return new FileOutcomeQualityLinkSource(file);
}

async function fileFor(rows: unknown[]): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "outcome-quality-links-write-"));
  tempDirs.push(dir);
  const file = join(dir, "quality.jsonl");
  await writeFile(file, rows.map((row) => JSON.stringify(row)).join("\n"), "utf8");
  return file;
}

afterEach(async () => {
  await Promise.all(tempDirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

const links: OutcomeQualityLink[] = [
  {
    id: "pr-41-reverted-by-52",
    kind: "pr-reverted-by",
    subjectRef: "developing-today/code#41",
    relatedPullRequests: ["developing-today/code#52"],
    evidenceUrl: "https://github.com/developing-today/code/pull/52",
  },
  {
    id: "pr-63-redone-by-70",
    kind: "pr-redone-by",
    subjectRef: "developing-today/code#63",
    relatedPullRequests: ["developing-today/code#70"],
    evidenceUrl: "https://github.com/developing-today/code/issues/63#issuecomment-9001",
  },
  {
    id: "issue-80-contributors",
    kind: "issue-contributors",
    subjectRef: "developing-today/code#80",
    relatedPullRequests: ["developing-today/code#41", "developing-today/code#63"],
    evidenceUrl: "https://github.com/developing-today/code/issues/80#issuecomment-9002",
  },
];

describe("outcome quality link source (#2072 first quality-link slice)", () => {
  test("treats a missing optional sidecar as no curated relationships", async () => {
    const dir = await mkdtemp(join(tmpdir(), "outcome-quality-links-empty-"));
    tempDirs.push(dir);
    expect(await new FileOutcomeQualityLinkSource(join(dir, "missing.jsonl")).read()).toEqual([]);
  });

  test("reads explicit revert, redo, and multi-PR issue links with their evidence URLs", async () => {
    const source = await sourceFor(links);
    expect(await source.read()).toEqual(links);
  });

  test("rejects a revert or redo record unless it names exactly one later PR", async () => {
    const source = await sourceFor([{ ...links[0], relatedPullRequests: [] }]);
    await expect(source.read()).rejects.toThrow("outcome_quality_link_source_corrupt");
  });

  test("rejects an issue link with fewer than two distinct contributing PRs", async () => {
    const source = await sourceFor([{ ...links[2], relatedPullRequests: ["developing-today/code#41"] }]);
    await expect(source.read()).rejects.toThrow("outcome_quality_link_source_corrupt");
  });

  test("rejects duplicate link IDs instead of hiding a conflicting relationship", async () => {
    const source = await sourceFor([links[0], { ...links[0], relatedPullRequests: ["developing-today/code#53"] }]);
    await expect(source.read()).rejects.toThrow("outcome_quality_link_source_corrupt");
  });

  test("rejects evidence links outside GitHub", async () => {
    const source = await sourceFor([{ ...links[0], evidenceUrl: "https://example.com/pull/52" }]);
    await expect(source.read()).rejects.toThrow("outcome_quality_link_source_corrupt");
  });

  test("rejects a malformed JSONL row instead of treating it as an empty source", async () => {
    const dir = await mkdtemp(join(tmpdir(), "outcome-quality-links-corrupt-"));
    tempDirs.push(dir);
    const file = join(dir, "quality.jsonl");
    await writeFile(file, "{not-json}\n", "utf8");
    await expect(new FileOutcomeQualityLinkSource(file).read()).rejects.toThrow("outcome_quality_link_source_corrupt");
  });

  test("appends a validated relationship and makes it visible to the reader", async () => {
    const file = await fileFor([]);
    expect(await appendOutcomeQualityLink(file, links[0])).toBe("appended");
    expect(await new FileOutcomeQualityLinkSource(file).read()).toEqual([links[0]]);
  });

  test("treats an identical record as idempotent and refuses an ID collision", async () => {
    const file = await fileFor([links[0]]);
    expect(await appendOutcomeQualityLink(file, links[0])).toBe("already_present");
    await expect(
      appendOutcomeQualityLink(file, { ...links[0], relatedPullRequests: ["developing-today/code#53"] }),
    ).rejects.toThrow("outcome_quality_link_id_conflict");
    expect(await new FileOutcomeQualityLinkSource(file).read()).toEqual([links[0]]);
  });
});
