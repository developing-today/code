import { inspectPoolOrdering } from './check-pool-ordering.mjs';
const NOW = Date.parse('2026-12-02T23:31:00Z');
const config = {
  disabled_providers: [],
  provider: {
    beam: { models: { 'beam-model': { variants: { low: {}, high: {} } } } },
    deepseek: { models: { 'deepseek-flash': { variants: { low: {}, high: {} } } } },
    _muse: { models: { 'muse-spark-1.3-contributor': { variants: { low: {}, medium: {}, high: {} } } } },
  },
  experimental: {
    provider_routes: {},
    model_routes: {
      'beam-plan': { targets: ['beam/beam-model'], selection: 'ordered' },
      'deepseek-flash-plan': { targets: ['deepseek/deepseek-flash'], selection: 'ordered' },
      'spark-plan': { targets: ['_muse/muse-spark-1.3-contributor'], selection: 'ordered' },
      scout: { targets: ['opencode-route/beam-plan', 'opencode-route/deepseek-flash-plan'], selection: 'ordered' },
      workhorse: { targets: ['opencode-route/spark-plan'], selection: 'ordered' },
      specialist: { targets: ['opencode-route/spark-plan'], selection: 'ordered' },
      summit: { targets: ['opencode-route/spark-plan'], selection: 'ordered' },
    },
  },
};
const quotaCurrent = { version: 1, providers: [
  { providerId: 'beam', state: 'ok', measuredAt: '2026-12-02T23:30:48.096Z', windows: [{ name: 'weekly', resetsAt: '2026-12-03T03:02:35.000Z' }] },
  { providerId: 'deepseek', state: 'ok', measuredAt: '2026-12-02T23:30:45.812Z', windows: [{ name: 'weekly', resetsAt: '2026-12-02T23:44:41.320Z' }] },
]};
const plans = { plans: [] };
const r = inspectPoolOrdering(config, { plans, quotaCurrent, now: NOW });
console.log(JSON.stringify({ scout: r.tiers.scout, expiry: r.expiry?.scout, issues: r.issues, notes: r.notes }, null, 1));
