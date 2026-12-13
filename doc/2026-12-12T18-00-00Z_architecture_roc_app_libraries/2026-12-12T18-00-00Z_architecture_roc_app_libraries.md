# Portable Roc libraries for ID applications

An app should be able to move from a terminal to the browser, desktop, or a headless
host without changing how it interprets a command, updates a model or validates a field.
The repository already has application packages and adapters. This change extracts
smaller units that can also be consumed outside ID.

## Design

Group related modules behind local Roc package manifests. Keep imports explicit.
Use data and pure functions at the public boundary. Time, input, storage results and
peer events enter as values. An app can return descriptions of work for its host.
There is no implicit grant of capabilities. The host owns actual effects and coordinates
with the existing platform. Keep the libraries independent of the Rust and web runtimes.

Make the same public surface discoverable from the command line. Create working
consumer examples from the catalog and exercise imports through a separate package.
Use narrow migrations to replace duplicated logic while retaining existing app behavior,
including validation diagnostics and transcript text.

## Verified when

Each package has externally imported expectations and edge cases that pass under the
repository compiler. A fresh consumer created by the tool resolves the requested imports.
The same model can be driven by more than one adapter. Existing affected apps retain
their own test oracles. Invalid tool invocations fail before changing the destination.
