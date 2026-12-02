# fleet opencode, openchamber, mcpx — tool adapters

The pass-1 tool adapters (design #10390, slice S1) give the four
pass-1 tools one fleet surface: `fleet opencode`, `fleet openchamber`,
`fleet mcpx`, and the `endpoint` and `raw` verbs of `fleet id`. They
are in the full build only, behind the `tools` capability.

## Endpoint resolution

Every adapter resolves its endpoint in this order:

1. `--endpoint <target>` on the command line;
2. `endpoint` in the tool's section of the fleet config (`[opencode]`,
   `[openchamber]`, `[id]`, `[mcpx]`);
3. `FLEET_OPENCODE_ENDPOINT`, `FLEET_OPENCHAMBER_ENDPOINT`,
   `FLEET_ID_ENDPOINT` or `FLEET_MCPX_ENDPOINT`;
4. the tool's standard-local target.

Empty and whitespace-only levels count as unset. The winning value is
used exactly as given. Only OpenCode has a standard-local target,
`http://127.0.0.1:13420`; OpenChamber, ID and mcpx have none, so with
nothing set they report `delegate`: their own CLI or socket resolution
decides.

## fleet &lt;tool&gt; endpoint

```
fleet opencode endpoint [--endpoint <target>] [--json]
```

Prints `endpoint:` and `source:` (`flag`, `setting`, `env`,
`standard` or `delegate`), plus `remote:` for an http(s) target.
`--json` prints one object with `tool`, `endpoint`, `source` and
`remote`.

## fleet &lt;tool&gt; raw

```
fleet opencode raw --raw-path <path> [--raw-body <text> | --raw-body-file <file|->]
                   [--endpoint <target>] [--method <METHOD>] [--allow-remote] [--dry-run]
```

Sends the path and body exactly as supplied. The URL is the resolved
base followed by the path, with no joining, trimming or
normalisation; the path must start with `/`. The method defaults to
GET without a body and POST with one. The response body goes to
stdout byte for byte and `HTTP <status>` to stderr; exit 0 for 2xx,
1 otherwise.

Safety rules:

- A host other than `localhost` or a loopback address is refused
  unless `--allow-remote` is given.
- The body is never printed or logged. `--dry-run` prints the method,
  URL, source and body length only.
- Raw mode is not a shell command, does no path discovery and attaches
  no credential in this slice; the target's own authorisation applies.
  Credential handoff is slice S2.

Usage errors and refusals exit 2 before anything is sent.
