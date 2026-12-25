import json, pathlib, collections

r = pathlib.Path(__file__).parent
R = "https://github.com/developing-today-forks/opencode"
rows = [
    (
        1864,
        1720,
        "audit:complete",
        "Registers direct provider-route models and resolves their concrete members with ordered/weighted routing; retains seat tests and adds direct-resolution plus route-specific diagnostic cases.",
    ),
    (
        1865,
        1862,
        "audit:complete",
        "Adds a 15-second exchange deadline and streaming 1 MiB success-body cap; tests pin timeout, overflow, malformed JSON and token-less responses without persisted credentials.",
    ),
    (
        1869,
        1868,
        "audit:complete",
        "Clears only the rejected in-flight callback attempt; retries recover on the same PKCE/state while success remains memoized and concurrent calls share one exchange.",
    ),
    (
        1870,
        1867,
        "audit:complete",
        "Parses both quoted dotenv forms with trailing comments and preserves embedded hashes; merged patch includes quote/apostrophe-in-comment regressions and issue completion evidence.",
    ),
    (
        1872,
        None,
        "audit:no-issue",
        "Native Muse provider replaces the proxy with in-process auth, tool aliasing, retry and effort normalization. Related audit #1825 records production cutover (comment 6693533989); its separate binary-auth remainder was later handled by #2164 and effort normalization by #2219. #1825 is umbrella context, not the spawning issue for this Muse-specific implementation.",
    ),
    (
        1873,
        None,
        "audit:no-issue",
        "Corrects the Vibe User-Agent constant to the captured Mistral-backend identity and updates its pinned test; no spawning issue is named.",
    ),
    (
        1874,
        1858,
        "audit:partial",
        "Package-aware settings folding landed, but a hook scoped to a provider is trusted without seated-package ownership and the required recording-listener regression is absent. Current-main source and later-work search confirm the remainder; follow-up [#3050](https://github.com/developing-today-forks/opencode/issues/3050), live task 27728. Lane 2 closure pointer posted; no reopen.",
    ),
    (
        1875,
        None,
        "audit:no-issue",
        "Drops exactly the catalog-seeded hosted API baseURL, preserving custom targets; compiled-request tests assert the real CLI gateway and local-listener endpoints.",
    ),
    (
        1878,
        1877,
        "audit:complete",
        "Measures the post-read cap in UTF-8 bytes with ASCII-over, multibyte-over and multibyte-under controls. The separate streaming-memory bound subsequently landed in #1914.",
    ),
    (
        1880,
        None,
        "audit:no-issue",
        "Restamps only the x86_64-linux nodeModules hash after the workspace dependency change; the body scopes other architectures out and records three identical hash reproductions.",
    ),
    (
        1894,
        1893,
        "audit:complete",
        "Uses the shared streaming 1 MiB reader for successful and failed Muse exchange responses; oversized success/error tests preserve small-body behavior.",
    ),
    (
        1896,
        1895,
        "audit:complete",
        "Bounds stalled WebSocket handshakes, closes/rejects on expiry, and clears the timer on settlement; tests cover direct connect timeout and cdp-unavailable propagation.",
    ),
    (
        1905,
        1904,
        "audit:complete",
        "Caps remainingPercent at 100 without rewriting published usage; negative, in-range and over-limit controls preserve the provider dispositions.",
    ),
    (
        1906,
        1885,
        "audit:complete",
        "Propagates detached through API/schema/storage/events/clients and inheritance; removes question by effective tool name and rejects stale calls. Issue comments record 211 Core and 6 Server tests before merge, resolving the stale open-PR warning in its body.",
    ),
    (
        1908,
        1907,
        "audit:complete",
        "Drops figure-less Meta key-endpoint windows independently and preserves inactive/no-data versus active/post-roll behavior; five provider-path cases cover both mixed directions and valid controls.",
    ),
    (
        1910,
        1890,
        "audit:complete",
        "The description contains every requested detached/subsession warning, foreground-parent stall consequence and record/default/continue alternative; text-only scope matches the issue.",
    ),
    (
        1911,
        "code#6492",
        "audit:completed-later",
        "Fork mcpx-src parser pin is updated and built here; the source issue also required the deployed cascade pin. Later [code#6750](https://github.com/developing-today/code/pull/6750) merged 2026-11-07T03:49:33Z and completed that step, as recorded in the issue comments.",
    ),
    (
        1914,
        1724,
        "audit:complete",
        "Bounds Turso/CDP reads, streams byte-counted readQuotaJson with cancellation, and dispositions numeric/prototype sites; source issue records all three gates green after merge.",
    ),
    (
        1916,
        1915,
        "audit:complete",
        "Figure-less Claude 200 payloads return a configured metadata-preserving no-data failure; provider tests pin empty object, empty limits, figure-less entry and real-window control.",
    ),
    (
        1918,
        1882,
        "audit:complete",
        "Codex percent and label derive from one clamped used figure; tests cover negative/over-limit and absent-percent cases plus nonpositive-limit handling.",
    ),
]
nums = json.load(open(r / "task27725.json"))["task"]["payload"]["slice"]["pr_numbers"]
assert [x[0] for x in rows] == nums
lines = [
    "## AUDIT-7 OpenCode batch 3 receipt — slice 307 / task 27725 (2026-12-06)",
    "",
    "Lane any-o recovered exactly the next 20 source-backed receipts from task 21608's frozen snapshot. All 20 PRs are merged. Full PR bodies and every returned file patch were read; returned file counts equal changed_files and every file has a patch. All spawning-issue bodies/comments were fetched with matching declared counts. Tracker/umbrella comments were count-confirmed (216/114 at claim); no hold or competing claim covered this exact set. Earlier receipts are preserved. Both trackers stay OPEN.",
    "",
    "| PR | Spawning issue | Verdict | Source-backed comparison |",
    "|---:|---|---|---|",
]
for n, i, v, e in rows:
    issue = (
        "None"
        if i is None
        else (
            f"[code#6492](https://github.com/developing-today/code/issues/6492)"
            if isinstance(i, str)
            else f"[#{i}]({R}/issues/{i})"
        )
    )
    lines.append(f"| [#{n}]({R}/pull/{n}) | {issue} | `{v}` | {e} |")
c = collections.Counter(x[2] for x in rows)
lines += [
    "",
    "**Exact-one audit-label readback:** "
    + ", ".join(f"{v} `{k}`" for k, v in c.items())
    + ". Corrected stale outcomes on #1874 and #1911; the other 18 already matched.",
    "",
    "The only newly filed remainder is #3050, with live owning-repo queue task **27728**. No issue was reopened. The closure question on #1858 was sent to Lane 2 on #13871.",
    "",
    "The final source-snapshot range is **#1921, #1922, #1925, #1929, #1930, #1935, #1936, #1937, #1938, #1940, #1944** (11 entries). No existing ledger rows or competing range were found; routed as **task 27727**, slice 308, in repo-health-code-pilot. That packet must reconcile the original snapshot after its final11 receipt; it must not close either tracker.",
    "",
    "The dated report and complete raw source supplements are landing in the associated docs-only PR. No runtime tests were rerun by this historical-source audit; verification is source/patch/count/label/ledger readback.",
]
(r / "ledger.md").write_text("\n".join(lines) + "\n")
(r / "ledger.json").write_text(json.dumps(rows, indent=2))
