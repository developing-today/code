# Example shell listing

`listing.json` lists the example artifact from the parent directory's suite
under the
[`shell-listing.v1.schema.json`](../../../shell-listing.v1.schema.json) profile.
`report.json` is the strict-profile report that
`id world contract --check-suite ../suite.json --json` produced for that suite
at the revision recorded in the report's `contract` object. The listing cites the report by the BLAKE3 digest of
its exact bytes, so the report is kept byte for byte and the formatter skips
it.

To publish a listing, sign the document as the payload of a program bundle
with the `id-shell-listing-v1` category
(`id_worlds::shell_listing::publish_listing`) and publish that bundle on any
program registry. The bundle's author key is the publisher. A reader verifies
the bundle, fetches the cited reports, and calls
`id_worlds::shell_listing::inspect` with its own contract, publisher trust list
and what it saw on a registry and when.

The artifact digest and the source location are fixture values. This example
is not release evidence, and the report in it is the publisher's self-report.
The negative cases (corrupt or missing evidence, an incompatible contract pin,
a changed artifact with the old report, an unknown publisher, a stale or
delisted listing, and an unsupported required profile) are the unit tests in
`crates/id-worlds/src/shell_listing/tests.rs`.
