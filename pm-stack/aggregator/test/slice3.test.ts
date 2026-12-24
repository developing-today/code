import { afterAll, beforeAll, describe, expect, mock, test } from "bun:test";
import { spawn, type Subprocess } from "bun";
import { chmodSync, mkdtempSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { authorizeCommentAuthor, CommentsStore, validateNewComment } from "../src/comments.ts";
import {
  dnsSectionFromRegister,
  dnsSectionFromRegisterJson,
  isDnsSection,
  parseDnsRegister,
  summarizeDns,
} from "../src/dns.ts";
import type { SessionFeedEntry } from "../src/model.ts";
import { PAGES } from "../src/pages.ts";
import { agentIdentityOf, mergeRecords, parseLaunchRecords, recordFromSessionEntry } from "../src/registry.ts";
import { renderBoard, renderDns, renderPages, renderSessions } from "../src/render.ts";
import { FIXTURE_BOARD, FIXTURE_DNS, FIXTURE_ITEMS, FIXTURE_REGISTRY, fixtureSource } from "../src/sources/fixtures.ts";

// --- DNS register parsing (#906 §1, register format from #902) --------------

const REGISTER_MD = `# DNS / Domain Register

Prose with a | pipe | table-ish line that is not the register.

| Domain | Registrar | DNS hosted at | Next renewal | Auto-renew | Renewal price (list) | Prior-year cost | Where it's used | Plan / status | Review? |
|---|---|---|---|---|---|---|---|---|---|
| later.dev | Porkbun | Porkbun | 2027-05-01 | ON | $12.87 | unknown | No public-facing use found | Unused — purpose unknown | REVIEW |
| first.de | Porkbun | Porkbun | 2027-02-09 | ON | $4.07 | unknown | No public-facing use found | Unused — \`0x111\` family (earmark inferred) | REVIEW |
| active.example | Porkbun | **Cloudflare** | 2027-02-24 | ON | $29.35 | unknown | Active, recorded: something real | **Active** — fleet infrastructure | Settled — in use |
| noprice.example | Porkbun | Porkbun | 2028-01-01 | unknown | — | unknown | Parked | Parked — namesake brand (earmark inferred) | REVIEW |
`;

describe("dns register parser", () => {
  test("parses the register table, renewal-sorted, bold cells cleaned", () => {
    const entries = parseDnsRegister(REGISTER_MD);
    expect(entries.length).toBe(4);
    expect(entries[0].domain).toBe("first.de");
    expect(entries[0].priceUsd).toBe(4.07);
    const active = entries.find((e) => e.domain === "active.example");
    expect(active?.dnsHost).toBe("Cloudflare");
    expect(active?.plan).toBe("Active — fleet infrastructure");
    expect(active?.status).toBe("active");
    expect(entries.find((e) => e.domain === "noprice.example")?.priceUsd).toBeNull();
  });

  test("rejects impossible calendar renewal dates, keeps the leap date (#2199)", () => {
    const md = [
      "# DNS / Domain Register",
      "",
      "| Domain | Registrar | DNS hosted at | Next renewal | Auto-renew | Renewal price (list) | Prior-year cost | Where used | Plan / status | Review? |",
      "|---|---|---|---|---|---|---|---|---|---|",
      "| feb30.example | Porkbun | Porkbun | 2026-02-30 | ON | $20.00 | unknown | Parked | Parked | REVIEW |",
      "| month13.example | Porkbun | Porkbun | 2026-13-01 | ON | $30.00 | unknown | Parked | Parked | REVIEW |",
      "| month00.example | Porkbun | Porkbun | 2026-00-10 | ON | $40.00 | unknown | Parked | Parked | REVIEW |",
      "| apr31.example | Porkbun | Porkbun | 2026-04-31 | ON | $50.00 | unknown | Parked | Parked | REVIEW |",
      "| leap.example | Porkbun | Porkbun | 2024-02-29 | ON | $5.00 | unknown | Parked | Parked | REVIEW |",
      "| real.example | Porkbun | Porkbun | 2027-01-15 | ON | $10.00 | unknown | Parked | Parked | REVIEW |",
    ].join("\n");
    const entries = parseDnsRegister(md);
    expect(entries.map((e) => e.domain)).toEqual(["leap.example", "real.example"]);
    const section = dnsSectionFromRegister(md, "2026-10-25T00:00:00Z", "test");
    expect(section?.totalAnnualListUsd).toBe(15);
  });

  test("classifies active / earmarked / unused from the plan cell", () => {
    const entries = parseDnsRegister(REGISTER_MD);
    const byStatus = (s: string) => entries.filter((e) => e.status === s).map((e) => e.domain);
    expect(byStatus("active")).toEqual(["active.example"]);
    expect(byStatus("earmarked").sort()).toEqual(["first.de", "noprice.example"]);
    expect(byStatus("unused")).toEqual(["later.dev"]);
  });

  test("section totals + summary views", () => {
    const section = dnsSectionFromRegister(REGISTER_MD, "2026-10-25T00:00:00Z", "test");
    expect(section).not.toBeNull();
    expect(section?.totalAnnualListUsd).toBe(46.29);
    const summary = summarizeDns(section!, new Date("2026-12-28T00:00:00Z"), 45);
    expect(summary.nextRenewal?.domain).toBe("first.de");
    expect(summary.renewingSoon.map((e) => e.domain)).toEqual(["first.de"]);
  });

  test("auto-renew summary counts ON, OFF, and unknown values from entries", () => {
    const missingAutoRenew = {
      ...FIXTURE_DNS.entries[0],
      autoRenew: undefined as unknown as string,
    };
    const entries = [
      { ...FIXTURE_DNS.entries[0], autoRenew: "ON" },
      { ...FIXTURE_DNS.entries[1], autoRenew: "OFF" },
      { ...FIXTURE_DNS.entries[2], autoRenew: "unknown" },
      missingAutoRenew,
    ];
    const summary = summarizeDns({ ...FIXTURE_DNS, entries }, new Date("2026-12-28T00:00:00Z"));
    expect(summary.autoRenew).toEqual({ on: 1, off: 1, unknown: 2 });
  });

  test("summary ages renewals by the Chicago day, not UTC (#1684)", () => {
    // 2026-10-31T01:30:00Z is 20:30 CDT on 2026-10-30 in Chicago:
    // the UTC day has already rolled over, the Chicago day has not.
    // With the UTC derivation the domain renewing "today" (Chicago)
    // was skipped by nextRenewal and dropped from renewingSoon.
    const entry = (domain: string, renewal: string) => ({
      domain,
      registrar: "Porkbun",
      dnsHost: "Porkbun",
      renewal,
      autoRenew: "ON",
      priceUsd: 10,
      priorYearCost: "unknown",
      used: "test",
      plan: "Active — test",
      review: "",
      status: "active" as const,
    });
    const section = {
      generatedAt: "2026-10-31T01:30:00Z",
      source: "test",
      totalAnnualListUsd: 20,
      entries: [entry("today.dev", "2026-10-30"), entry("tomorrow.dev", "2026-10-31")],
    };
    const summary = summarizeDns(section, new Date("2026-10-31T01:30:00Z"), 45);
    expect(summary.nextRenewal?.domain).toBe("today.dev");
    expect(summary.renewingSoon.map((e) => e.domain)).toEqual(["today.dev", "tomorrow.dev"]);
  });

  test("summary Chicago day holds across the spring DST boundary (#1684)", () => {
    // 2026-03-08T01:30:00Z is 19:30 CST on 2026-03-07 — the evening
    // before the spring-forward. Chicago "today" is still 03-07,
    // and the 45-day horizon is a calendar count (addDaysYmd), so
    // the cutoff lands on 2026-04-21 regardless of the lost hour.
    const entry = (domain: string, renewal: string) => ({
      domain,
      registrar: "Porkbun",
      dnsHost: "Porkbun",
      renewal,
      autoRenew: "ON",
      priceUsd: 10,
      priorYearCost: "unknown",
      used: "test",
      plan: "Active — test",
      review: "",
      status: "active" as const,
    });
    const section = {
      generatedAt: "2026-03-08T01:30:00Z",
      source: "test",
      totalAnnualListUsd: 30,
      entries: [entry("today.dev", "2026-03-07"), entry("cutoff.dev", "2026-04-21"), entry("beyond.dev", "2026-04-22")],
    };
    const summary = summarizeDns(section, new Date("2026-03-08T01:30:00Z"), 45);
    expect(summary.nextRenewal?.domain).toBe("today.dev");
    expect(summary.renewingSoon.map((e) => e.domain)).toEqual(["today.dev", "cutoff.dev"]);
  });

  test("a file without the register table parses to nothing (fail-soft)", () => {
    expect(parseDnsRegister("# nothing here\n")).toEqual([]);
    expect(dnsSectionFromRegister("# nothing\n", "2026-10-25T00:00:00Z", "test")).toBeNull();
  });

  test("register.json section: JSON fields win, Markdown supplies editorial columns (#902 slice 2)", () => {
    const mdEntries = parseDnsRegister(REGISTER_MD);
    const json = JSON.stringify({
      generated_at: "2026-11-01T16:26:34Z",
      domains: [
        {
          domain: "first.de",
          registrar: "Porkbun",
          dns_hosted_at: "Porkbun",
          next_renewal: "2027-02-09",
          auto_renew: true,
          renewal_price_usd: 4.07,
          source: "porkbun-api",
        },
        {
          domain: "active.example",
          registrar: "Porkbun",
          dns_hosted_at: "Cloudflare",
          next_renewal: "2027-02-24",
          auto_renew: false,
          renewal_price_usd: 29.35,
          source: "porkbun-api",
        },
        {
          domain: "jsononly.example",
          registrar: "Porkbun",
          dns_hosted_at: "Porkbun",
          next_renewal: "2027-03-01",
          auto_renew: null,
          renewal_price_usd: null,
          source: "register-markdown",
        },
      ],
    });
    const section = dnsSectionFromRegisterJson(json, "2026-11-01T17:00:00Z", "test-json", mdEntries);
    expect(section).not.toBeNull();
    // JSON is authoritative and complete: a domain absent from the
    // Markdown still renders; a Markdown-only domain does not.
    expect(section?.entries.map((e) => e.domain)).toEqual(["first.de", "active.example", "jsononly.example"]);
    expect(section?.totalAnnualListUsd).toBe(33.42);
    const active = section?.entries.find((e) => e.domain === "active.example");
    expect(active?.priceUsd).toBe(29.35);
    expect(active?.autoRenew).toBe("OFF");
    // Editorial columns come from the Markdown row for the same domain.
    expect(active?.plan).toBe("Active — fleet infrastructure");
    expect(active?.status).toBe("active");
    const jsonOnly = section?.entries.find((e) => e.domain === "jsononly.example");
    expect(jsonOnly?.autoRenew).toBe("unknown");
    expect(jsonOnly?.priceUsd).toBeNull();
    expect(jsonOnly?.status).toBe("unused");
    expect(isDnsSection(section)).toBe(true);
  });

  test("register.json section: missing/malformed JSON yields null so the caller falls back (#902 slice 2)", () => {
    const mdEntries = parseDnsRegister(REGISTER_MD);
    expect(dnsSectionFromRegisterJson("{not json", "2026-11-01T17:00:00Z", "t", mdEntries)).toBeNull();
    expect(dnsSectionFromRegisterJson('{"domains":[]}', "2026-11-01T17:00:00Z", "t", mdEntries)).toBeNull();
    expect(dnsSectionFromRegisterJson('{"generated_at":"x"}', "2026-11-01T17:00:00Z", "t", mdEntries)).toBeNull();
    const badRow = JSON.stringify({
      domains: [
        {
          domain: "x.dev",
          registrar: "Porkbun",
          dns_hosted_at: "Porkbun",
          next_renewal: "soon",
          auto_renew: true,
          renewal_price_usd: 1,
        },
      ],
    });
    expect(dnsSectionFromRegisterJson(badRow, "2026-11-01T17:00:00Z", "t", mdEntries)).toBeNull();
    const dup = JSON.stringify({
      domains: [
        {
          domain: "x.dev",
          registrar: "Porkbun",
          dns_hosted_at: "Porkbun",
          next_renewal: "2027-01-01",
          auto_renew: true,
          renewal_price_usd: 1,
        },
        {
          domain: "x.dev",
          registrar: "Porkbun",
          dns_hosted_at: "Porkbun",
          next_renewal: "2027-01-02",
          auto_renew: true,
          renewal_price_usd: 2,
        },
      ],
    });
    expect(dnsSectionFromRegisterJson(dup, "2026-11-01T17:00:00Z", "t", mdEntries)).toBeNull();
  });

  test("register.json section: impossible renewal dates yield null, leap date kept (#4858)", () => {
    const mdEntries = parseDnsRegister(REGISTER_MD);
    const row = (domain: string, next_renewal: string) => ({
      domain,
      registrar: "Porkbun",
      dns_hosted_at: "Porkbun",
      next_renewal,
      auto_renew: true,
      renewal_price_usd: 10,
    });
    // One impossible row poisons the whole JSON section: the builder
    // returns null on ANY malformation so the caller falls back to
    // the Markdown parse, mirroring the #2199 Markdown cases (#4835).
    for (const bad of ["2027-02-30", "2026-13-01", "2026-00-10", "2026-04-31"]) {
      const json = JSON.stringify({ domains: [row("good.example", "2027-01-15"), row("bad.example", bad)] });
      expect(dnsSectionFromRegisterJson(json, "2026-11-01T17:00:00Z", "t", mdEntries)).toBeNull();
    }
    // Real dates still parse, including the leap date.
    const ok = JSON.stringify({ domains: [row("leap.example", "2024-02-29"), row("real.example", "2027-01-15")] });
    const section = dnsSectionFromRegisterJson(ok, "2026-11-01T17:00:00Z", "t", mdEntries);
    expect(section?.entries.map((e) => e.domain)).toEqual(["leap.example", "real.example"]);
    expect(section?.totalAnnualListUsd).toBe(20);
    expect(isDnsSection(section)).toBe(true);
  });

  test("register.json section: negative renewal prices yield null, zero kept (#4883)", () => {
    const mdEntries = parseDnsRegister(REGISTER_MD);
    const row = (domain: string, renewal_price_usd: number | null) => ({
      domain,
      registrar: "Porkbun",
      dns_hosted_at: "Porkbun",
      next_renewal: "2027-01-15",
      auto_renew: true,
      renewal_price_usd,
    });
    // A finite negative price is money the shared gate refuses
    // (#4226): one negative row poisons the whole JSON section, so
    // the builder returns null and the caller falls back to the
    // Markdown parse — including a mixed register whose total only
    // goes negative in aggregate.
    for (const domains of [
      [row("neg.example", -25)],
      [row("neg.example", -0.01)],
      [row("good.example", 10), row("neg.example", -40)],
    ]) {
      const json = JSON.stringify({ domains });
      expect(dnsSectionFromRegisterJson(json, "2026-11-01T17:00:00Z", "t", mdEntries)).toBeNull();
    }
    // Zero is valid money (#4226) and positive prices still build a
    // section the gate accepts — the builder/gate invariant holds.
    const ok = JSON.stringify({ domains: [row("free.example", 0), row("paid.example", 12.5)] });
    const section = dnsSectionFromRegisterJson(ok, "2026-11-01T17:00:00Z", "t", mdEntries);
    expect(section).not.toBeNull();
    expect(section?.totalAnnualListUsd).toBe(12.5);
    expect(isDnsSection(section)).toBe(true);
  });

  test("isDnsSection rejects impossible entry renewal dates (#4858)", () => {
    const good = dnsSectionFromRegister(REGISTER_MD, "2026-10-25T00:00:00Z", "test");
    expect(good).not.toBeNull();
    expect(isDnsSection(good)).toBe(true);
    const withRenewal = (renewal: unknown) => ({
      ...good,
      entries: good!.entries.map((e, i) => (i === 0 ? { ...e, renewal } : e)),
    });
    for (const bad of ["2027-02-30", "2026-13-01", "2026-00-10", "2026-04-31", "soon", 20270209, undefined]) {
      expect(isDnsSection(withRenewal(bad))).toBe(false);
    }
    expect(isDnsSection(withRenewal("2024-02-29"))).toBe(true);
    expect(isDnsSection(withRenewal("2027-01-15"))).toBe(true);
  });

  test("isDnsSection owns the finite-number + status rules (#2412)", () => {
    const good = dnsSectionFromRegister(REGISTER_MD, "2026-10-25T00:00:00Z", "test");
    expect(good).not.toBeNull();
    expect(isDnsSection(good)).toBe(true);
    const noTotal = { ...good! } as Record<string, unknown>;
    delete noTotal.totalAnnualListUsd;
    expect(isDnsSection(noTotal)).toBe(false);
    expect(isDnsSection({ ...good, totalAnnualListUsd: "46.29" })).toBe(false);
    expect(isDnsSection({ ...good, totalAnnualListUsd: null })).toBe(false);
    expect(isDnsSection({ ...good, totalAnnualListUsd: Number.NaN })).toBe(false);
    expect(isDnsSection({ ...good, totalAnnualListUsd: Number.POSITIVE_INFINITY })).toBe(false);
    const withEntry = (priceUsd: unknown) => ({
      ...good,
      entries: good!.entries.map((e, i) => (i === 0 ? { ...e, priceUsd } : e)),
    });
    expect(isDnsSection(withEntry("4.07"))).toBe(false);
    expect(isDnsSection(withEntry(Number.NaN))).toBe(false);
    expect(isDnsSection(withEntry(null))).toBe(true);
    const withStatus = (status: unknown) => ({
      ...good,
      entries: good!.entries.map((e, i) => (i === 0 ? { ...e, status } : e)),
    });
    expect(isDnsSection(withStatus("bogus"))).toBe(false);
    expect(isDnsSection(withStatus(undefined))).toBe(false);
    expect(isDnsSection(withStatus("active"))).toBe(true);
    expect(isDnsSection(withStatus("earmarked"))).toBe(true);
    expect(isDnsSection(withStatus("unused"))).toBe(true);
  });

  test("isDnsSection rejects negative money, allows zero (#4226)", () => {
    const good = dnsSectionFromRegister(REGISTER_MD, "2026-10-25T00:00:00Z", "test");
    expect(good).not.toBeNull();
    // Negative finite money passed the #2412 finiteness gate: a negative
    // total renders as negative spend and records a negative snapshot.
    expect(isDnsSection({ ...good, totalAnnualListUsd: -999 })).toBe(false);
    expect(isDnsSection({ ...good, totalAnnualListUsd: -0.01 })).toBe(false);
    // Zero is the control: a free tier totals 0 and stays valid.
    expect(isDnsSection({ ...good, totalAnnualListUsd: 0 })).toBe(true);
    const withEntry = (priceUsd: unknown) => ({
      ...good,
      entries: good!.entries.map((e, i) => (i === 0 ? { ...e, priceUsd } : e)),
    });
    expect(isDnsSection(withEntry(-4.07))).toBe(false);
    expect(isDnsSection(withEntry(-0.01))).toBe(false);
    expect(isDnsSection(withEntry(0))).toBe(true);
    expect(isDnsSection(withEntry(null))).toBe(true);
  });

  test("isDnsSection rejects impossible generatedAt dates Date.parse rolls over (#3441)", () => {
    const good = dnsSectionFromRegister(REGISTER_MD, "2026-10-25T00:00:00Z", "test");
    expect(good).not.toBeNull();
    expect(isDnsSection(good)).toBe(true);
    for (const generatedAt of ["2026-02-30T00:00:00Z", "2026-02-29T00:00:00Z", "2026-04-31T00:00:00Z"]) {
      expect(isDnsSection({ ...good, generatedAt })).toBe(false);
    }
  });
});

// --- Identity registry (#906 §3) ---------------------------------------------

const entry = (over: Partial<SessionFeedEntry>): SessionFeedEntry => ({
  sessionId: "ses_x",
  source: "opencode-sandbox",
  lastActivityAt: "2026-10-25T15:00:00Z",
  ...over,
});

describe("session registry", () => {
  test("records carry identity, parent, tokens, and task refs from the title", () => {
    const rec = recordFromSessionEntry(
      entry({
        parentId: "ses_parent",
        agent: "explore",
        title: "Work on https://github.com/developing-today/code/issues/906 today",
        outcome: null,
        activeToolCalls: 1,
      }),
      1234,
    );
    expect(rec.agentId).toBe("opencode:explore");
    expect(rec.parentId).toBe("ses_parent");
    expect(rec.tokensTotal).toBe(1234);
    expect(rec.taskRefs).toEqual(["developing-today/code#906"]);
    expect(rec.status).toBe("in-progress");
    expect(agentIdentityOf(entry({ source: "jules" })).agentId).toBe("jules");
  });

  test("launch records parse; torn lines are skipped", () => {
    const records = parseLaunchRecords(
      [
        JSON.stringify({ id: "claude-1", label: "Builder", taskRefs: ["developing-today/code#906"] }),
        "{torn",
        JSON.stringify({ id: "claude-2", label: "Reviewer", parentId: "claude-1" }),
      ].join("\n"),
    );
    expect(records.length).toBe(2);
    expect(records[0].source).toBe("claude-code");
    expect(records[1].parentId).toBe("claude-1");
  });

  test("merge keeps the record, maxes cumulative tokens, unions task refs", () => {
    const a = recordFromSessionEntry(entry({ sessionId: "ses_m", title: "t" }), 100);
    const b = { ...a, tokensTotal: 250, taskRefs: ["developing-today/code#1"], lastSeenAt: "2026-10-25T16:00:00Z" };
    const merged = mergeRecords([a], [b]);
    expect(merged.length).toBe(1);
    expect(merged[0].tokensTotal).toBe(250);
    expect(merged[0].taskRefs).toEqual(["developing-today/code#1"]);
    // A later merge with fewer tokens never lowers the cumulative total.
    expect(mergeRecords(merged, [a])[0].tokensTotal).toBe(250);
  });

  test("sparse re-read never wipes stored fields (#1560)", () => {
    const full = recordFromSessionEntry(
      entry({
        sessionId: "ses_full",
        title: "Full title",
        model: "opus-4-1",
        directory: "/home/user/git/code",
        parentId: "ses_parent",
        createdAt: "2026-10-25T14:00:00Z",
        lastActivityAt: "2026-10-25T15:00:00Z",
      }),
      500,
    );
    // A sparse feed entry: no title/model/directory/parentId stated.
    const sparse = recordFromSessionEntry(entry({ sessionId: "ses_full" }));
    expect(sparse.model).toBeUndefined();
    expect(sparse.parentId).toBeNull();
    const m = mergeRecords([full], [sparse])[0];
    expect(m.model).toBe("opus-4-1");
    expect(m.title).toBe("Full title");
    expect(m.directory).toBe("/home/user/git/code");
    expect(m.parentId).toBe("ses_parent");
    // The sparse label is just the session-id fallback; the stored one survives.
    expect(m.label).toBe("Full title");
    // Present incoming values still win: a stated model replaces, a stated parent replaces.
    expect(mergeRecords([full], [{ ...sparse, model: "sonnet" }])[0].model).toBe("sonnet");
    expect(mergeRecords([full], [{ ...sparse, parentId: "ses_new_parent" }])[0].parentId).toBe("ses_new_parent");
  });
});

// --- Comments store (#906 §2) ------------------------------------------------

describe("dashboard comments", () => {
  const dir = mkdtempSync(join(tmpdir(), "agg-comments-"));
  const file = join(dir, "comments.json");
  const drew = { kind: "drew" as const, id: "drew", label: "Drew" };
  const agent = { kind: "agent" as const, id: "ses_a", label: "OpenCode · main (laptop)", sessionId: "ses_a" };

  test("add/list/counts, triage, github result, persistence", async () => {
    const store = new CommentsStore(file);
    const note = await store.add({
      objectRef: "gh:developing-today/code#906",
      kind: "note",
      author: drew,
      body: "a note",
    });
    const msg = await store.add({
      objectRef: "gh:developing-today/code#906",
      kind: "message",
      author: drew,
      body: "please do X",
    });
    const gh = await store.add({
      objectRef: "gh:developing-today/code#906",
      kind: "github",
      author: agent,
      body: "posting this",
      githubRef: "developing-today/code#906",
    });
    expect(note.triageState).toBeUndefined();
    expect(msg.triageState).toBe("new");
    expect(gh.githubState).toBe("pending");
    expect((await store.counts()).get("gh:developing-today/code#906")).toBe(3);
    expect(await store.markTriaged([msg.id])).toBe(1);
    expect(await store.markTriaged([msg.id])).toBe(0); // idempotent
    const posted = await store.markGithubResult(gh.id, { url: "https://github.com/x#issuecomment-1" });
    expect(posted?.githubState).toBe("posted");
    // A fresh store over the same file sees the same state.
    const reloaded = new CommentsStore(file);
    expect((await reloaded.all()).length).toBe(3);
    expect((await reloaded.all()).find((c) => c.id === gh.id)?.githubUrl).toContain("issuecomment-1");
  });

  test("github result reports: empty refused, posted terminal, repeats idempotent (#1686)", async () => {
    const dir2 = mkdtempSync(join(tmpdir(), "agg-comments-result-"));
    const store = new CommentsStore(join(dir2, "comments.json"));
    const addGh = () =>
      store.add({
        objectRef: "gh:developing-today/code#906",
        kind: "github",
        author: agent,
        body: "posting this",
        githubRef: "developing-today/code#906",
      });

    // Empty report on a pending comment: refused, state unchanged.
    const pending = await addGh();
    await expect(store.markGithubResult(pending.id, {})).rejects.toThrow("url or an error");
    expect((await store.all()).find((c) => c.id === pending.id)?.githubState).toBe("pending");

    // A report carrying both url and error: refused, unchanged.
    await expect(store.markGithubResult(pending.id, { url: "https://github.com/x#1", error: "boom" })).rejects.toThrow(
      "both",
    );
    expect((await store.all()).find((c) => c.id === pending.id)?.githubState).toBe("pending");

    // Posted, then: an empty report and a later failure are both
    // refused (posted is terminal); the same url repeats as a no-op;
    // a different url conflicts.
    const posted = await addGh();
    await store.markGithubResult(posted.id, { url: "https://github.com/x#issuecomment-9" });
    await expect(store.markGithubResult(posted.id, {})).rejects.toThrow("url or an error");
    await expect(store.markGithubResult(posted.id, { error: "late failure" })).rejects.toThrow("already posted");
    const repeat = await store.markGithubResult(posted.id, {
      url: "https://github.com/x#issuecomment-9",
    });
    expect(repeat?.githubState).toBe("posted");
    await expect(store.markGithubResult(posted.id, { url: "https://github.com/x#issuecomment-10" })).rejects.toThrow(
      "different url",
    );
    const after = (await store.all()).find((c) => c.id === posted.id);
    expect(after?.githubState).toBe("posted");
    expect(after?.githubUrl).toBe("https://github.com/x#issuecomment-9");

    // Failed is not terminal against success: a retry that lands
    // moves failed -> posted; a repeat failure is a no-op.
    const retried = await addGh();
    await store.markGithubResult(retried.id, { error: "first attempt failed" });
    const again = await store.markGithubResult(retried.id, { error: "second attempt failed" });
    expect(again?.githubState).toBe("failed");
    const landed = await store.markGithubResult(retried.id, {
      url: "https://github.com/x#issuecomment-11",
    });
    expect(landed?.githubState).toBe("posted");
  });

  test("github result urls outside https://github.com/ are refused with state unchanged (#950)", async () => {
    const dir3 = mkdtempSync(join(tmpdir(), "agg-comments-url-"));
    const store = new CommentsStore(join(dir3, "comments.json"));
    const addGh = () =>
      store.add({
        objectRef: "gh:developing-today/code#950",
        kind: "github",
        author: agent,
        body: "posting this",
        githubRef: "developing-today/code#950",
      });

    // Every non-github.com scheme/host is refused on a pending
    // comment, with no githubUrl stored and state unchanged.
    const pending = await addGh();
    for (const bad of [
      "javascript:alert(document.domain)",
      "data:text/html,<script>alert(1)</script>",
      "http://github.com/developing-today/code/issues/950#issuecomment-1",
      "https://evil-github.com/developing-today/code#1",
      "https://github.com.evil.com/#1",
    ]) {
      await expect(store.markGithubResult(pending.id, { url: bad })).rejects.toThrow("https://github.com/");
      const row = (await store.all()).find((c) => c.id === pending.id);
      expect(row?.githubState).toBe("pending");
      expect(row?.githubUrl).toBeUndefined();
    }

    // The real flow still works: an https://github.com/ result URL
    // is recorded and the comment posts.
    const ok = await store.markGithubResult(pending.id, {
      url: "https://github.com/developing-today/code/issues/950#issuecomment-1",
    });
    expect(ok?.githubState).toBe("posted");
    expect(ok?.githubUrl).toBe("https://github.com/developing-today/code/issues/950#issuecomment-1");
  });

  test("a repeat report after a failed persist still lands the result on disk (#1686)", async () => {
    // Codex P2 on PR 3062: markGithubResult flips the in-memory state
    // before persist() runs. If that write fails, a repeat report hit
    // the idempotent early return and acknowledged success while the
    // on-disk comment stayed pending — after a restart it would post
    // again and duplicate the GitHub comment. The repeat must flush
    // the state to disk before returning.
    const dir2 = mkdtempSync(join(tmpdir(), "agg-comments-flush-"));
    const file2 = join(dir2, "comments.json");
    const store2 = new CommentsStore(file2);
    const addGh2 = () =>
      store2.add({
        objectRef: "gh:developing-today/code#1686",
        kind: "github",
        author: agent,
        body: "posting this",
        githubRef: "developing-today/code#1686",
      });

    // Break the filesystem under the store: the store's directory is
    // replaced by a regular file, so mkdir/write inside persist fail.
    const breakFs = () => {
      renameSync(dir2, `${dir2}-moved`);
      writeFileSync(dir2, "not a directory");
    };
    const fixFs = () => {
      rmSync(dir2);
      renameSync(`${dir2}-moved`, dir2);
    };
    const onDisk = async (id: string) => (await new CommentsStore(file2).all()).find((c) => c.id === id);

    // posted path
    const ghP = await addGh2();
    breakFs();
    await expect(store2.markGithubResult(ghP.id, { url: "https://github.com/x#issuecomment-21" })).rejects.toThrow();
    fixFs();
    expect((await onDisk(ghP.id))?.githubState).toBe("pending"); // the failed write never landed
    const repeatP = await store2.markGithubResult(ghP.id, { url: "https://github.com/x#issuecomment-21" });
    expect(repeatP?.githubState).toBe("posted");
    expect((await onDisk(ghP.id))?.githubState).toBe("posted");
    expect((await onDisk(ghP.id))?.githubUrl).toBe("https://github.com/x#issuecomment-21");

    // failed path: same shape via the failed-state early return
    const ghF = await addGh2();
    breakFs();
    await expect(store2.markGithubResult(ghF.id, { error: "first attempt failed" })).rejects.toThrow();
    fixFs();
    expect((await onDisk(ghF.id))?.githubState).toBe("pending");
    const repeatF = await store2.markGithubResult(ghF.id, { error: "first attempt failed" });
    expect(repeatF?.githubState).toBe("failed");
    expect((await onDisk(ghF.id))?.githubState).toBe("failed");
  });

  test("validation rejects anonymous authors, empty bodies, targetless github comments", () => {
    expect(validateNewComment({ objectRef: "x", kind: "note", body: "hi" }).ok).toBe(false);
    expect(validateNewComment({ objectRef: "x", kind: "note", author: drew, body: "  " }).ok).toBe(false);
    expect(validateNewComment({ objectRef: "x", kind: "github", author: drew, body: "hi" }).ok).toBe(false);
    expect(
      validateNewComment({
        objectRef: "x",
        kind: "github",
        author: drew,
        body: "hi",
        githubRef: "developing-today/code#906",
      }).ok,
    ).toBe(true);
    // Drew's authorship from a raw string author is never accepted.
    expect(validateNewComment({ objectRef: "x", kind: "note", author: "drew", body: "hi" }).ok).toBe(false);
  });
});

// --- Pages manifest + renders --------------------------------------------------

describe("pages manifest + slice-3 renders", () => {
  test("manifest registers dns + sessions; routes unique", () => {
    const routes = PAGES.map((p) => p.route);
    expect(new Set(routes).size).toBe(routes.length);
    expect(PAGES.find((p) => p.id === "dns")?.route).toBe("/dns");
    expect(PAGES.find((p) => p.id === "sessions")?.api).toBe("/api/registry.json");
  });

  test("nav + dropdown render from the manifest", async () => {
    const src = fixtureSource();
    const refs = [...FIXTURE_ITEMS.values()].map((i) => i.ref);
    const html = renderBoard(FIXTURE_BOARD, await src.items(refs), src.provenance());
    expect(html).toContain("Pages ▾");
    expect(html).toContain('value="/dns"');
    expect(html).toContain('value="/sessions"');
    expect(html).toContain("DNS register");
  });

  test("dns page renders each domain once with status filters and data-derived auto-renew counts", () => {
    const html = renderDns(FIXTURE_DNS, fixtureSource().provenance());
    expect(html).toContain("Next renewal");
    for (const entry of FIXTURE_DNS.entries) {
      // One row per domain: the domain appears in its row's anchor id
      // (dns-<domain>, the next-renewal card's link target) and as the
      // row's cell text — count rows, not raw string occurrences.
      expect(html.split('id="dns-' + entry.domain + '"').length - 1).toBe(1);
      expect(html.split(">" + entry.domain + "</strong>").length - 1).toBe(1);
    }
    expect(html).toContain('data-dns-filter="active"');
    expect(html).toContain('data-dns-filter="earmarked"');
    expect(html).toContain('data-dns-filter="unused"');
    expect(html).toContain('data-dns-filter="renewing-soon"');
    expect(html).toContain("Auto-renew</strong><br>3 ON · 0 OFF · 1 unknown");
    expect(html).not.toContain("Auto-renew is ON across the account portfolio");
    expect(html).not.toContain("<details><summary>Full register");
  });

  test("dns next-renewal card links to the actual next-renewal row, not the first row", () => {
    const past = { ...FIXTURE_DNS.entries[0], domain: "past.example", renewal: "2020-01-01" };
    const upcoming = { ...FIXTURE_DNS.entries[0], domain: "upcoming.example", renewal: "2999-01-01" };
    const section = { ...FIXTURE_DNS, entries: [past, upcoming] };
    const html = renderDns(section, fixtureSource().provenance());
    expect(html).not.toContain("See the first row");
    expect(html).toContain('href="#dns-next-renewal"');
    const rowStart = html.indexOf('id="dns-next-renewal"');
    expect(rowStart).toBeGreaterThan(-1);
    expect(html.slice(rowStart, rowStart + 500)).toContain("upcoming.example");
  });

  test("dns page without a section says so honestly", () => {
    const html = renderDns(null, fixtureSource().provenance());
    expect(html).toContain("has not reached the dashboard yet");
  });

  test("sessions page renders identities, parents, tokens", () => {
    const html = renderSessions(FIXTURE_REGISTRY, fixtureSource().provenance());
    expect(html).toContain("identity registry");
    expect(html).toContain("Muse");
    expect(html).toContain("claude-2026-10-25-slice2-review");
    expect(html).toContain("tok");
  });

  test("pages page lists the manifest", () => {
    const html = renderPages(fixtureSource().provenance());
    expect(html).toContain("/api/registry.json");
    expect(html).toContain("All pages");
  });
});

// --- OpenCode session-identity tool ---------------------------------------------

describe("opencode session-identity tool", () => {
  test("payload carries session id, parent, agent", async () => {
    mock.module("@opencode-ai/plugin", () => ({ tool: (def: unknown) => def }));
    const mod = await import("../opencode-tools/session-identity.ts");
    const payload = mod.identityPayload(
      { sessionID: "ses_1", agent: "explore", directory: "/work", worktree: "/work" },
      "ses_0",
    );
    expect(payload).toEqual({
      sessionId: "ses_1",
      parentId: "ses_0",
      agent: "explore",
      directory: "/work",
      worktree: "/work",
    });
    const def = mod.default as { execute: (a: object, c: object) => Promise<string> };
    const out = JSON.parse(await def.execute({}, { sessionID: "ses_9", agent: "main" }));
    expect(out.sessionId).toBe("ses_9");
    expect(out.parentId).toBeNull(); // no server env in tests — fail-soft
  });
});

// --- Boot: slice-3 routes over HTTP ----------------------------------------------

describe("comment operator-token authorization", () => {
  const drew = { kind: "drew", id: "drew", label: "Drew" } as const;
  const muse = { kind: "muse", id: "muse", label: "Muse" } as const;
  const agent = { kind: "agent", id: "claude-code", label: "Claude Code" } as const;
  const missing = { status: "missing" } as const;
  const configured = { status: "found", value: "test-only-operator-token" } as const;

  test("preserves the no-lockout rollout while marking legacy privileged authors unverified", () => {
    expect(authorizeCommentAuthor(drew, null, missing)).toEqual({ ok: true, authorVerified: false });
  });

  test("requires the configured token for Drew/Muse and verifies valid bearer posts", () => {
    expect(authorizeCommentAuthor(drew, null, configured)).toMatchObject({ ok: false, status: 401 });
    expect(authorizeCommentAuthor(muse, "Bearer wrong", configured)).toMatchObject({ ok: false, status: 401 });
    expect(authorizeCommentAuthor(drew, "Bearer test-only-operator-token", configured)).toEqual({
      ok: true,
      authorVerified: true,
    });
    expect(authorizeCommentAuthor(muse, "Bearer test-only-operator-token", configured)).toEqual({
      ok: true,
      authorVerified: true,
    });
  });

  test("keeps agent identities available, but fails closed if secret lookup is unavailable", () => {
    expect(authorizeCommentAuthor(agent, null, { status: "unavailable" })).toEqual({
      ok: true,
      authorVerified: false,
    });
    expect(authorizeCommentAuthor(drew, null, { status: "unavailable" })).toMatchObject({
      ok: false,
      status: 503,
    });
  });
});

let proc: Subprocess<"ignore", "pipe", "inherit"> | null = null;
let port = 0;
const tmp = mkdtempSync(join(tmpdir(), "agg-slice3-"));
const annotationsFile = join(tmp, "roadmap-annotations.json");

// #10467: starting the aggregator subprocess can take longer than bun's
// default 5 s hook budget on a loaded machine; give the hook room to
// reach its own readiness deadline and fail with that message instead.
beforeAll(async () => {
  port = 5200 + Math.floor(Math.random() * 800);
  const commentsFile = join(tmp, "comments.json");
  const bwsStub = join(tmp, "bws-empty");
  const bwsAccessToken = join(tmp, "bws-access-token");
  writeFileSync(bwsStub, '#!/bin/sh\n[ "$1" = secret ] && [ "$2" = list ] && { printf "[]\\n"; exit 0; }\nexit 1\n');
  chmodSync(bwsStub, 0o700);
  writeFileSync(bwsAccessToken, "test-only-bws-access-token\n");
  writeFileSync(commentsFile, JSON.stringify({ version: 1, comments: [] }));
  proc = spawn({
    cmd: ["bun", "run", "src/server.ts"],
    cwd: import.meta.dir + "/..",
    env: {
      ...Bun.env,
      PM_AGG_PORT: String(port),
      PM_AGG_FRESHNESS_PORT: String(port + 1000),
      PM_AGG_SOURCE: "fixtures",
      PM_AGG_COMMENTS_FILE: commentsFile,
      PM_AGG_ROADMAP_ANNOTATIONS_FILE: annotationsFile,
      PM_AGG_REGISTRY_FILE: join(tmp, "registry.json"),
      BWS_BIN: bwsStub,
      BWS_ACCESS_TOKEN_FILE: bwsAccessToken,
    },
    stdout: "pipe",
    stderr: "inherit",
  });
  const deadline = Date.now() + 8000;
  let ready = false;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/api/health`);
      if (res.ok) {
        ready = true;
        break;
      }
    } catch {
      /* not up yet */
    }
    await Bun.sleep(120);
  }
  expect(ready).toBe(true);
}, 60_000);

afterAll(() => {
  proc?.kill();
});

describe("slice-3 routes", () => {
  test("global search HTML and JSON share ref/title matching", async () => {
    const q = encodeURIComponent("developing-today/code#902");
    const data = (await (await fetch(`http://127.0.0.1:${port}/api/search.json?q=${q}`)).json()) as {
      query: string;
      total: number;
      results: { title: string; refs: string[] }[];
    };
    expect(data.query).toBe("developing-today/code#902");
    expect(data.total).toBeGreaterThan(0);
    expect(data.results.some((result) => result.refs.includes("developing-today/code#902"))).toBe(true);

    const html = await (await fetch(`http://127.0.0.1:${port}/search?q=${q}`)).text();
    expect(html).toContain("Search board and roadmap work");
    expect(html).toContain("developing-today/code#902");
    expect(html).toContain("items · fixtures");
  });

  test("dns + sessions + pages routes serve", async () => {
    const dns = await (await fetch(`http://127.0.0.1:${port}/dns`)).text();
    expect(dns).toContain("DNS / domain register");
    const dnsJson = (await (await fetch(`http://127.0.0.1:${port}/api/dns.json`)).json()) as {
      entries: unknown[];
      totalAnnualListUsd: number;
    };
    expect(dnsJson.entries.length).toBe(4);
    expect(dnsJson.totalAnnualListUsd).toBe(595.62);
    const sessions = await (await fetch(`http://127.0.0.1:${port}/sessions`)).text();
    expect(sessions).toContain("identity registry");
    // window=all: fixture last-activity is a fixed date; the default 7-day window ages it out and fails this test on later run dates.
    const registry = (await (await fetch(`http://127.0.0.1:${port}/api/registry.json?window=all`)).json()) as {
      records: { source: string }[];
      identities: { kind: string }[];
    };
    expect(registry.records.some((r) => r.source === "claude-code")).toBe(true);
    expect(registry.identities.some((i) => i.kind === "drew")).toBe(true);
    const pages = await (await fetch(`http://127.0.0.1:${port}/pages`)).text();
    expect(pages).toContain("All pages");
  });

  test("comments round-trip: post both kinds + github, triage, result", async () => {
    const post = (body: unknown) =>
      fetch(`http://127.0.0.1:${port}/api/comments`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      });
    const author = { kind: "drew", id: "drew", label: "Drew" };
    const ref = "gh:developing-today/code#906";
    const note = await post({ objectRef: ref, kind: "note", author, body: "a plain note" });
    expect(note.status).toBe(201);
    const noteComment = ((await note.json()) as { comment: { authorVerified: boolean; provenance: string } }).comment;
    expect(noteComment.authorVerified).toBe(false);
    // #9606: no Access configured here, so the body author is a claim.
    expect(noteComment.provenance).toBe("asserted-legacy");
    const msg = await post({ objectRef: ref, kind: "message", author, body: "Muse: please check X" });
    const msgBody = (await msg.json()) as { comment: { id: string } };
    const ghRes = await post({
      objectRef: ref,
      kind: "github",
      author,
      body: "for the issue",
      githubRef: "developing-today/code#906",
    });
    const ghBody = (await ghRes.json()) as { comment: { id: string } };

    const list = (await (await fetch(`http://127.0.0.1:${port}/api/comments.json?kind=message&state=new`)).json()) as {
      comments: unknown[];
      pending: { messages: number; github: number };
    };
    expect(list.comments.length).toBe(1);
    expect(list.pending.messages).toBe(1);
    expect(list.pending.github).toBe(1);

    const triage = (await (
      await fetch(`http://127.0.0.1:${port}/api/comments/triage`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ ids: [msgBody.comment.id] }),
      })
    ).json()) as { triaged: number };
    expect(triage.triaged).toBe(1);

    const result = (await (
      await fetch(`http://127.0.0.1:${port}/api/comments/github-result`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          id: ghBody.comment.id,
          url: "https://github.com/developing-today/code/issues/906#issuecomment-1",
        }),
      })
    ).json()) as { comment: { githubState: string } };
    expect(result.comment.githubState).toBe("posted");

    // Anonymous authorship is refused.
    const anon = await post({ objectRef: ref, kind: "note", body: "no author" });
    expect(anon.status).toBe(400);

    // The discuss page renders the thread + the form.
    const discuss = await (await fetch(`http://127.0.0.1:${port}/discuss/${encodeURIComponent(ref)}`)).text();
    expect(discuss).toContain("a plain note");
    expect(discuss).toContain("message to Muse");
    expect(discuss).toContain("Post as GitHub comment");
  });

  test("github-result endpoint refuses non-github.com urls with a 400 (#950)", async () => {
    const post = (body: unknown) =>
      fetch(`http://127.0.0.1:${port}/api/comments/github-result`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      });
    const author = { kind: "drew", id: "drew", label: "Drew" };
    const ref = "gh:developing-today/code#950";
    const created = (await (
      await fetch(`http://127.0.0.1:${port}/api/comments`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          objectRef: ref,
          kind: "github",
          author,
          body: "for the issue",
          githubRef: "developing-today/code#950",
        }),
      })
    ).json()) as { comment: { id: string } };
    const bad = await post({ id: created.comment.id, url: "javascript:alert(document.domain)" });
    expect(bad.status).toBe(400);
  });

  test("item page carries the dashboard comments form + kinds explainer", async () => {
    const board = (await (await fetch(`http://127.0.0.1:${port}/api/board.json`)).json()) as {
      board: { id: string }[];
    };
    const id = encodeURIComponent(board.board[0].id);
    const html = await (await fetch(`http://127.0.0.1:${port}/item/${id}`)).text();
    expect(html).toContain("Dashboard comments");
    expect(html).toContain("cform");
    expect(html).toContain('name="operatorToken"');
    expect(html).toContain("data-forget-operator-token");
  });

  test("comment API rejects forged Drew and accepts the operator token when configured", async () => {
    const tokenPort = 6100 + Math.floor(Math.random() * 800);
    const tokenComments = join(tmp, "comments-token.json");
    const tokenBwsStub = join(tmp, "bws-token");
    writeFileSync(tokenComments, JSON.stringify({ version: 1, comments: [] }));
    writeFileSync(
      tokenBwsStub,
      '#!/bin/sh\nif [ "$1" = secret ] && [ "$2" = list ]; then printf \'[{"id":"test-token-id","key":"pm-aggregator.comments-operator-token"}]\\n\'; exit 0; fi\nif [ "$1" = secret ] && [ "$2" = get ]; then printf \'{"value":"test-only-operator-token"}\\n\'; exit 0; fi\nexit 1\n',
    );
    chmodSync(tokenBwsStub, 0o700);
    const tokenProc = spawn({
      cmd: ["bun", "run", "src/server.ts"],
      cwd: import.meta.dir + "/..",
      env: {
        ...Bun.env,
        PM_AGG_PORT: String(tokenPort),
        // The parent server (spawned in beforeAll) already holds the
        // freshness IPC port inherited through Bun.env: this second
        // server needs its own, or it dies at boot and the readiness
        // loop below times out.
        PM_AGG_FRESHNESS_PORT: String(tokenPort + 2000),
        PM_AGG_SOURCE: "fixtures",
        PM_AGG_COMMENTS_FILE: tokenComments,
        PM_AGG_ROADMAP_ANNOTATIONS_FILE: join(tmp, "roadmap-token.json"),
        PM_AGG_REGISTRY_FILE: join(tmp, "registry-token.json"),
        BWS_BIN: tokenBwsStub,
        BWS_ACCESS_TOKEN_FILE: join(tmp, "bws-token-access"),
      },
      stdout: "pipe",
      stderr: "inherit",
    });
    writeFileSync(join(tmp, "bws-token-access"), "test-only-bws-access-token\n");
    try {
      const deadline = Date.now() + 8000;
      let ready = false;
      while (Date.now() < deadline) {
        try {
          if ((await fetch(`http://127.0.0.1:${tokenPort}/api/health`)).ok) {
            ready = true;
            break;
          }
        } catch {
          /* not up yet */
        }
        await Bun.sleep(120);
      }
      expect(ready).toBe(true);
      const payload = {
        objectRef: "gh:developing-today/code#941",
        kind: "message",
        author: { kind: "drew", id: "drew", label: "Drew" },
        body: "test message",
      };
      const forged = await fetch(`http://127.0.0.1:${tokenPort}/api/comments`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(payload),
      });
      expect(forged.status).toBe(401);
      const verified = await fetch(`http://127.0.0.1:${tokenPort}/api/comments`, {
        method: "POST",
        headers: { "content-type": "application/json", authorization: "Bearer test-only-operator-token" },
        body: JSON.stringify(payload),
      });
      expect(verified.status).toBe(201);
      expect(((await verified.json()) as { comment: { authorVerified: boolean } }).comment.authorVerified).toBe(true);
    } finally {
      tokenProc.kill();
    }
  });

  test("roadmap annotations round-trip through API, timeline, drill-down, and JSON; aliases survive reshuffles", async () => {
    const roadmap = (await (await fetch(`http://127.0.0.1:${port}/api/roadmap.json`)).json()) as {
      rows: { subject: string; annotations: { body: string }[] }[];
    };
    expect(roadmap.rows.length).toBeGreaterThan(1);
    const stableRef = roadmap.rows[0].subject;
    const reshuffledRef = roadmap.rows[1].subject;
    const post = (objectRef: string, body: string) =>
      fetch(`http://127.0.0.1:${port}/api/roadmap/annotations`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          objectRef,
          kind: "decision",
          date: "2026-10-12",
          author: { kind: "drew", id: "drew", label: "Drew" },
          body,
        }),
      });

    expect((await post(stableRef, "Moved after review")).status).toBe(201);
    const alias = await fetch(`http://127.0.0.1:${port}/api/roadmap/annotations/alias`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ aliasRef: reshuffledRef, stableRef }),
    });
    expect(alias.status).toBe(200);
    expect((await post(reshuffledRef, "Follow-up under the new row id")).status).toBe(201);

    const json = (await (await fetch(`http://127.0.0.1:${port}/api/roadmap.json`)).json()) as {
      rows: {
        subject: string;
        annotations: { body: string; date: string; kind: string; author: { label: string } }[];
      }[];
      annotationAliases: Record<string, string>;
    };
    const reshuffledRow = json.rows.find((row) => row.subject === reshuffledRef)!;
    expect(reshuffledRow.annotations.map((annotation) => annotation.body)).toEqual([
      "Moved after review",
      "Follow-up under the new row id",
    ]);
    expect(reshuffledRow.annotations[0]).toMatchObject({
      date: "2026-10-12",
      kind: "decision",
      author: { label: "Drew" },
    });
    expect(json.annotationAliases[reshuffledRef]).toBe(stableRef);

    const detail = await (await fetch(`http://127.0.0.1:${port}/item/${encodeURIComponent(reshuffledRef)}`)).text();
    expect(detail).toContain("Roadmap annotations");
    expect(detail).toContain("Follow-up under the new row id");
    expect(detail).toContain('name="date"');
    const timeline = await (await fetch(`http://127.0.0.1:${port}/roadmap`)).text();
    expect(timeline).toContain("Moved after review");
  });
});
