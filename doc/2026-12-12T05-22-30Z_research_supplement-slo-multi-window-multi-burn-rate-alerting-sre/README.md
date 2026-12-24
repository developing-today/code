# Track G Supplement (G58-G60): Error Budgets & Multi-Window, Multi-Burn-Rate SLO Alerting

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Operations & Diagnostics) -- `G58`, `G59`, `G60`
- **Created**: 2026-12-12T05:22:30Z

## 1. Scope & Motivation

Alerting directly on static error-rate thresholds (e.g., "error rate >= SLO threshold")
creates chronic pager fatigue on brief spikes while still missing slow degradations.
The Google SRE Workbook's **Multi-Window, Multi-Burn-Rate** model ties every page and
ticket directly to how fast a service is consuming its remaining SLO error budget.

## 2. Evolution of SLO Alerting Strategies (`G58`)

| Approach (SRE Workbook)              | Mechanism                                                                       | Limitation / Strength                                                     |
| ------------------------------------ | ------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| **1. Error Rate >= SLO Threshold**   | Fires whenever short-window error rate exceeds `1 - SLO`                        | Extremely noisy; low precision on transient blips                         |
| **2. Increased Alert Window**        | Lengthens evaluation window to smooth noise                                     | Slow reset time -- alert stays firing long after recovery                 |
| **3. Incrementing Alert Duration**   | Requires sustained threshold breach for `D` minutes                             | Misses severe short outages that burn budget quickly                      |
| **4. Single Burn-Rate Alert**        | Alerts when error budget consumption rate exceeds `N`x nominal                  | One fixed burn rate cannot catch both rapid outages and slow leaks        |
| **5. Multiple Burn-Rate Alerts**     | Separate fast-burn (page) and slow-burn (ticket) rules                          | Improves detection across severities, but long windows still reset slowly |
| **6. Multi-Window, Multi-Burn-Rate** | Pairs each long window with a shorter confirmation window (e.g., 1/12th length) | High precision, fast detection, and rapid reset once errors stop          |

Primary reference:

- Google SRE Workbook -- Alerting on SLOs: https://sre.google/workbook/alerting-on-slos/

## 3. Why Pairing Long & Short Windows Matters (`G59`)

- **Fast Reset After Mitigation**: Without a short confirmation window, a 1-hour or
  6-hour burn-rate alert continues paging for hours after the root cause is already
  fixed. Requiring _both_ the long window and a short window (such as 5m + 1h for
  high-severity pages, and 30m + 6h for medium-severity pages) clears the alert within
  minutes once the incident stops.
- **Page vs. Ticket Separation**: Reserve immediate paging for fast burn rates that
  threaten to exhaust a significant share of the monthly error budget in hours, and
  route slower multi-day burns to actionable tickets rather than waking operators.

## 4. Operational Recommendations for ID (`G60`)

1. **Define User-Facing SLIs First**: Anchor SLO alerts on user-visible sync success
   ratio and request latency good/total ratios rather than internal CPU or memory
   gauges.
2. **Adopt Two-Tier Multi-Window Burn-Rate Rules**: Pair fast-burn paging rules
   (short + medium windows) with slow-burn ticket rules (multi-hour + multi-day windows)
   so both sudden regressions and gradual degradation are caught cleanly.
3. **Avoid Alerting on Zero/Low-Traffic Noise**: Guard burn-rate expressions with a
   minimum request-volume threshold or synthetic probes on low-traffic ID deployments
   so a single failed request does not trigger a false page.
