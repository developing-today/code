# Feed Reader core

This first slice adds a shared parser model for RSS 2.0 and Atom entries. It
normalizes feed and entry titles, links, identifiers and summaries so later
slices can add subscriptions, reading state and surface adapters without
re-parsing the source format.

Run its focused expectations with:

```sh
cd pkgs/id && roc test packages/id-feed-reader/main.roc
```
