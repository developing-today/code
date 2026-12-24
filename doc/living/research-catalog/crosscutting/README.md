---
created: 2026-12-20
last-modified: 2026-12-20
revision: 1
---

# Crosscutting Concerns

| Entry                                                                            | Status            | Summary                                                                         | Tracking                     |
| -------------------------------------------------------------------------------- | ----------------- | ------------------------------------------------------------------------------- | ---------------------------- |
| [`latency-ladder.md`](latency-ladder.md)                                         | `Active Baseline` | Systematic optimization discipline (`100ms → 10ms → <1ms`)                      | `#27692`, `#28444`           |
| [`ux-mobile-accessibility.md`](ux-mobile-accessibility.md)                       | `Active Baseline` | Phone portrait/landscape controls, touch targets, zoom, reduced motion          | `#27658`, `#28272`, `#28443` |
| [`security-fail-closed-jurisdictions.md`](security-fail-closed-jurisdictions.md) | `Active Baseline` | Strict tenant, jurisdiction, and capability enforcement with no silent fallback | `#27686`, `#3401`, `#9935`   |
| [`offline-sync-revalidation.md`](offline-sync-revalidation.md)                   | `Active Baseline` | Disconnected play, frozen peers, SW cache isolation, and tick revalidation      | `#27665`, `#28175`           |
| [`testing-doctrine-pbt-mbt.md`](testing-doctrine-pbt-mbt.md)                     | `Active Baseline` | Property-based tests, model-based drivers, and named-oracle discipline          | `AGENTS.md`                  |
| [`declarative-cf-turso-deploy.md`](declarative-cf-turso-deploy.md)               | `Active Baseline` | Reproducible Cloudflare and Turso provisioning with schedule registration       | `#27686`, `#8805`            |

## Change log

- r1 (2026-12-20): Initial category index with 6 crosscutting entries.
