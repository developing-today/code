# `@automerge/prosemirror` & Loro Rich-Text Editor Bindings

- **Slug**: `automerge-prosemirror-rich-text-bridge`
- **Category**: `software-tools`
- **Lane**: `lane-2` (`decentralization-and-protocols`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Peritext & Rich-Text CRDT Concurrent Formatting](../topics-concepts/peritext-rich-text-crdt-concurrent-formatting.md)
  - [ProseMirror Collaborative Editing](./prosemirror.md)

## Overview

[`@automerge/prosemirror`](https://github.com/automerge/automerge-prosemirror) bridges Automerge's Peritext-based rich-text CRDT with ProseMirror's editor state via a single `init(handle, ["text"])` entrypoint that returns `{ schema, pmDoc, plugin }` ([Automerge ProseMirror Cookbook](https://automerge.org/docs/cookbook/rich-text-prosemirror-react/)).

## Initial Takeaways & Open Questions

- **Beta Constraints**: Upstream marks the plugin beta-quality and requires adhering to Automerge's mapped ProseMirror schema subset plus waiting for `handle.whenReady()` before editor initialization.
- **Next Deep-Research Questions**:
  1. Benchmark document load time, memory usage, and typing latency on 50 KB+ collaborative docs in `@automerge/prosemirror` vs. `loro-prosemirror` vs. `y-prosemirror`.
  2. Design custom block-node (tables, code blocks, embeds) mappings for `Super` without breaking Peritext mark ranges.
