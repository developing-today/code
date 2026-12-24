# Audit: `metricsgeneration.MatchAttributes` gate on multi-series OTel pipelines

Follow-up to the research supplement in this directory; closes the audit
requested by developing-today/code#27083 (batch `21513-b276` Track G).
Refs #21513, #18437, #20785.

## The hazard

The OpenTelemetry Collector Contrib `metricsgenerationprocessor`
(configured as `metricsgeneration`) derives metrics from `calculate`
rules over `metric1` and `metric2`. Upstream documents the pairing
behaviour precisely:

- Feature gate `metricsgeneration.MatchAttributes` is **disabled by
  default**. With it disabled, the value used for `metric2` in every
  calculation is simply **the first data point's value** -- regardless of
  attributes.
- With the gate enabled, calculations pair data points whose
  overlapping attributes match.

So on any pipeline where `metric2` carries multiple attribute series
(for example one `node.cpu.limit` series per node, or one limit series
per pod), the default silently applies one series' value to every
`metric1` series. The output metric looks well-formed; the values are
wrong for every series except the one that happened to be first. There
is no error, no dropped point, and no log line to alert on -- which is
why this needs an explicit audit rather than monitoring.

## Audit of this repository (2026-12-24)

Code search over `developing-today/code` for `metricsgeneration`
returns exactly one file: this supplement's `README.md`. A search for
`MatchAttributes` likewise returns only that file. **There are no
Collector pipeline configs or examples in this repository using
`metricsgenerationprocessor` calculate rules**, so there is no
in-repo config to fix and no multi-series `metric2` input in scope
today. The gate rule below is the standing requirement for the first
config that does use it, recorded here so the audit does not have to
be re-derived when that config lands.

## Standing rule for any future pipeline

1. **Multi-series `metric2` requires the gate.** If `metric2` can
   carry more than one attribute series, the Collector must be
   started with the gate explicitly enabled:

   ```sh
   otelcol-contrib --config config.yaml \
     --feature-gates=metricsgeneration.MatchAttributes
   ```

   (Collector feature gates are set on the command line, not in the
   pipeline YAML; a config file alone cannot enable this gate, so the
   deployment unit -- systemd unit, container args, Helm values -- is
   part of the audit surface.)

2. **Single-series exception must be documented, not assumed.** The
   gate may stay disabled only when `metric2` is provably a single
   series (for example a cluster-wide constant gauge with no
   attributes). Record the exception beside the rule in the config,
   naming the evidence: which receiver produces `metric2`, why it
   emits exactly one series, and what change would invalidate that
   (adding a resource attribute, switching receivers, sharding by
   node). An undocumented exception is treated as a defect.

3. **Check the overlap, not just the count.** With the gate enabled,
   pairing is on _overlapping_ attributes. If `metric1` is labelled
   `{pod, node}` and `metric2` only `{node}`, each pod series pairs
   with its node's series -- usually the intent. If the attribute sets
   are disjoint, nothing pairs and the derived metric is not emitted
   at all (empty-metric suppression), which fails loudly in
   dashboards rather than silently -- the preferable failure mode.

4. **`scale` rules are exempt.** They have no `metric2`; the gate does
   not affect them.

## Verification procedure for a config under audit

```sh
# 1. Find every calculate rule and its metric2.
grep -rn -A5 'type: calculate' <config-dir>

# 2. For each metric2, determine series cardinality from the receiver
#    that produces it (docs or a live scrape), not from the rule.

# 3. Confirm the gate on the running Collector, not just in source:
#    the startup log lists enabled feature gates; or check the
#    process arguments / deployment spec for
#    --feature-gates=metricsgeneration.MatchAttributes

# 4. Spot-check one derived series by hand: pick a metric1 series
#    whose matching metric2 series is NOT the first, and recompute.
```

Step 4 is the only check that distinguishes "gate enabled" from "gate
enabled and pairing as intended"; steps 1-3 can all pass while
disjoint attribute sets suppress the output entirely.

## Sources

- Upstream processor README (gate name, disabled-by-default, first
  data point semantics): https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/metricsgenerationprocessor/README.md
- Supplement in this directory (`README.md`), batch `21513-b276`
  Track G.
