package cli

import (
	"fmt"
	"os"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/codegen"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

// Command is one subcommand, described once so that help, the man page and
// the command table cannot disagree about what exists.
//
// The previous arrangement listed commands in three places -- the dispatch
// map, the help text, and nothing else, because there was no man page -- and
// the help text was already missing two of them.
type Command struct {
	Name    string
	Aliases []string
	Summary string
	// Usage is the argument shape, without the leading "mcpx".
	Usage string
	// Detail is the paragraph in the man page.
	Detail string
	// Examples are shown under the command in the man page.
	Examples []string
	// Group orders the listing.
	Group string
	// Local says why a command reaches no /v1 operation. Every command
	// either reaches one or says why it cannot, so "the CLI can do it and
	// nothing else can" is a decision written down rather than a gap nobody
	// noticed; docs/parity.md prints it.
	Local string
}

// Commands is every subcommand mcpx has: the hand-written ones, then one per
// family of /v1 operations the command line reaches through a generated
// command.
func Commands() []Command {
	return append(handCommands(), opCommands()...)
}

// opCommands describes the generated commands from the same table that
// builds them, so help, the man page and completion cover an operation the
// moment it is declared.
func opCommands() []Command {
	var out []Command
	for _, g := range opGroups() {
		c := Command{Name: g.Name, Aliases: g.Aliases, Group: "operations"}
		var usage, detail []string
		if g.Bare != nil {
			c.Summary = lowerFirst(g.Bare.Summary)
			usage = append(usage, OpUsage(*g.Bare))
			detail = append(detail, strings.TrimSpace(g.Bare.Description+" "+g.Bare.Method+" "+g.Bare.Path+"."))
		}
		for _, v := range g.Verbs {
			usage = append(usage, v.Word+" "+OpUsage(v.Op))
			detail = append(detail, fmt.Sprintf("%s: %s. %s %s.", v.Word, v.Op.Summary, v.Op.Method, v.Op.Path))
		}
		if c.Summary == "" {
			// The family's root resource describes it best -- /v1/tasks
			// rather than /v1/tasks/{id}/cancel -- and a read of it better
			// than a write, since that is the answer to "what are these".
			lead := g.Verbs[0].Op
			for _, v := range g.Verbs[1:] {
				if len(v.Op.Path) < len(lead.Path) ||
					(len(v.Op.Path) == len(lead.Path) && v.Op.Method == "GET") {
					lead = v.Op
				}
			}
			c.Summary = lowerFirst(lead.Summary) + " (" + strings.Join(g.verbWords(), ", ") + ")"
		}
		c.Usage = strings.Join(usage, " | ")
		c.Detail = strings.Join(detail, " ")
		out = append(out, c)
	}
	return out
}

func lowerFirst(s string) string {
	if s == "" {
		return s
	}
	return strings.ToLower(s[:1]) + s[1:]
}

// handCommands are the commands with an implementation of their own.
func handCommands() []Command {
	return []Command{
		{
			Name: "run", Group: "running",
			Local:   "Resolves a script name against the caller's search path, which only the caller has; the source itself runs anywhere through `exec`.",
			Usage:   "[flags] <script|file> [args...]",
			Summary: "run a named script or a file",
			Detail: "Resolves a bare name along the script search path, or takes a " +
				"path directly. The script is wrapped in a launcher that installs " +
				"the tool bindings, captures the console and runs the configured " +
				"phases; --no-launcher skips all of that. --runtime takes deno, bun, " +
				"node, a script.runtimes name or a path; --permissions composes " +
				"profiles in order (read,strict) or passes raw:<flags>; see " +
				"docs/runtimes.md. --preset applies named flag bundles from the " +
				"config's presets, below anything given explicitly.",
			Examples: []string{
				"mcpx run report",
				"mcpx run --runtime node --permissions readnet report",
				"mcpx run ./one-off.ts --format json",
				"mcpx run --no-launcher bare.ts",
			},
		},
		{
			Name: "exec", Group: "running",
			Usage:   "[flags] <source...>",
			Summary: "run a snippet given on the command line",
			Detail: "The snippet is generated into a module, so a --prefix shares its " +
				"scope and can declare bindings the snippet uses. That is the only " +
				"difference from run, which imports a file and therefore cannot.",
			Examples: []string{
				`mcpx exec 'const r = await tools.fs.read({path:"/etc/hosts"}); emit(r)'`,
				`mcpx exec --format json 'log.info("hello", {a:1})'`,
			},
		},
		{
			Name: "scripts", Group: "running",
			Local:   "Lists the caller's script search path.",
			Summary: "list every script on the search path",
			Detail: "Shows the name, where it was found, and its first comment line. " +
				"A script shadowed by a nearer one of the same name is listed too, " +
				"marked, because otherwise the shadowing is invisible.",
		},
		{
			Name: "skills", Group: "running",
			Local:   "Manages embedded agent skills.",
			Usage:   "[list|install] [--agent <name>] [--to <dir>]",
			Summary: "list or install embedded mcpx agent skills",
			Detail:  "Lists available agent skills embedded with mcpx or installs them into the target agent configuration.",
		},
		{
			Name: "recipes", Group: "running",
			Usage:   "[list|show|match|save|run] [<name>] [key=value...]",
			Summary: "saved scripts that declare their own holes",
			Detail: "A recipe is a script on the search path with a header declaring " +
				"its parameters: `// @param repo:string which repository`. " +
				"References to @repo in the body are replaced by the value, encoded " +
				"as JSON, so a recipe cannot be an injection site. Values not " +
				"supplied and without a default are asked for as one form, with a " +
				"deadline. Matching free text to a recipe is a deterministic score " +
				"over the name, the description, the parameter names and the tools " +
				"it calls -- no model, no cost, same answer every time.",
			Examples: []string{
				"mcpx recipes",
				"mcpx recipes run close-stale repo=me/thing days=14",
				"mcpx recipes match 'close old issues'",
			},
		},
		{
			Name: "prompt", Group: "running",
			Usage:   `[--run] [--set key=value] "<what you want done>"`,
			Summary: "a request in words, a script back",
			Detail: "Tries the recipes first, deterministically and for nothing. Only " +
				"when none matches does it ask for a script to be written, and " +
				"mcpx has no model to ask: the request goes out as MCP sampling " +
				"through the same broker that carries every other question, so " +
				"whatever drives mcpx answers it. It is given only the slice of " +
				"the catalog the search ranked for this request. Without an " +
				"answerer, it prints the ranked recipes and says plainly that no " +
				"model is available. The script is returned rather than run unless " +
				"--run is given, because generated code runs with your credentials. " +
				"The daemon's autonomy.max bounds --run: above it the request is " +
				"lowered, and mcpx says \"requested run, clamped to propose by " +
				"autonomy.max\" on stderr.",
			Examples: []string{
				`mcpx prompt "take a screenshot of the checkout page"`,
				`mcpx prompt --run "list my open issues"`,
			},
		},
		{
			Name: "diagnose", Group: "inspection",
			Usage:   "<script|file|-|'<source>'>",
			Summary: "explain what is wrong with a script, without running it",
			Detail: "Compares every tool call in the source against the schemas the " +
				"servers publish now, and against what those schemas used to be. " +
				"The answer names the tool, the argument at fault, what changed " +
				"and when, the line as written, and the minimum that works. No " +
				"model is involved: these are facts mcpx already holds, and an " +
				"error being specific is worth more than an error being reworded.",
			Examples: []string{
				"mcpx diagnose report",
				"mcpx diagnose - < ./draft.ts",
			},
		},
		{
			Name: "ls", Aliases: []string{"list", "namespaces"}, Group: "discovery",
			Summary: "list configured servers and their namespaces",
		},
		{
			Name: "catalog", Group: "discovery",
			Usage:   "[--budget N] [--bias words]",
			Summary: "list tools within a token budget",
			Detail: "Round-robins across servers so a large server cannot crowd out a " +
				"small one, and lists every namespace even when the budget runs " +
				"out mid-way, because knowing a server exists is worth more than " +
				"knowing three more of another server's tools. " + codegen.CanonicalSentence,
		},
		{
			Name: "types", Group: "discovery",
			Usage:   "<namespace>[.<tool>]",
			Summary: "print the TypeScript signature of a namespace or tool",
			Detail: "Prints each tool's signature as a script declares it, with the form " +
				"a script calls it in and its native name. " + codegen.CanonicalSentence,
		},
		{
			Name: "search", Group: "discovery",
			Usage:   "[--semantic] <words>",
			Summary: "find tools by name and description (keyword or semantic)",
			Detail: "Ranks tools by their names and descriptions, and shows each one's call " +
				"form and native name. " + codegen.CanonicalSentence,
		},
		{
			Name: "call", Group: "discovery",
			Usage:   "<namespace>.<tool> [json]",
			Summary: "call one tool directly, without writing a script",
		},
		{
			Name: "batch", Group: "discovery",
			Usage:   "[-c '<json>' | --file <path> | <file.json>]",
			Summary: "execute multiple tool calls in a single turn",
		},
		{
			Name: "client", Group: "discovery",
			Summary: "print the generated TypeScript client",
		},
		{
			Name: "status", Group: "daemon",
			Summary: "show the daemon, its servers and their instances",
			Detail: "Status never starts a daemon. Unlike the commands that use " +
				"one, it only reports: with no daemon running it prints " +
				"\"daemon: not running\" (or {\"running\": false} as JSON) and exits. " +
				"That is a decision, not an oversight (#1866) — a status check " +
				"must be safe to poll. Start a daemon with a command that " +
				"needs one, or `mcpx serve`.",
		},
		{
			Name: "cache", Group: "daemon",
			Local:   "Reads and prunes the cache directory on this machine; no daemon is involved.",
			Usage:   "[prune | remove <kind> <key>]",
			Summary: "list, prune or remove entries in the shared cache",
			Detail: "The one cache mechanism (#1908) keeps every kind of cached " +
				"state under the cache root as <kind>/<key>. With no arguments " +
				"this lists each entry with its size and whether a running " +
				"process leases it; prune runs eviction against the configured " +
				"byte and age bounds (cache.maxBytes, cache.maxAge); remove " +
				"deletes one entry and refuses while it is leased. Like status, " +
				"this never starts a daemon.",
		},
		{
			Name: "daemons", Group: "daemon",
			Local: "Reads every daemon's info file on this machine; one daemon cannot see the others. " +
				"Daemons with their own state directory mirror their record into the default one, " +
				"and records whose process is gone are pruned.",
			Summary: "list every mcpx daemon on this machine",
		},
		{
			Name: "refresh", Group: "daemon",
			Summary: "re-read tool schemas from every server",
		},
		{
			Name: "reload", Group: "daemon",
			Summary: "re-read configuration and reload daemon without restarting unchanged servers",
		},
		{
			Name: "upgrade", Group: "daemon",
			Local:   "Replaces the running daemon with another binary, a decision for whoever runs the CLI rather than a tool a model can call.",
			Summary: "hand the running daemon over to this binary",
			Detail: "Run from the new build. The running daemon starts this binary as its " +
				"own child with --takeover, so the successor inherits the service's notify " +
				"socket and stays in the unit's cgroup. The old daemon hands its listeners " +
				"and stdio children across and exits once the successor has committed. " +
				"With no daemon running this exits non-zero and changes nothing, so a " +
				"start is the fallback. A daemon already running this binary answers " +
				"\"already current\".",
		},
		{
			Name: "restart", Group: "daemon",
			Usage: "[--lazy] [--daemon] [server]", Summary: "restart servers, or the daemon itself",
			Detail: "Stops every running instance and starts a replacement under the " +
				"same scope key, waiting until it has initialized, so a server with a " +
				"slow start comes back warm and a broken configuration fails now, " +
				"with the server's stderr, and a non-zero exit. With nothing running " +
				"a global-scope server starts one instance; a scoped server " +
				"(session, pid, cwd, ...) with nothing running has no caller to start " +
				"one for and starts nothing. A pid-scoped instance whose owner has " +
				"exited, and a per-call instance, are reported and not replaced. " +
				"A call already running on an instance has limits.execDrainTimeout to " +
				"finish before the instance is closed and a call still running fails. " +
				"--lazy does not wait: the next call starts a fresh instance at once, and " +
				"a call already running finishes on the old one, which is closed after it " +
				"(or after limits.execDrainTimeout). " +
				"--daemon restarts the mcpx daemon process itself.",
		},
		{
			Name: "stop", Group: "daemon",
			Usage: "[--all]", Summary: "stop the daemon for this configuration, or all of them",
		},
		{
			Name: "supervise", Group: "daemon",
			Local:   "Runs in its own process as the re-exec target of the supervised transport; it serves no API.",
			Usage:   "--socket <path> -- <command> [args...]",
			Summary: "run one stdio server child under a supervisor (internal)",
			Detail: "Phase 1 of the stdio supervisor design (#1384, #1385). The " +
				"supervisor owns the child's pipes for the child's whole life and " +
				"serves one attached daemon at a time over a unix socket, so the " +
				"child survives a daemon restart. Spawned detached by the " +
				"supervised transport when a server sets mcpx.supervised; not " +
				"meant to be run by hand.",
		},
		{
			Name: "daemon", Group: "daemon",
			Local:   "Starts a daemon, which a daemon's own API cannot do.",
			Usage:   "[--detached]",
			Summary: "run the daemon in the foreground",
			Detail: "Normally the daemon is started on demand. Running it in the " +
				"foreground is for watching what it does, or for supervising it " +
				"with something else.",
		},
		{
			Name: "auth", Group: "daemon",
			Local:   "Manages keys in the local daemon state directory; no HTTP endpoint provisions, lists, or revokes credentials.",
			Usage:   "key <create|list|revoke> [flags]",
			Summary: "create, list, and revoke local daemon keys",
			Detail: "`mcpx auth key create` requires --user and --label; --ceiling " +
				"defaults to discovery. The raw `mcpx_key_...` bearer is printed only " +
				"at creation. `list` shows public metadata only, never the bearer or " +
				"its hash. A lost key cannot be recovered: create a replacement, update " +
				"its caller, then revoke the old key by ID. Revocation is permanent and " +
				"takes effect on the next request.",
			Examples: []string{
				"mcpx auth key create --user owner --label laptop-cli --ceiling full",
				"mcpx auth key list",
				"mcpx auth key revoke 0123456789ab",
			},
		},
		{
			Name: "config", Group: "configuration",
			Local:   "Reads the configuration files on the caller's search path; `settings` is the running daemon's view.",
			Usage:   "[--path|--sources|--defaults|--schema]",
			Summary: "show the resolved configuration and where it came from",
			Detail: "--sources lists every file that contributed and which server each " +
				"one defined. --defaults prints the built-in layer underneath " +
				"everything. --schema prints every setting with its flag and its " +
				"environment variable; --plumbing adds the internal ones.",
			Examples: []string{
				"mcpx config --sources",
				"mcpx config --schema --plumbing",
			},
		},
		{
			Name: "settings", Group: "configuration",
			Usage:   "list|get|set|unset [<path>] [<value>] [--persist runtime|project|user]",
			Summary: "read and change any setting, from anywhere",
			Detail: "`mcpx config --schema` prints what exists; this prints what is " +
				"in force and where each value came from, which is the question " +
				"people actually have. set applies to the running daemon at once " +
				"when the setting allows it, and --persist writes the project or " +
				"user configuration file. Each setting names the process that reads " +
				"it -- daemon, client, one call, or the plugin -- so a value that " +
				"cannot take effect says so instead of being silently ignored.",
			Examples: []string{
				"mcpx settings list --changed",
				"mcpx settings get pool.idleTimeout",
				"mcpx settings set logging.level debug",
				"mcpx settings set pool.max 8 --persist project",
			},
		},
		{
			Name: "servers", Group: "configuration",
			Usage:   "list|show|add|remove [<name>] [-- <command> ...]",
			Summary: "add or remove an MCP server without restarting anything",
			Detail: "The entry is written to a configuration file and the daemon " +
				"reloads, so a server added here is callable immediately and is " +
				"still there tomorrow. Servers whose definition did not change keep " +
				"their running process, so adding one does not restart the rest. " +
				"show prints one entry with the secrets it requires and whether it " +
				"can run now. `mcpx registry add` is the same operation for a server " +
				"a public registry already describes.",
			Examples: []string{
				"mcpx servers list",
				"mcpx servers show fs",
				"mcpx servers add fs -- npx -y @modelcontextprotocol/server-filesystem /tmp",
				"mcpx servers add remote --url https://example.com/mcp --header AUTHORIZATION",
				"mcpx servers remove fs",
			},
		},
		{
			Name: "secrets", Group: "configuration",
			Usage:   "list|set|unset|requests|request|decline [<NAME>|<id>]",
			Summary: "give servers the secrets they need, in memory only",
			Detail: "A server whose required secret has no value does not start, and a " +
				"script that reaches it is refused before anything runs. set reads " +
				"the value from standard input, never from the command line, and " +
				"keeps it in the running daemon only: it is not written to disk, " +
				"logged or shown again. A server waiting for that name can run at " +
				"once, without a restart. On a terminal the value is typed without " +
				"echo. requests lists what is waiting for an answer; OpenChamber " +
				"can show the same requests as password prompts. The environment is " +
				"never changed by any of these: unset drops only the value given here.",
			Examples: []string{
				"printf '%s' \"$GITHUB_TOKEN\" | mcpx secrets set GITHUB_TOKEN",
				"mcpx secrets list",
				"mcpx secrets requests",
				"mcpx secrets unset GITHUB_TOKEN",
			},
		},
		{
			Name: "init", Group: "configuration",
			Local:   "Writes a file into the current directory.",
			Summary: "write a starter configuration file",
		},
		{
			Name: "install", Group: "configuration",
			Local:   "Edits the current project's host configuration for the named harness.",
			Usage:   "opencode|claude",
			Summary: "add mcpx as a local MCP server for OpenCode or Claude Code",
			Detail: "Run this from the project root with exactly one harness " +
				"argument. For `opencode` it updates the effective project config: " +
				"an existing `.opencode/opencode.jsonc` or `.opencode/opencode.json` " +
				"first, then a root `opencode.jsonc` or `opencode.json`; if none " +
				"exists it creates root `opencode.jsonc`. It adds `mcp.servers.mcpx` " +
				"so OpenCode starts `mcpx serve` over stdio. The edit preserves " +
				"JSONC comments, is a no-op when the same entry is already present, " +
				"and refuses to replace a different entry. The first mcpx definition " +
				"in that precedence order governs, including inherited entries: " +
				"identical entries leave every file unchanged, while conflicting " +
				"entries are refused. For `claude` it updates the project `.mcp.json` " +
				"(created if absent), adding `mcpServers.mcpx` so Claude Code starts " +
				"`mcpx serve --transport stdio`. `.mcp.json` is strict JSON: an " +
				"identical entry is a byte-for-byte no-op, a different entry is " +
				"refused, and a changed file is rewritten in canonical two-space " +
				"form with unrelated content preserved. Both paths install the MCP " +
				"tool surface only; neither installs plugins or configures session " +
				"identity.",
			Examples: []string{"mcpx install opencode", "mcpx install claude"},
		},
		{
			Name: "uninstall", Group: "configuration",
			Local:   "Edits the current project's host configuration.",
			Usage:   "opencode|claude",
			Summary: "remove mcpx's recognized local MCP server from a project",
			Detail: "Run this from the project root. For `opencode` it selects the first " +
				"mcpx definition using install's project config precedence: " +
				".opencode JSONC, .opencode JSON, root JSONC, then root JSON. " +
				"Only the exact local server definition written by install is removed; " +
				"customized entries are refused and absent entries are a no-op. " +
				"JSONC comments, unrelated settings, permissions and empty parent " +
				"objects are preserved. Only one file is edited: lower-precedence " +
				"definitions can become effective afterward and are left untouched. " +
				"For `claude` it removes only the exact `mcpServers.mcpx` entry " +
				"written by `mcpx install claude` from the project `.mcp.json` " +
				"(strict JSON, no HuJSON): a customized entry is refused, an " +
				"absent entry or file is a no-op that creates nothing, and " +
				"unrelated servers, other top-level keys, the emptied " +
				"`mcpServers` object and the file itself are preserved. " +
				"No binaries, plugins, sessions or config files are deleted.",
			Examples: []string{"mcpx uninstall opencode", "mcpx uninstall claude"},
		},
		{
			Name: "schema", Group: "discovery",
			Local:   "Reshapes what `tools` and `types` return into JSON Schema, OpenAPI or MCP form; the data is those operations', the conversion is local.",
			Usage:   "[--format json-schema|openapi|typescript|mcp] [--ns ...]",
			Summary: "publish tool types in whichever form a consumer reads",
			Detail: "The same information, reshaped. TypeScript is what a script " +
				"imports, JSON Schema is what a validator reads, OpenAPI is what a " +
				"client generator reads, and the MCP form is what an MCP host " +
				"reads. A caller should not have to convert one into another.",
			Examples: []string{
				"mcpx schema --format openapi -o mcpx-openapi.json",
				"mcpx schema --format json-schema --ns fff",
			},
		},
		{
			Name: "elicit", Group: "inspection",
			Usage:   "[list|show|answer|decline|cancel|watch|result] [<id>] [<json>|key=value...]",
			Summary: "answer a question a server asked",
			Detail: "A server may stop mid-call and ask something -- which repository, " +
				"are you sure, log in here. mcpx stores the question with a " +
				"deadline rather than blocking on it, so whoever answers need not " +
				"be whoever asked: a call from CI can be answered from a laptop " +
				"twenty minutes later. `mcpx call`, `exec` and `run` stop at a " +
				"question with exit status 75 (EX_TEMPFAIL), printing what is " +
				"asked, the `mcpx elicit answer` command, and the task id whose " +
				"result `mcpx task result` collects once it is answered.",
			Examples: []string{
				"mcpx elicit list",
				"mcpx elicit answer elc-9f2c1a84 repo=me/thing",
				"mcpx elicit decline elc-9f2c1a84",
			},
		},
		{
			Name: "doctor", Group: "inspection",
			Local: "Checks this machine: binaries on PATH, permissions, configuration files.",
			Usage: "[-v]", Summary: "diagnose the installation",
			Detail: "Checks the runtime, git, the configuration chain, whether every " +
				"server's command is actually installed, the directories, the " +
				"daemon, the log index and the optional integrations. Each check " +
				"says what to do about it, because one that only reports a problem " +
				"leaves the reader where they started.",
		},
		{
			Name: "hook", Group: "inspection",
			Local: "Reads the resolved `hooks` setting from the configuration chain on this machine.",
			Usage: "ls", Summary: "list the config-declared hooks in force",
			Detail: "Hooks are declared in the `hooks` setting (docs/decisions/0001): " +
				"a JSON array of {name, on, run | module, when, timeoutMs, failure}. " +
				"Every hook is an observer over the daemon's event bus -- it runs " +
				"after the fact, under a hard timeout, and cannot change what it " +
				"watched. `ls` shows each hook, its filter, its executor and " +
				"whether that executor can actually run on this machine. The table " +
				"is configuration, not runtime state: there is no subcommand that " +
				"changes it on a running daemon.",
		},
		{
			Name: "prompts", Group: "discovery",
			Usage: "[<ns>.<name> key=value...]", Summary: "list or render a server's prompts",
			Detail: "Prompts are the half of MCP that is not tools: a server saying " +
				"\"here is the wording that works for this\". A server publishing a " +
				"good one has encoded expertise that would otherwise be " +
				"rediscovered by whoever writes the request.",
		},
		{
			Name: "resources", Group: "discovery",
			Usage: "[<ns>/<uri>]", Summary: "list or read a server's resources",
		},
		{
			Name: "tui", Group: "inspection",
			Local:   "An interactive interface over the reads above; it consumes the API rather than extending it.",
			Summary: "full-screen browser for namespaces, tools and the log",
			Detail: "Three panes -- namespaces, their tools, one signature -- so " +
				"comparing two tools is a keystroke rather than two commands and " +
				"a scrollback hunt. Also what bare `mcpx` opens when there is a " +
				"terminal to draw on. Use explore instead when you want the " +
				"result in scrollback, or the plain commands for scripting.",
			Examples: []string{"mcpx", "mcpx tui", "mcpx --tui"},
		},
		{
			Name: "explore", Group: "inspection",
			Local:   "An interactive interface over the reads above; it consumes the API rather than extending it.",
			Summary: "browse namespaces, tools and the log interactively",
			Detail: "Everything it shows is available from other commands; it exists " +
				"because discovery is a loop, and running four commands with " +
				"different flags to go round it once is enough friction that " +
				"people guess instead. Every screen prints the command that " +
				"produced it, so it teaches its own scriptable form.",
		},
		{
			Name: "dashboard", Group: "inspection",
			Usage:   "[--open]",
			Summary: "open or show the live web dashboard",
			Detail: "Serves an interactive web dashboard for monitoring server pools, " +
				"live instances, tool semantic search, and token economics telemetry.",
		},
		{
			Name: "proxy", Group: "running",
			Usage:   "[--port <port>] [--upstream <url>]",
			Summary: "run or print the OpenAI-compatible LLM reverse proxy",
			Detail: "Exposes a transparent OpenAI-compatible /v1/chat/completions endpoint " +
				"that extracts user prompts, semantically discovers tools from upstream MCP " +
				"servers, and injects them dynamically while recording token savings.",
		},
		{
			Name: "embeddings", Group: "running",
			Usage:   "test <text> | export [--output <path>] | import <file.json>",
			Summary: "test, export, or import vector embeddings",
			Detail: "Interacts with the daemon vector embeddings engine and index. " +
				"Exports or imports pre-computed vector JSON representations across environments, " +
				"or tests embedding representations across local, WASM, or remote backends.",
		},
		{
			Name: "feedback", Group: "running",
			Usage:   "<trace-id> [--score <0.0-1.0>] [--notes <text>] [--scores <json>]",
			Summary: "submit feedback on past tool executions or model completions",
			Detail: "Attaches quality scores and reasoning to a specific interaction trace ID, " +
				"dynamically tuning future semantic routing and tool recommendation rankings.",
		},
		{
			Name: "interactions", Group: "inspection",
			Usage:   "[--q <query>] [--source <source>] [--feedback yes|no] [--show <trace-id>]",
			Summary: "search, filter, and inspect interaction history and feedback",
			Detail: "Searches past inputs, model outputs, tools used, and recorded feedback scores. " +
				"Enables discovering unrated queries or inspecting full input/output logs.",
		},
		{
			Name: "want", Group: "inspection",
			Local: "Local-only: appends to wantlog.jsonl under the state directory, " +
				"which is never transmitted; there is no /v1 operation for it.",
			Usage:   "request <text...> | list [--kind <request|search-miss>] [--limit <n>]",
			Summary: "record a capability request, or list grouped local wants",
			Detail: "Records what mcpx was asked for and could not find: an explicit " +
				"capability request, or a registry search that returned nothing " +
				"(recorded automatically, with no flags). The grouped list shows " +
				"the count with first- and last-seen per normalised query.",
			Examples: []string{
				"mcpx want request calendar mcp",
				"mcpx want list",
				"mcpx want list --kind search-miss",
			},
		},
		{
			Name: "log", Aliases: []string{"logs"}, Group: "inspection",
			Usage:   "[--since d] [--chain id] [--follow] | sql '<query>' | record '<json>'",
			Summary: "query the structured log, or add to it",
			Detail: "--chain walks a record back through its parents, which is how a " +
				"tool call is traced to the daemon that started the server that " +
				"served it. `log sql` runs read-only SQL for anything the flags " +
				"do not cover. `log record` appends, so mcpx's log can hold what " +
				"the harness knows and one `mcpx stats` covers both.",
			Examples: []string{
				"mcpx log --since 1h --level warn",
				"mcpx log --chain cal-d13e4c64102e9113",
				`mcpx log record '{"event":"deploy","version":"1.2.0"}'`,
			},
		},
		{
			Name: "stats", Group: "inspection",
			Usage:   "[calls|servers|errors|sessions|volume|slowest]",
			Summary: "aggregate the log into numbers",
		},
		{
			Name: "help", Group: "configuration",
			Local: "Text about the binary, produced by the binary.",
			Usage: "[command|agents]", Summary: "show this help, or help for one command",
			Detail: "`mcpx help agents` is a topic rather than a command: it prints " +
				"the agent documentation (AGENTS.md) embedded in the binary, " +
				"verbatim, so an agent with the binary but no repository or " +
				"network still gets documentation matching its version.",
			Examples: []string{
				"mcpx help agents",
			},
		},
		{
			Name: "man", Group: "configuration",
			Local:   "Text about the binary, produced by the binary.",
			Usage:   "[--install dir]",
			Summary: "print the manual page, or install it",
			Detail: "Generated from the command table and the setting registry the " +
				"program runs on, so it cannot describe a flag that does not exist.",
		},
		{
			Name: "completion", Group: "configuration",
			Local:   "Text about the binary, produced by the binary.",
			Usage:   "bash|zsh|fish",
			Summary: "print a shell completion script",
			Examples: []string{
				"source <(mcpx completion bash)",
				"mcpx completion fish > ~/.config/fish/completions/mcpx.fish",
			},
		},
		{
			Name: "serve", Group: "daemon",
			Local:   "It is the MCP surface: a stdio shim over the daemon, which serves the same tools at `/mcp` itself.",
			Usage:   "[--mode code-mode|reactive|full] [--tools]",
			Summary: "speak MCP over stdio, for a host that spawns its servers",
			Detail: "A thin shim over the daemon: every tool it lists is answered by " +
				"the daemon, which is started if it is not running. HTTP is served " +
				"by the daemon itself at /mcp; this command exists because an MCP " +
				"host starts servers by spawning a process. --tools prints the " +
				"tool list and exits.",
			Examples: []string{
				`{"mcpServers":{"mcpx":{"command":"mcpx","args":["serve"]}}}`,
				"mcpx serve --tools",
			},
		},
		{
			Name: "stdio-proxy", Group: "daemon",
			Local:   "It is a byte pipe: it dials the daemon's unix socket on this host and copies stdin/stdout to it, which no /v1 operation can express.",
			Usage:   "[--sock <path>]",
			Summary: "serve the daemon's API on stdin/stdout, for an ssh tunnel",
			Detail: "The remote half of an ssh:// daemon endpoint: `ssh host mcpx " +
				"stdio-proxy` turns that ssh session's pipes into an HTTP connection " +
				"to the daemon on the host. The socket is resolved here, by this " +
				"process, from mcpx's own paths and configuration file, so the client " +
				"needs no knowledge of the remote filesystem; --sock names a socket " +
				"explicitly, for a host running more than one daemon. Public rather " +
				"than hidden because the ssh command line a client runs names it. " +
				"See docs/protocol.md for the MCP-over-ssh form.",
			Examples: []string{
				"ssh buildbox mcpx stdio-proxy",
				"ssh buildbox mcpx stdio-proxy --sock /run/user/1000/mcpx/daemon.sock",
			},
		},
		{
			Name: "openapi", Group: "discovery",
			Usage:   "[-o file]",
			Summary: "print an OpenAPI document for mcpx",
		},
		{
			Name: "adapter", Group: "configuration",
			Usage:   "[list|check|call|tools|serve|import|add|remove] [<name>.<tool> '<json>' | <name> [file...] | --bare <binary>]",
			Summary: "command-line programs declared as MCP tools",
			Detail: "An adapter file, named by paths.adapters, declares a program and " +
				"the tools it offers. list shows them, check says whether each " +
				"program is installed, call runs one tool, and tools prints the " +
				"tool definitions an MCP host would see. import generates a " +
				"declaration for a program deterministically -- from its shell " +
				"completions, man page or --help, in that order -- and records " +
				"provenance (source, source fingerprint, binary version) that " +
				"check compares against the live binary, reporting version " +
				"drift. import --completion takes a completion script as " +
				"input, for programs with no generator or not installed here. " +
				"import --bare writes a " +
				"passthrough declaration for a program with no declared subcommands, " +
				"with a loud warning about what passthrough costs. Every adapter is " +
				"also a namespace: the daemon runs it as `mcpx adapter serve <name>`, " +
				"so it is in mcpx ls, types, search, catalog and the generated " +
				"client, and a script calls it as <name>.<tool>({...}). add and " +
				"remove go through the daemon (/v1/adapters): the declaration " +
				"is written to a configured file and reloaded, so the change " +
				"is live at once and survives a restart.",
			Examples: []string{
				"mcpx adapter check",
				`mcpx adapter call jq.run '{"filter":"."}'`,
				`mcpx adapter import --bare git --description "version control"`,
				"mcpx adapter import git",
				"mcpx adapter import --completion /usr/share/fish/vendor_completions.d/git.fish",
				"mcpx adapter add demo --tool status -- git",
			},
		},
		{
			Name: "plugin", Group: "configuration",
			Local:   "Plugin discovery is local: the CLI and daemon read paths.plugins and PATH on this machine, and the daemon serves each plugin as a server of its own.",
			Usage:   "[list]",
			Summary: "plugins discovered under paths.plugins -- each one an MCP server",
			Detail: "A plugin is an MCP server (#1870). list shows what discovery found: " +
				"a directory under paths.plugins holding mcpx-plugin.json, a bare " +
				"executable in one of those directories, or an mcpx-plugin-<name> " +
				"executable on PATH. The daemon adds every discovered plugin as a " +
				"server of its own, so it is pooled and appears in mcpx ls, types, " +
				"search, catalog and the generated client like any configured server.",
			Examples: []string{
				"mcpx plugin list",
			},
		},
		{
			Name: "registry", Group: "configuration",
			Usage:   "[search|show|add] <query|name> [--limit N] [--write]",
			Summary: "find servers in a public registry and add them",
			Examples: []string{
				"mcpx registry search github",
				"mcpx registry add io.github.example/server --write",
			},
		},
		{
			Name: "api", Group: "configuration",
			Usage:   "[list|tools|call|add|remove] [--spec <path-or-url>] [<tool> '<json>' | <name>]",
			Summary: "HTTP services described by OpenAPI, as tools",
			Detail: "Declarations named by paths.apis, or one given with --spec, are " +
				"turned into a tool per operation: read-only methods by default, " +
				"every method with --methods all. add and remove go through the " +
				"daemon (/v1/apis): the declaration is written to a configured " +
				"file and reloaded, so the change is live at once and survives " +
				"a restart.",
			Examples: []string{
				"mcpx api tools --spec https://example.com/openapi.json",
				"mcpx api add petstore --spec ./petstore.json",
			},
		},
	}
}

// manDateFallback is stamped into the man page when SOURCE_DATE_EPOCH is
// unset. A wall-clock date would make two builds of the same source differ,
// so the page carries a fixed date instead; bump it with a release.
const manDateFallback = "2026-10-30"

// manDate is the date in the man page header. SOURCE_DATE_EPOCH
// (https://reproducible-builds.org/specs/source-date-epoch/) wins when it is
// set and parseable, which is how a pinned Nix build reproduces the page byte
// for byte; otherwise the fixed fallback is used, never the clock.
func manDate() string {
	if raw := os.Getenv("SOURCE_DATE_EPOCH"); raw != "" {
		if secs, err := strconv.ParseInt(raw, 10, 64); err == nil {
			return time.Unix(secs, 0).UTC().Format("2006-01-02")
		}
	}
	return manDateFallback
}

// ManPage renders a roff man page.
//
// Generated from the same command table and setting registry the program
// uses, so it cannot describe a flag that does not exist or miss one that
// does. A hand-written man page is wrong within two releases; this one is
// wrong only if the code is.
func ManPage(version string) string {
	var b strings.Builder
	date := manDate()

	fmt.Fprintf(&b, ".TH MCPX 1 %q %q \"mcpx manual\"\n", date, "mcpx "+version)
	b.WriteString(".SH NAME\nmcpx \\- expose MCP servers to the shell\n")

	b.WriteString(".SH SYNOPSIS\n.B mcpx\n[\\fIglobal-flags\\fR]\n\\fIcommand\\fR\n[\\fIargs\\fR]\n.br\n")
	b.WriteString(".B mcpx\n\\fIscript.ts\\fR\n[\\fIargs\\fR]\n.br\n")
	b.WriteString(".B mcpx\n\\fB'\\fIsource\\fB'\\fR\n")

	b.WriteString(".SH DESCRIPTION\n")
	b.WriteString("mcpx runs MCP servers as a pool behind a daemon and generates a\n" +
		"TypeScript client for them, so a script can call a tool as an ordinary\n" +
		"function. The point is that tool schemas never enter a model's context:\n" +
		"an agent writes a script against the generated types and reads back only\n" +
		"what the script chose to emit.\n.PP\n")
	b.WriteString("A first argument that is a file, or that obviously contains source,\n" +
		"is run without needing \\fBrun\\fR or \\fBexec\\fR.\n")

	for _, g := range commandGroups {
		fmt.Fprintf(&b, ".SH %s\n", strings.ToUpper(commandGroupTitles[g]))
		for _, c := range Commands() {
			if c.Group != g {
				continue
			}
			usage := c.Usage
			if usage != "" {
				usage = " " + usage
			}
			fmt.Fprintf(&b, ".TP\n.B mcpx %s%s\n%s\n", c.Name, roffEscape(usage), roffEscape(c.Summary))
			if len(c.Aliases) > 0 {
				fmt.Fprintf(&b, ".br\nAlso: %s\n", strings.Join(c.Aliases, ", "))
			}
			if c.Detail != "" {
				fmt.Fprintf(&b, ".RS\n.PP\n%s\n.RE\n", roffEscape(c.Detail))
			}
			for _, ex := range c.Examples {
				fmt.Fprintf(&b, ".RS\n.PP\n.EX\n%s\n.EE\n.RE\n", roffEscape(ex))
			}
			for _, g := range handFlagGroups(c.Name) {
				var parts []string
				for _, f := range g.Flags {
					parts = append(parts, "--"+roffEscape(f.Name)+" "+roffEscape(f.Usage))
				}
				if len(parts) > 0 {
					fmt.Fprintf(&b, ".RS\n.PP\nFlags (%s): %s\n.RE\n",
						roffEscape(g.Scope), strings.Join(parts, "; "))
				}
			}
		}
	}

	sch, err := settings.New(settings.Registry())
	if err == nil {
		b.WriteString(".SH SETTINGS\n")
		b.WriteString("Every setting below is readable from a configuration file at its\n" +
			"dotted path, from the environment variable shown, and from the flag\n" +
			"shown. Precedence runs defaults, then configuration files with the\n" +
			"nearest winning, then the environment, then presets, then the command\n" +
			"line; a runtime change made with `mcpx settings set` on the running\n" +
			"daemon is above all of them. The pool settings are the defaults every\n" +
			"server inherits, so a server's own mcpx block still wins over them.\n")
		section := ""
		for _, set := range sch.All() {
			if set.Plumbing {
				continue
			}
			if head := strings.SplitN(set.Path, ".", 2)[0]; head != section {
				section = head
				fmt.Fprintf(&b, ".SS %s\n", strings.ToUpper(section))
			}
			fmt.Fprintf(&b, ".TP\n.B %s\n%s\n", roffEscape(set.Path), roffEscape(set.Short))
			fmt.Fprintf(&b, ".br\n\\fB--%s\\fR, \\fB%s\\fR, default \\fB%s\\fR\n",
				roffEscape(set.FlagName()), roffEscape(set.EnvName()),
				roffEscape(defaultOrEmpty(set.Default)))
			if len(set.Enum) > 0 {
				fmt.Fprintf(&b, ".br\nOne of: %s\n", roffEscape(set.EnumWords()))
			}
			if set.Long != "" {
				fmt.Fprintf(&b, ".RS\n.PP\n%s\n.RE\n", roffEscape(set.Long))
			}
		}

		b.WriteString(".SH PLUMBING\n")
		b.WriteString("These control internals. They work, and they are listed so that\n" +
			"nobody has to patch the binary to get past a decision that was never\n" +
			"meant to be final, but there is no ordinary reason to change one.\n")
		for _, set := range sch.All() {
			if !set.Plumbing {
				continue
			}
			fmt.Fprintf(&b, ".TP\n.B %s\n%s\n.br\n\\fB--%s\\fR, \\fB%s\\fR, default \\fB%s\\fR\n",
				roffEscape(set.Path), roffEscape(set.Short),
				roffEscape(set.FlagName()), roffEscape(set.EnvName()),
				roffEscape(defaultOrEmpty(set.Default)))
		}
	}

	b.WriteString(".SH LAUNCHER\n")
	b.WriteString("A script runs inside a generated launcher. \\fB--launcher\\fR replaces\n" +
		"it with source or a file, and \\fB--no-launcher\\fR removes it entirely.\n" +
		"A replacement may use these placeholders:\n")
	for _, p := range []struct{ name, what string }{
		{"@header", "the client import, and the script and result objects"},
		{"@globals", "install log, emit, tools and the namespaces"},
		{"@console", "patch the console, subject to script.captureConsole"},
		{"@import", "the dynamic import alone"},
		{"@entry", "the import and the call to the entry point"},
		{"@before", "the configured before phase"},
		{"@prefix", "the configured prefix phase"},
		{"@onSuccess", "the configured success hook"},
		{"@onError", "the configured error hook; the error still propagates"},
		{"@suffix", "the configured suffix phase"},
	} {
		fmt.Fprintf(&b, ".TP\n.B %s\n%s\n", p.name, roffEscape(p.what))
	}
	b.WriteString(".PP\nFills may reference each other, so a suffix ending in \\fB@prefix\\fR\n" +
		"runs the prefix again. A reference loop is refused with the path that\n" +
		"closed it. A placeholder resolving twice is refused unless named in\n" +
		"\\fBplumbing.launcherPlaceholderRepeat\\fR.\n")

	b.WriteString(".SH FILES\n")
	for _, f := range []struct{ path, what string }{
		{".mcpx.json", "configuration, nearest wins, merged up the tree"},
		{".config/mcpx/config.json", "the same, spelled more explicitly"},
		{".config/mcpx/scripts/", "named scripts"},
		{"$MCPX_STATE_DIR/logs/", "rotated JSONL logs"},
		{"$MCPX_STATE_DIR/wantlog.jsonl", "append-only capability requests and empty-search misses"},
	} {
		fmt.Fprintf(&b, ".TP\n.B %s\n%s\n", roffEscape(f.path), roffEscape(f.what))
	}

	b.WriteString(".SH NOTES\n")
	b.WriteString("Writes made through \\fBDeno.stdout.write\\fR and \\fBDeno.stderr.write\\fR\n" +
		"are not captured. A script reaching for raw bytes has asked for raw\n" +
		"bytes, and wrapping them in records would be the wrong answer; use\n" +
		"\\fBconsole\\fR or \\fBlog\\fR for anything meant to be recorded.\n")

	return b.String()
}

func defaultOrEmpty(v string) string {
	if v == "" {
		return "(empty)"
	}
	return v
}

// roffEscape protects the few characters roff treats specially. A backslash
// in a default value would otherwise silently eat the next character.
func roffEscape(s string) string {
	s = strings.ReplaceAll(s, `\`, `\e`)
	s = strings.ReplaceAll(s, "-", `\-`)
	// A line starting with a dot or a quote is a roff request.
	lines := strings.Split(s, "\n")
	for i, l := range lines {
		if strings.HasPrefix(l, ".") || strings.HasPrefix(l, "'") {
			lines[i] = `\&` + l
		}
	}
	return strings.Join(lines, "\n")
}

// commandGroups orders the listing in help and the man page. A group
// missing here would drop its commands from both, which is why a test checks
// every command's group is one of these.
var commandGroups = []string{"running", "discovery", "daemon", "configuration", "inspection", "operations"}

var commandGroupTitles = map[string]string{
	"running":       "running code",
	"discovery":     "finding tools",
	"daemon":        "the daemon",
	"configuration": "configuration",
	"inspection":    "inspection",
	"operations":    "daemon operations",
}

// CommandsByGroup is the ordered listing used by help.
func CommandsByGroup() map[string][]Command {
	out := map[string][]Command{}
	for _, c := range Commands() {
		out[c.Group] = append(out[c.Group], c)
	}
	for g := range out {
		sort.SliceStable(out[g], func(i, j int) bool { return out[g][i].Name < out[g][j].Name })
	}
	return out
}
