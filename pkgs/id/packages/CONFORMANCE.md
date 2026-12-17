# Roc package conformance evidence

The static `scripts/roc-kit.py packages` inventory lists exports, import
claims and candidate consumer manifests. An import in a manifest is not
proof that a test ran or that every exposed operation was tested.

On an authorized Fleet runner, with the pinned `roc` on PATH and a clean
checkout, run from `pkgs/id`:

```sh
record=$(mktemp)
python3 -B scripts/roc_package_conformance.py record --format json \
  --package id-calendar-recurrence --package id-layout > "$record" &&
python3 -B scripts/roc_package_conformance.py render "$record"
```

`render` checks freshness before printing the table and does not rerun the
consumer suites. Use `check` for freshness alone, or `record --format markdown`
for a one-step run and table. Rendering (like checking) is not a test verdict;
keep the preceding `record` exit status in any publishing step.
When publishing selected packages, pass `--require-passed PACKAGE` to
`render` or `check` (repeat for each required package). A missing pass
returns an error before rendering any table; it does not rerun tests.
Both formats list the full inventory. A selected fixture is marked
`suite-passed` only when its invocation succeeds with a positive Roc
test total. The count is **aggregate**, including dependencies; it does
not independently show which assertions ran in the dedicated fixture. The recorder
prefers a package's own `tests/package.roc`. A known dedicated external fixture,
like the Portions suite, also qualifies if the inventory observes its import.
A package with only shared fixtures remains `no-dedicated-fixture`. Other packages remain
`not-run`. A selected unavailable fixture, timeout, or failed suite
causes a nonzero exit.

Keep this evidence with the CI run rather than committing a supposedly
permanent pass. `check` verifies the JSON schema, exact Git revision,
pinned compiler version and current exports. It refuses dirty source or
a mismatched checkout. It is a freshness check, not a signature; use the
runner log and artifact to establish that the command actually ran.
A successful freshness check does not mean every suite passed.
