import json

p = {
    "schema": "repo-task/v1",
    "kind": "small_fix",
    "repo": "developing-today-forks/opencode",
    "issue": {
        "number": 3050,
        "url": "https://github.com/developing-today-forks/opencode/issues/3050",
        "title": "fix(core): scoped request hooks must prove seated-package ownership; add hijack integration regression",
    },
    "problem": "Provider-scoped hooks can silently retarget a provider without proving declared/seated package ownership. Original PR1874 also omitted required conflicting-plugin recording-listener acceptance.",
    "scope": {
        "include": [
            "Implement package-backed hook ownership; start from scoped non-owner regression.",
            "Add conflicting-plugin recording-listener integration test and preserve legitimate owning hooks.",
            "Read #3050 and #1858 acceptance, PR1874, and current hooks source before editing.",
        ],
        "exclude": ["No production deploys", "Do not reopen #1858"],
    },
    "acceptance": [
        "Scoped non-owner rewrite cannot be silent; logging names plugin/provider or rewrite is blocked.",
        "Conflicting plugin regression sends request to configured/native baseURL with listener assertion; owned hook remains functional.",
        "Targeted ownership/session request tests pass with stated oracle.",
    ],
    "tests": [
        "New failing-first scoped-non-owner test",
        "Recording-listener conflicting-plugin integration regression",
        "Targeted ownership and session-request tests remotely",
    ],
    "risk": {"level": "medium", "flags": []},
    "evidence": [
        "https://github.com/developing-today-forks/opencode/pull/1874",
        "https://github.com/developing-today-forks/opencode/issues/1858",
        "https://github.com/developing-today-forks/opencode/issues/3050",
    ],
    "context_refs": ["https://github.com/developing-today/code/issues/13879"],
    "dedupe": {
        "checked_at": "2026-12-06T03:54:00Z",
        "basis": "Public searches for #1858/#1874/ownership/scoped-hook/recording-listener and current main; related #2210/#2318/#2838 do not repair hooks ownership.",
    },
    "priority_reason": "High: silent routing ownership bypass for scoped unrelated plugins; source-reproduced current-main boundary issue.",
    "timebox_minutes": 45,
    "labels": ["kind/bug", "priority/high", "effort/s", "queue/queued"],
}
out = {
    "queue": "repo-health-opencode-pilot",
    "title": p["issue"]["title"],
    "body": p["problem"],
    "priority": 20,
    "dedupe_key": "repo-health:v1:fix:developing-today-forks/opencode:issue:3050",
    "payload": p,
    "max_attempts": 1000,
}
json.dump(out, open("gap-packet.json", "w"), indent=2)
