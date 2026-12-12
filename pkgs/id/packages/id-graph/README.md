# Pure Roc graph descriptors

This package binds one result decoder to query descriptor bytes, and
represents additions, removals and a required reset as separate outcomes.
A reset tells the consumer to obtain a new authorized projection, not to
treat the feed as a complete empty result. Bytes and IDs here grant nothing.
Host query admission, subscription transport, revocation and schema codegen
are out of scope.

Run with the repository-pinned Roc compiler on Fleet:

    roc test pkgs/id/packages/id-graph/tests/package.roc

The fixture imports the package and checks typed decoded rows, invalid row
inputs, and the deliberate distinction between removal and reset. It sends
no requests and does not test a live graph.
