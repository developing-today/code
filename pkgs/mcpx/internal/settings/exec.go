package settings

// execSettings are the knobs for running a script and for the artifacts it
// produces.
//
// Two groups in one file because they are one feature: an artifact only
// exists because a script produced it, and every question about delivery is a
// question about how the run reports back.

import "github.com/developing-today/code/pkgs/mcpx/internal/defaults"

func execSettings() []Setting {
	return append(execRunSettings(), artifactSettings()...)
}

func execRunSettings() []Setting {
	return []Setting{
		{
			Path: "exec.timeout", Scope: ScopeCall, Hot: true, Commands: runCommands, Kind: KindDuration, Default: "120s",
			Name:  "Exec timeout",
			Short: "kill a script after this long",
			Long: "Applies wherever the script runs. A run over /v1/exec is bounded " +
				"by the same value, because a daemon holding a runaway script is " +
				"worse than a terminal holding one: nobody is watching it.",
		},
		{
			Path: "exec.output", Scope: ScopeCall, Hot: true, Commands: runCommands, Kind: KindEnum, Default: "text",
			Enum:        []string{"text", "structured", "stream"},
			FlagAliases: []string{"output"},
			Name:        "Output shape",
			Short:       "text for a terminal, structured for one document, stream for frames",
			Long: "Text is the default at the command line and nothing else is: " +
				"stdout is the script's answer and a person reading it wants it " +
				"unadorned. /v1/exec and the MCP tool default to structured, " +
				"because their callers want the emits, the logs and the artifact " +
				"list as fields rather than as text they have to scrape. Stream " +
				"delivers the same information as frames as they happen, which is " +
				"what lets a consumer read the result and stop before downloading " +
				"artifacts it does not want.",
		},
		{
			Path: "exec.maxOutputBytes", Scope: ScopeCall, Hot: true, Commands: runCommands, Kind: KindBytes, Default: "64KiB",
			Name:  "Max returned stdout bytes",
			Short: "cap the stdout a run returns, with a truncation marker",
			Long: "Applied at the execsvc Result boundary, so the CLI, /v1/exec " +
				"and the MCP tool all return the same capped stdout. When a " +
				"run's stdout exceeds the cap, the returned stdout keeps the " +
				"first bytes that fit and ends with a marker naming how many " +
				"bytes were dropped, and the result sets stdoutTruncated. " +
				"The full output is unchanged wherever a full record already " +
				"exists (run record / artifacts). 0 disables the cap. Stdout " +
				"is the script's answer; one chatty script must not be able " +
				"to dump unbounded output into the caller's context, which " +
				"is the exact cost code mode exists to avoid (CODE-16).",
		},
		{
			Path: "script.resultBudget", Scope: ScopeCall, Hot: true, Commands: runCommands, Kind: KindBytes, Default: "0",
			Name:  "Result budget",
			Short: "spill an emitted or final value over this size to an artifact",
			Long: "Off (0) by default, which leaves every result exactly as " +
				"before. Set, a value the script hands back with emit() or " +
				"as its final expression whose JSON is larger than the " +
				"budget is written once to the artifact store and replaced " +
				"in the result by {spilled: true, artifact, uri, bytes, " +
				"preview}: bytes is the full serialized size and preview " +
				"its first few hundred bytes, so the caller sees that it " +
				"spilled and can fetch it, and nothing is silently cut. " +
				"Printed output (console.log) is never projected; " +
				"exec.maxOutputBytes bounds that. A value exactly at the " +
				"budget passes through. 262144 (256KiB) is a reasonable " +
				"value when a caller's context is the cost (#21058).",
		},
		{
			Path: "exec.where", Scope: ScopeCall, Hot: true, Commands: runCommands, Kind: KindEnum, Default: "auto",
			Enum:  []string{"auto", "local", "remote"},
			Name:  "Where a script runs",
			Short: "in this process, or on the daemon",
			Long: "Auto runs locally when the daemon is on this machine and on the " +
				"daemon when it is not. Local is what a person at a terminal wants: " +
				"the script owns the terminal, reads the real standard input and " +
				"resolves relative paths against the working directory. Remote is " +
				"what makes a daemon on another machine useful, and what lets a " +
				"caller with no mcpx binary -- the opencode plugin -- run a script " +
				"at all.",
		},
	}
}

