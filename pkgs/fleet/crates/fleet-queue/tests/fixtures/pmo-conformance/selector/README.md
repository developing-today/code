# `selector` family

Contract owner: PRI-01 (#9478), `fleet-queue/src/work/priority.rs`.

`cases.json` holds the `fleet.queue` v1 profile as wire JSON, request
resolutions (absent, numeric, named, unknown name, out-of-range),
invalid profile patches, a claim-order case and a mixed-profile
negative.

Per Drew's #19177 ruling the queue profile is a **free integer**: every
`fleet.queue` value in `1..=999` is valid and stored unchanged (so
`"35"` resolves to `35`), while out-of-range integers such as `"0"` and
`"1000"` are refused with `off_profile_value`. The named anchors
(`expedite = 15`, `next-up = 25`) are named projections only; they do
not restrict other integers.