func artifactSettings() []Setting {
	return []Setting{
		{
			Path: "artifacts.enabled", Scope: ScopeDaemon, Kind: KindBool, Default: "true",
			Name:  "Artifacts",
			Short: "whether the daemon keeps files scripts produce",
			Long: "Off, artifact() fails and nothing is written. The store is a " +
				"directory of other people's bytes with a quota and a TTL, and " +
				"somewhere it should not exist at all.",
		},
		{
			Path: "artifacts.dir", Scope: ScopeCall, Hot: true, Commands: runCommands, Kind: KindString, Default: "",
			Name:  "Artifacts directory",
			Short: "write this run's artifacts here",
			Long: "A directory the caller can read. When it is on the same machine " +
				"as the daemon the files are copied from the store into it; this still " +
				"requires file I/O. Names are sanitised and " +
				"collisions get a numeric suffix; nothing is ever overwritten.",
		},
		{
			Path: "artifacts.delivery", Scope: ScopeCall, Hot: true, Commands: runCommands, Kind: KindEnum, Default: "reference",
			Enum:  []string{"reference", "inline", "stream"},
			Name:  "Delivery",
			Short: "how artifact bodies reach the caller",
			Long: "Reference hands back an id and a URI and nothing else, which is " +
				"the only mode whose cost does not scale with what the script " +
				"happened to produce. Inline base64s the body into the result, " +
				"bounded by artifacts.inlineMaxBytes. Stream sends bodies as frames " +
				"after the end frame, so a consumer can read the answer and " +
				"disconnect before paying for them.",
		},
		{
			Path: "artifacts.ttl", Scope: ScopeDaemon, Kind: KindDuration, Default: "24h",
			Name:  "Artifact retention",
			Short: "how long an artifact is kept before it is collected",
		},
		{
			Path: "artifacts.idleTtl", Scope: ScopeDaemon, Kind: KindDuration, Default: defaults.Builtin().Artifacts.IdleTTL,
			Name:  "Artifact idle time to live (opt-in renewal)",
			Short: "when set, reading an artifact renews it for this long; off keeps absolute expiry",
			Long: "The opt-in half of the touch-on-read convention " +
				"(docs/decisions/0006-ttl-touch-on-read.md) for artifacts. " +
				"Zero -- the default -- is off: an artifact expires " +
				"artifacts.ttl after it is stored, exactly as before. When " +
				"set, an item read of a live artifact renews its deadline " +
				"to now plus this long, bounded by artifacts.maxAge from " +
				"its creation. Listing artifacts is a collection read and " +
				"does not renew them, and a read never revives an expired " +
				"artifact or shortens an explicit per-artifact lifetime.",
		},
		{
			Path: "artifacts.maxAge", Scope: ScopeDaemon, Kind: KindDuration, Default: defaults.Builtin().Artifacts.MaxAge,
			Name:  "Artifact maximum age",
			Short: "the absolute ceiling on a renewed artifact's life, however often it is read",
			Long: "Touch-on-read renewal (artifacts.idleTtl) can never push " +
				"an artifact's deadline past its creation plus this long. " +
				"The ceiling is what keeps an artifact somebody keeps " +
				"fetching from living forever. It has no effect while " +
				"artifacts.idleTtl is off.",
		},
		{
			Path: "artifacts.maxBytes", Scope: ScopeDaemon, Kind: KindBytes, Default: "64MiB",
			Name:  "Per-artifact limit",
			Short: "the largest single artifact that may be stored",
			Long: "Exceeding it is an error rather than a truncation. A truncated " +
				"screenshot is worse than a refused one, because it looks like it " +
				"worked.",
		},
		{
			Path: "artifacts.quota", Scope: ScopeDaemon, Kind: KindBytes, Default: "1GiB",
			Name:  "Store quota",
			Short: "the total the artifact store may hold",
			Long: "Counted over distinct content: the store is addressed by sha256, " +
				"so two registrations of the same bytes cost one copy.",
		},
		{
			Path: "artifacts.inlineMaxBytes", Scope: ScopeCall, Hot: true, Kind: KindBytes, Default: "1MiB",
			Name:  "Inline limit",
			Short: "the largest artifact that may be base64'd into a result",
			Long: "Well under the per-artifact limit on purpose. Inline delivery " +
				"puts bytes into the caller's context, which is the cost this " +
				"whole feature exists to avoid.",
		},
		{
			Path: "artifacts.chunkBytes", Scope: ScopeDaemon, Kind: KindBytes, Default: "256KiB",
			Plumbing: true,
			Name:     "Stream chunk size",
			Short:    "how much of a body one streamed frame carries",
		},
		{
			Path: "artifacts.gcInterval", Scope: ScopeDaemon, Kind: KindDuration, Default: "10m",
			Plumbing: true,
			Name:     "Collection interval",
			Short:    "how often expired artifacts are swept",
		},
		{
			Path: "artifacts.interceptImages", Scope: ScopeCall, Hot: true, Kind: KindBool, Default: "true",
			Name:  "Intercept inline media",
			Short: "turn image and audio content in a result into artifact references",
			Long: "An upstream tool that returns a screenshot returns it as base64 " +
				"image content. Left alone that lands in an agent's context, where " +
				"one screenshot costs more than the rest of the task. With this on, " +
				"and only when the caller declared it can receive artifacts, the " +
				"block is stored and replaced by a resource_link. The script still " +
				"sees the original bytes: a script that cannot inspect the image it " +
				"just took is a worse script.",
		},
	}
}
