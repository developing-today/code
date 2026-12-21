// Package config loads mcpx configuration.
//
// The on-disk format is deliberately the same `mcpServers` object that Claude
// Desktop, Claude Code, Codex and most other MCP hosts already use, so an
// existing config can be dropped in unchanged. mcpx-specific knobs live under
// an optional per-server "mcpx" key, which other hosts ignore.
package config

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"github.com/developing-today/code/pkgs/mcpx/internal/codegen"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpauth"
	"github.com/developing-today/code/pkgs/mcpx/internal/recipes"
	"github.com/developing-today/code/pkgs/mcpx/internal/schemaval"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"time"
)

// Sharing and Scope control how many live processes mcpx keeps for a server
// and how they are handed out to callers.
// Sharing says how many callers may use one server process at a time.
type Sharing string

const (
	// SharingShared lets any number of callers use one process at once. MCP
	// multiplexes by JSON-RPC id, so this is correct for a server that holds
	// no per-caller state.
	SharingShared Sharing = "shared"
	// SharingExclusive gives one caller at a time; others queue. Correct when
	// a single call sequence must not be interleaved with another's.
	SharingExclusive Sharing = "exclusive"
)

// Scope says what a server process is keyed by. One live process per distinct
// key value, bounded by Max.
//
// The split from Sharing is the point: "how many callers share a process" and
// "what decides which process you get" are independent questions. A browser
// wants one process per session AND one caller at a time; a search index wants
// one process for everything AND unlimited concurrent callers.
type Scope string

const (
	// ScopeGlobal is a single key: everything shares one process.
	ScopeGlobal Scope = "global"
	// ScopeRepo keys on the git common directory, so every worktree of one
	// clone shares a process.
	ScopeRepo Scope = "repo"
	// ScopeWorktree keys on the git top level, so each worktree gets its own.
	ScopeWorktree Scope = "worktree"
	// ScopeCwd keys on the caller's working directory.
	ScopeCwd Scope = "cwd"
	// ScopeSession keys on the caller's session id. mcpx cannot discover this
	// on its own -- a subagent and its parent have different ids, the same
	// cwd and different pids -- so the caller supplies it through
	// MCPX_SESSION_ID or --session. Without one it degrades to ScopeCall.
	ScopeSession Scope = "session"
	// ScopeParentSession keys on the caller's parent session id, so a parent
	// agent and all of its subagents share one process. Falls back to the
	// session id, then to ScopeCall.
	ScopeParentSession Scope = "parent-session"
	// ScopePid keys on the calling process id, and the process is released
	// when that pid exits rather than waiting for an idle timeout.
	ScopePid Scope = "pid"
	// ScopeCall is a fresh key per invocation.
	ScopeCall Scope = "call"
)

// ValidScopes lists every accepted scope, for error messages.
var ValidScopes = []Scope{
	ScopeGlobal, ScopeRepo, ScopeWorktree, ScopeCwd,
	ScopeSession, ScopeParentSession, ScopePid, ScopeCall,
}

func validScope(s Scope) bool {
	for _, v := range ValidScopes {
		if v == s {
			return true
		}
	}
	return false
}

// Extras are the mcpx-specific per-server options.
type Extras struct {
	// Sharing defaults to "shared"; Scope defaults to "global". Together the
	// defaults describe a stateless server, which most are.
	Sharing      Sharing `json:"sharing,omitempty"`
	Scope        Scope   `json:"scope,omitempty"`
	Max          int     `json:"max,omitempty"`
	Min          int     `json:"min,omitempty"`
	IdleTimeout  string  `json:"idleTimeout,omitempty"`
	CallTimeout  string  `json:"callTimeout,omitempty"`
	StartTimeout string  `json:"startTimeout,omitempty"`
	// Namespace overrides the generated TypeScript namespace name.
	Namespace string `json:"namespace,omitempty"`
	// Disabled skips the server entirely.
	Disabled bool `json:"disabled,omitempty"`
	// Supervised runs a stdio server under a per-server supervisor
	// process (#1385, Phase 1 of #1384): the supervisor owns the child's
	// pipes for the child's whole life and daemons attach to it, so the
	// child survives a daemon restart. Since Phase 3 (#9963) supervised
	// is the default for stdio servers in any config loaded from a
	// file: parse materializes true when the key is absent, an explicit
	// false opts the server back into the legacy direct-spawn path,
	// and an explicit true is the Phase 1 opt-in, unchanged. A nil here
	// means no file load has defaulted it (a programmatically built
	// config) and reads as not supervised. Read it through
	// SupervisedEnabled, never directly.
	Supervised *bool `json:"supervised,omitempty"`
	// Logging overrides the global settings for records about this server, so
	// a single misbehaving server can be made verbose without drowning in the
	// rest. Nested rather than flat, because "logging.level" reads as one
	// subject with settings while "logLevel" reads as an unrelated key that
	// happens to share a prefix.
	Logging *LoggingConfig `json:"logging,omitempty"`
	// Prelude is prepended to this namespace's `types` output. It exists so a
	// config author can state a convention the server's own schemas do not --
	// chrome-devtools-mcp, for instance, requires a pageId on nearly every
	// call and never says where one comes from.
	Prelude string `json:"prelude,omitempty"`
	// Profiles names the groups this server belongs to. `mcpx --profile web`
	// selects by them.
	Profiles []string `json:"profiles,omitempty"`
	// Tags are search vocabulary for this server (#1923): words a caller
	// would use that the tool names do not contain. Every tool on the
	// server inherits them; ToolTags adds per-tool words on top. A tag
	// match ranks between a name prefix and a name substring in search,
	// and `mcpx search --tag <tag>` filters on them exactly.
	Tags []string `json:"tags,omitempty"`
	// ToolTags maps a tool name to its own tags, for the common case: one
	// tool the server named badly, on a server that is otherwise fine.
	ToolTags map[string][]string `json:"toolTags,omitempty"`
	// Default says whether this server is included when no profile is
	// requested. Nil means inherit; the built-in default is true.
	Default *bool `json:"default,omitempty"`
	// Description is surfaced by `mcpx ls` so an agent can decide whether
	// to pull the namespace in without loading any schemas.
	Description string `json:"description,omitempty"`
	// Tools, when non-empty, restricts the exposed tools to this allowlist.
	// Entries are exact names, globs or /regexps/; see ToolPatterns.
	Tools []string `json:"tools,omitempty"`
	// ExtraIncludeTools adds to the Tools allowlist instead of replacing it:
	// a server can widen a pool-wide allowlist by a tool or two without
	// restating it. With no Tools anywhere it is the allowlist.
	ExtraIncludeTools []string `json:"extraIncludeTools,omitempty"`
	// ExcludeTools removes tools from the exposed set, and wins over Tools.
	// A removed tool is neither listed nor callable.
	ExcludeTools []string `json:"excludeTools,omitempty"`
	// ToolViews declares renamed views over an alias target's tools
	// (#1933 slice 1): each entry exposes one target tool under a new
	// name, optionally pinning arguments and hiding the pinned
	// properties from the exposed schema. On an aliasOf server the
	// From is a bare tool name; on a server with no command, url or
	// aliasOf -- a virtual namespace (#1933 slice 3) -- From is
	// qualified ("server.tool") and the views may mount tools from
	// several different servers. A non-empty map replaces the
	// allowlist -- only the named views are exposed.
	ToolViews map[string]ToolView `json:"toolViews,omitempty"`
	// WritePolicy overrides the daemon policy.write setting for this
	// server alone: ask, allow or deny (#1979). Empty means inherit the
	// daemon mode.
	WritePolicy string `json:"writePolicy,omitempty"`
	// ReadOnlyTools names tools the operator declares read-only for
	// this server (#6116): exact tool names, no patterns. The
	// declaration is the operator's own word in their own config --
	// the one classification input mcpx trusts outright, unlike a
	// server's annotations, which a remote server can lie about
	// (#2191). Many real servers publish no annotations at all (fff
	// is one), and the specification's defaults then read every call
	// as a possibly destructive write, so under policy.write=ask a
	// headless caller -- which has nobody to answer the gate's
	// question -- could never run a search tool. A declared tool is
	// classified read-only by the write policy gate and clears the
	// elicit.confirmDestructive floor. A tool that is not listed
	// keeps the specification's defaults exactly; listing a tool
	// here is a claim the operator is responsible for, and it never
	// extends to a tool added later under a new name.
	ReadOnlyTools []string `json:"readOnlyTools,omitempty"`
	// ArgumentRules constrains calls by their arguments (#1986): keys
	// are tool patterns matched exactly as Tools/ExcludeTools match,
	// values are JSON Schema objects a call's arguments must validate
	// against (every matching rule; allOf). In the pool block it
	// applies to every server; a server's own rules add to the pool's,
	// and across layered files rules only ever tighten. See
	// argumentrules.go.
	ArgumentRules map[string]json.RawMessage `json:"argumentRules,omitempty"`
	// RequiresSecrets names environment variables that must be non-empty for this server to be active.
	RequiresSecrets []string `json:"requiresSecrets,omitempty"`
	// RequiresServers names other upstream server namespaces that must be enabled.
	RequiresServers []string `json:"requiresServers,omitempty"`
	// Preconditions maps specific tool names to preconditions.
	Preconditions map[string]Precondition `json:"preconditions,omitempty"`
}

// SupervisedEnabled reports whether this server's resolved config
// runs its stdio child under a supervisor: the explicit value, with
// the Phase 3 default (true) already materialized by parse for
// file-loaded configs (#9963). Nil Extras or a nil field (a config
// built in code, never parsed from a file) reads as false, the
// Phase 1 behaviour.
func (e *Extras) SupervisedEnabled() bool {
	return e != nil && e.Supervised != nil && *e.Supervised
}

// ToolView is one declared view of a tool (#1933 slices 1-3). A view
// is either a renamed view of an aliased server's tool (From), a
// script-backed tool that runs a declared local command (Command), or
// -- on a server with no process of its own, a virtual namespace -- a
// mount of another server's tool, named by a qualified From of the
// form "server.tool"; several mounts from several servers are what
// make the namespace cross-server.
type ToolView struct {
	// From is the target tool's real name on the aliased server. On a
	// virtual namespace (a server with no command, url or aliasOf) it
	// is qualified: "server.tool" names the tool on that server.
	From string `json:"from"`
	// Pin fixes argument values the caller cannot set or override:
	// a call through the view merges them over the caller's args.
	Pin map[string]any `json:"pin,omitempty"`
	// Hide removes pinned properties from the exposed inputSchema,
	// so the caller never sees an argument they cannot change.
	// Every entry must also be pinned.
	Hide []string `json:"hide,omitempty"`
	// Description overrides the target tool's description. A script-backed
	// view has no target, so it must carry one.
	Description string `json:"description,omitempty"`
	// Command is the local program a script-backed view runs. It is
	// executed directly, never through a shell; the merged arguments
	// arrive on its stdin as one JSON object. Exclusive with From.
	Command string `json:"command,omitempty"`
	// Args are passed to Command on every call.
	Args []string `json:"args,omitempty"`
	// InputSchema is the arguments a script-backed view accepts, as the
	// JSON Schema its callers see (minus any hidden pinned properties).
	InputSchema json.RawMessage `json:"inputSchema,omitempty"`
	// Timeout bounds one call to a script-backed view. Empty means the
	// pool's call timeout.
	Timeout string `json:"timeout,omitempty"`
	// File declares a script file as the tool's implementation. Its
	// @param header generates the tool's inputSchema and its body is
	// rendered with the caller's arguments, exactly as a recipe is; the
	// declaration therefore needs no inputSchema of its own. Exclusive
	// with From and Command. Relative paths resolve against the config
	// file that declared the server.
	File string `json:"file,omitempty"`
	// ReadOnly is the tool's declared readOnlyHint. It is the one
	// classification input the confirmation and write policy trust: a
	// script has no upstream annotations, so without it every call is a
	// possible destructive write.
	ReadOnly bool `json:"readOnly,omitempty"`
	// Destructive is the tool's declared destructiveHint. Absent means
	// true (the conservative default); it is ignored when ReadOnly is
	// set, because a read-only tool cannot destroy anything.
	Destructive *bool `json:"destructive,omitempty"`
	// Path is File resolved to an absolute path at load time. It is not
	// serialised: callers declare File, the daemon runs Path.
	Path string `json:"-"`
	// Placeholders are the script's @param declarations, parsed at load
	// time so a call can render its body without re-reading the header.
	Placeholders []recipes.Placeholder `json:"-"`
	// MountServer and MountTool are a qualified From ("server.tool")
	// split at load time (#1933 slice 3): the configured server the
	// mounted tool lives on, and its name there. Both are empty for an
	// unqualified From (an alias view or a script-backed view).
	MountServer string `json:"-"`
	MountTool   string `json:"-"`
}

// Precondition specifies requirements for a tool or server.
type Precondition struct {
	RequiresSecret string `json:"requiresSecret,omitempty"`
	RequiresServer string `json:"requiresServer,omitempty"`
}

// Server is one MCP server definition.
type Server struct {
	Command   string            `json:"command,omitempty"`
	Args      []string          `json:"args,omitempty"`
	Env       map[string]string `json:"env,omitempty"`
	URL       string            `json:"url,omitempty"`
	Transport string            `json:"transport,omitempty"`
	Headers   map[string]string `json:"headers,omitempty"`
	// Auth declares credentials. The specification says stdio servers take
	// theirs from the environment and HTTP servers use OAuth when protected;
	// most need nothing at all.
	Auth *mcpauth.Auth `json:"auth,omitempty"`
	// Protocol chooses the first request mcpx sends: prefer-discover,
	// prefer-initialize, force-discover, force-initialize or follow, or any
	// alias upstream.protocol accepts (modern, legacy, force-legacy, ...);
	// Resolve normalises it. Empty means upstream.protocol, which defaults
	// to prefer-discover. The force forms skip the fallback, for a server
	// known to be one or the other, or to find out which it is. follow is
	// prefer-discover plus an initialize session for legacy callers.
	Protocol string `json:"protocol,omitempty"`
	Cwd      string `json:"cwd,omitempty"`
	// AliasOf names another server whose process definition this entry reuses.
	// An alias is a second *view* -- its own namespace, tool subset, prelude
	// and description -- over the same command. Whether it also shares a
	// running process depends on whether its leasing matches; see PoolID.
	AliasOf string  `json:"aliasOf,omitempty"`
	Mcpx    *Extras `json:"mcpx,omitempty"`

	// Name is filled in by the loader; it is the key in mcpServers.
	Name string `json:"-"`
}

// Config is the whole file.
type Config struct {
	MCPServers map[string]*Server `json:"mcpServers"`

	// Pool holds the knobs applied to every server that does not override
	// them. The name matches the dotted path the settings registry uses, so
	// `mcpx config --schema` and a configuration file agree on what these are
	// called.
	Pool Extras `json:"pool,omitempty"`

	// Logging sets defaults for rendering and verbosity. Flags and environment
	// variables still win, so a config states the habit and a flag states the
	// exception.
	Logging LoggingConfig `json:"logging,omitempty"`

	// SocketPath overrides the daemon unix socket location.
	SocketPath string `json:"socketPath,omitempty"`
	// Script carries settings for generated snippets.
	Script ScriptConfig `json:"script,omitempty"`
	// Permissions is the default sandbox setting for scripts. Empty means wide
	// open, which is the deliberate default: a script is written by whoever
	// could have run the command directly.
	Permissions string `json:"permissions,omitempty"`
	// Runtime picks the JavaScript runtime for `mcpx run`/`exec`
	// ("auto", "deno", "bun", "node").
	Runtime string `json:"runtime,omitempty"`

	// Path is the nearest file this config came from ("" for defaults).
	Path string `json:"-"`
	// Sources lists every file that contributed, nearest first.
	Sources []string `json:"-"`
	// Chain records the two-pass resolution that produced Sources
	// (issue #1842): which locations the discovery pass searched, and
	// any pass-2 paths.config declarations reported rather than
	// applied. Nil for an explicit --config load, which skips the
	// chain entirely.
	Chain *ChainInfo `json:"-"`
	// Origin maps a server name to the file that defined the winning entry.
	Origin map[string]string `json:"-"`
	// Ignored lists keys on server entries that mcpx does not read, with
	// the file each came from. See checkKeys for why these are recorded
	// rather than refused.
	Ignored []IgnoredKey `json:"-"`

	// scriptLayers holds each contributing file's Script block, nearest first.
	scriptLayers []ScriptConfig
}

// ScriptPrefix returns the resolved prefix lines.
func (c *Config) ScriptPrefix(extra []any) []string {
	return ResolveLines(append([][]any{extra}, c.layerField(func(s ScriptConfig) []any { return s.Prefix })...))
}

// ScriptSuffix returns the resolved suffix lines.
func (c *Config) ScriptSuffix(extra []any) []string {
	return ResolveLines(append([][]any{extra}, c.layerField(func(s ScriptConfig) []any { return s.Suffix })...))
}

// ScriptPhase resolves any named phase.
func (c *Config) ScriptPhase(name string, extra []any) []string {
	get := func(s ScriptConfig) []any {
		switch name {
		case "before":
			return s.Before
		case "prefix":
			return s.Prefix
		case "onSuccess":
			return s.OnSuccess
		case "onError":
			return s.OnError
		case "suffix":
			return s.Suffix
		}
		return nil
	}
	return ResolveLines(append([][]any{extra}, c.layerField(get)...))
}

func (c *Config) layerField(get func(ScriptConfig) []any) [][]any {
	layers := [][]any{get(c.Script)}
	for _, l := range c.scriptLayers {
		layers = append(layers, get(l))
	}
	return layers
}

// ScriptConfig shapes the code mcpx generates around an `exec` snippet.
type ScriptConfig struct {
	// Prefix is emitted after the namespace bindings and before the snippet.
	// Suffix is emitted after it.
	//
	// Each is a list whose elements are strings, or null. A null splices in
	// whatever this setting inherited from further out, so a nearer config can
	// add to a farther one instead of only replacing it:
	//
	//     "prefix": ["import { h } from '@lib/h.ts';", null]
	//
	// A list with no null replaces outright, which is the other thing people
	// want and the one that is harder to express if inheritance is implicit.
	Prefix []any `json:"prefix,omitempty"`
	Suffix []any `json:"suffix,omitempty"`
	// Before runs ahead of the standard surface being installed; OnSuccess and
	// OnError run after the entry point returns or throws. Every point is
	// named, because a launcher that is only half-configurable invites
	// someone forking it to reach the part that is not.
	Before    []any `json:"before,omitempty"`
	OnSuccess []any `json:"onSuccess,omitempty"`
	OnError   []any `json:"onError,omitempty"`
	// Hooks are scripts run at the edges of every script run, layered the way
	// Prefix is: an element is a {phase, script} object, or null, which
	// splices in whatever this setting inherited.
	Hooks []any `json:"hooks,omitempty"`
}

// HookConfig is one resolved hook: a phase and the one action that runs
// in it — a script, or a prompt with its declared effect and model.
type HookConfig struct {
	Phase  string `json:"phase"`
	Script string `json:"script"`
	Prompt string `json:"prompt,omitempty"`
	Effect string `json:"effect,omitempty"`
	Model  string `json:"model,omitempty"`
	Name   string `json:"name,omitempty"`
}

// ScriptHooks returns the resolved hooks, nearest layer last.
func (c *Config) ScriptHooks() []HookConfig {
	layers := [][]any{c.Script.Hooks}
	for _, l := range c.scriptLayers {
		layers = append(layers, l.Hooks)
	}
	return ResolveHooks(layers)
}

// ResolveHooks folds a layered hooks list the way ResolveLines folds a prefix.
//
// Layers arrive nearest-first and a null element splices in what the layer
// inherited, so a nearer config can add a hook to a farther one's list. The
// result runs in the order written, outermost layer first.
func ResolveHooks(layers [][]any) []HookConfig {
	var inherited []HookConfig
	for i := len(layers) - 1; i >= 0; i-- {
		layer := layers[i]
		if layer == nil {
			continue
		}
		var next []HookConfig
		for _, el := range layer {
			if el == nil {
				next = append(next, inherited...)
				continue
			}
			if h, ok := hookEntry(el); ok {
				next = append(next, h)
			}
		}
		inherited = next
	}
	return inherited
}

// hookEntry decodes one element of a hooks list. An entry that names no phase
// or no action (script or prompt) is dropped here rather than failing every
// run of the config: it is the one defect a config can carry that would
// otherwise break unrelated work.
func hookEntry(el any) (HookConfig, bool) {
	usable := func(h HookConfig) bool {
		return h.Phase != "" &&
			(strings.TrimSpace(h.Script) != "" || strings.TrimSpace(h.Prompt) != "")
	}
	switch v := el.(type) {
	case HookConfig:
		if !usable(v) {
			return HookConfig{}, false
		}
		return v, true
	case map[string]any:
		h := HookConfig{}
		if s, ok := v["phase"].(string); ok {
			h.Phase = s
		}
		if s, ok := v["script"].(string); ok {
			h.Script = s
		}
		if s, ok := v["prompt"].(string); ok {
			h.Prompt = s
		}
		if s, ok := v["effect"].(string); ok {
			h.Effect = s
		}
		if s, ok := v["model"].(string); ok {
			h.Model = s
		}
		if s, ok := v["name"].(string); ok {
			h.Name = s
		}
		if !usable(h) {
			return HookConfig{}, false
		}
		return h, true
	}
	return HookConfig{}, false
}

// ResolveLines folds a layered prefix or suffix into final lines.
//
// Layers arrive nearest-first. Each is applied to what it inherited: a null
// element becomes the inherited lines at that position, and a layer with no
// null discards them. Applying nearest last means the nearest layer decides.
func ResolveLines(layers [][]any) []string {
	var inherited []string
	for i := len(layers) - 1; i >= 0; i-- {
		layer := layers[i]
		if layer == nil {
			continue
		}
		var next []string
		for _, el := range layer {
			if el == nil {
				next = append(next, inherited...)
				continue
			}
			if s, ok := el.(string); ok && s != "" {
				next = append(next, s)
			}
		}
		inherited = next
	}
	return inherited
}

// LoggingConfig is a logging default, at file level or per server.
type LoggingConfig struct {
	// Format is one of the logging package's format names.
	Format string `json:"format,omitempty"`
	// Level is the minimum level to emit.
	Level string `json:"level,omitempty"`
	// Dir is where durable logs are written. Empty uses the state directory.
	Dir string `json:"dir,omitempty"`
	// Include names the ambient blocks gathered on lifecycle records.
	Include string `json:"include,omitempty"`
	// Source decides which levels carry a call site. It accepts a level name,
	// so "warn" traces warnings and errors; true means every level and false
	// means none. Capture costs about 5 microseconds per record in a script,
	// which is worth paying where something went wrong and not worth paying
	// on routine progress.
	Source string `json:"source,omitempty"`
}

func pickLoggingLevel(vals ...*LoggingConfig) string {
	for _, v := range vals {
		if v != nil && v.Level != "" {
			return v.Level
		}
	}
	return ""
}

// Resolved is a Server with all defaults folded in and durations parsed.
type Resolved struct {
	*Server
	Sharing         Sharing
	Scope           Scope
	Max             int
	Min             int
	IdleTimeout     time.Duration
	CallTimeout     time.Duration
	StartTimeout    time.Duration
	Namespace       string
	Description     string
	Prelude         string
	LogLevel        string
	Tools           ToolPatterns
	ExcludeTools    ToolPatterns
	Profiles        []string
	Tags            []string
	ToolTags        map[string][]string
	Default         bool
	RequiresSecrets []string
	RequiresServers []string
	Preconditions   map[string]Precondition
	// ToolViews is this view's declared tool views (#1933 slice 1),
	// from its own mcpx block; empty for almost every server.
	ToolViews map[string]ToolView

	// WritePolicy is this server's resolved writePolicy override, from
	// its own mcpx block or the pool block; empty means inherit the
	// daemon policy.write setting (#1979).
	WritePolicy string

	// ReadOnlyTools is this view's operator-declared read-only tools
	// (#6116): the pool block's names and the server's own, resolved
	// at Resolve time. See Extras.ReadOnlyTools.
	ReadOnlyTools []string

	// ArgumentRules is this server's compiled argument rules (#1986):
	// the pool block's rules and the server's own, compiled at Resolve
	// time so a bad pattern or schema is a load-time error. Consumed by
	// the daemon's write-policy gate and by schema advertising.
	ArgumentRules *ArgumentRuleSet

	// Runtime, when set, returns the value the daemon holds in memory for a
	// secret: see internal/secrets. It is consulted before this server's own
	// environment and the daemon's, and nothing here keeps what it returns.
	Runtime func(name string) (string, bool)
}

// DeclaresReadOnly reports whether the operator declared this tool
// read-only for this server in local configuration (#6116). Exact
// names only: a pattern here could silently widen to a tool the
// operator never saw, which is the failure the gate exists to stop.
func (r *Resolved) DeclaresReadOnly(tool string) bool {
	if r == nil {
		return false
	}
	for _, name := range r.ReadOnlyTools {
		if name == tool {
			return true
		}
	}
	return false
}

// SecretNames are the secrets this server requires: its own list and every
// tool's requiresSecret, sorted, without repeats.
func (r *Resolved) SecretNames() []string {
	seen := map[string]bool{}
	var out []string
	add := func(name string) {
		if name != "" && !seen[name] {
			seen[name] = true
			out = append(out, name)
		}
	}
	for _, name := range r.RequiresSecrets {
		add(name)
	}
	for _, pre := range r.Preconditions {
		add(pre.RequiresSecret)
	}
	sort.Strings(out)
	return out
}

// SecretValue is the value a child process of this server would see for name:
// the runtime value if one is held, else the server's own environment, else
// the daemon's. Empty is no value.
func (r *Resolved) SecretValue(name string) (string, bool) {
	if r.Runtime != nil {
		if v, ok := r.Runtime(name); ok && v != "" {
			return v, true
		}
	}
	if v := r.Env[name]; v != "" {
		return v, true
	}
	if v := os.Getenv(name); v != "" {
		return v, true
	}
	return "", false
}

// MissingSecrets are the secrets this server requires that have no value,
// sorted. A server with any of them cannot start.
func (r *Resolved) MissingSecrets() []string {
	var out []string
	for _, name := range r.SecretNames() {
		if _, ok := r.SecretValue(name); !ok {
			out = append(out, name)
		}
	}
	return out
}

// PassesPreconditions checks whether the server or specific tool meets all declared preconditions.
func (r *Resolved) PassesPreconditions(tool string, isServerActive func(string) bool) (bool, string) {
	if r == nil {
		return true, ""
	}
	for _, sec := range r.RequiresSecrets {
		if _, ok := r.SecretValue(sec); !ok {
			return false, fmt.Sprintf("missing required environment secret %q", sec)
		}
	}
	for _, reqSrv := range r.RequiresServers {
		if isServerActive != nil && !isServerActive(reqSrv) {
			return false, fmt.Sprintf("dependent server %q is inactive", reqSrv)
		}
	}
	if tool != "" && len(r.Preconditions) > 0 {
		if pre, ok := r.Preconditions[tool]; ok {
			if pre.RequiresSecret != "" {
				if _, ok := r.SecretValue(pre.RequiresSecret); !ok {
					return false, fmt.Sprintf("missing required secret %q for tool %q", pre.RequiresSecret, tool)
				}
			}
			if pre.RequiresServer != "" {
				if isServerActive != nil && !isServerActive(pre.RequiresServer) {
					return false, fmt.Sprintf("dependent server %q for tool %q is inactive", pre.RequiresServer, tool)
				}
			}
		}
	}
	return true, ""
}

// VisibleTool reports whether a tool survives this server's allow and deny
// lists and passes declared preconditions. Filtering is a property of the view,
// not of the process: two aliases of one server expose different subsets while sharing a single child.
func (r *Resolved) VisibleTool(name string) bool {
	if len(r.ToolViews) > 0 {
		// #1933 slice 1: a view exposes its declared views and
		// nothing else -- the map IS the allowlist, under view
		// names. The target's real name is not callable through
		// the view.
		tv, ok := r.ToolViews[name]
		if !ok {
			return false
		}
		// A script-backed view has no target tool; its own name is the
		// only identity it has to filter on.
		target := tv.From
		if target == "" {
			target = name
		}
		if r.ExcludeTools.Match(target) || r.ExcludeTools.Match(name) {
			return false
		}
		if ok, _ := r.PassesPreconditions(target, nil); !ok {
			return false
		}
		return true
	}
	if r.ExcludeTools.Match(name) {
		return false
	}
	if !r.Tools.Empty() && !r.Tools.Match(name) {
		return false
	}
	if ok, _ := r.PassesPreconditions(name, nil); !ok {
		return false
	}
	return true
}

// PoolID identifies a runnable process configuration. Two servers with the
// same PoolID share one pool, which is what makes an alias free: a second view
// over the same command with the same leasing is the same browser, not a
// second one. Anything that changes the process or how it is handed out
// belongs here; anything that only changes presentation does not.
func (r *Resolved) PoolID() string {
	h := sha256.New()
	write := func(parts ...string) {
		for _, p := range parts {
			h.Write([]byte(p))
			h.Write([]byte{0})
		}
	}
	write(r.Command)
	write(r.Args...)
	write(r.Cwd, r.URL, r.Transport)
	keys := make([]string, 0, len(r.Env))
	for k := range r.Env {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		write(k, r.Env[k])
	}
	for k, v := range r.Headers {
		write(k, v)
	}
	write(string(r.Sharing), string(r.Scope))
	// Direct and supervised stdio have different process ownership and
	// handoff semantics. Hash the effective value, not Extras' tri-state.
	write(strconv.FormatBool(r.Mcpx.SupervisedEnabled()))
	write(strconv.Itoa(r.Max), strconv.Itoa(r.Min))
	write(r.IdleTimeout.String(), r.CallTimeout.String(), r.StartTimeout.String())
	return hex.EncodeToString(h.Sum(nil))[:16]
}

// Stdio reports whether the server is launched as a child process.
func (r *Resolved) Stdio() bool { return r.Command != "" }

// ScriptOnly reports whether the server has no upstream process or URL, so
// every tool it exposes is a declared script-backed view (#1933 slice 2).
// Nothing may start or refresh such a server's pool.
func (r *Resolved) ScriptOnly() bool { return r.Command == "" && r.URL == "" }

// Virtual reports whether this namespace is assembled from other
// servers' tools (#1933 slice 3): it has no process, url or alias
// target of its own, and at least one tool view mounts a qualified
// "server.tool" From. A script-only namespace is virtual only when
// it also mounts; a namespace of pure script views is not.
func (r *Resolved) Virtual() bool {
	if r == nil || r.AliasOf != "" || r.Command != "" || r.URL != "" {
		return false
	}
	for _, tv := range r.ToolViews {
		if tv.MountServer != "" {
			return true
		}
	}
	return false
}

func parseDur(s string, def time.Duration) time.Duration {
	if s == "" {
		return def
	}
	d, err := time.ParseDuration(s)
	if err != nil || d <= 0 {
		return def
	}
	return d
}

func pick[T comparable](vals ...T) T {
	var zero T
	for _, v := range vals {
		if v != zero {
			return v
		}
	}
	return zero
}

var nsSanitize = regexp.MustCompile(`[^a-zA-Z0-9_]`)
var nsIdentifier = regexp.MustCompile(`^[A-Za-z_$][A-Za-z0-9_$]*$`)

// SanitizeNamespace turns an arbitrary server name into a valid TypeScript
// identifier.
func SanitizeNamespace(s string) string {
	out := nsSanitize.ReplaceAllString(s, "_")
	if out == "" {
		return "_"
	}
	if out[0] >= '0' && out[0] <= '9' {
		out = "_" + out
	}
	// A server named `log`, `default` or `console` would redeclare or
	// shadow something the generated client needs, and break every script.
	return codegen.SafeNamespace(out)
}

// Resolve folds file defaults and built-in defaults into a server definition.
func (c *Config) Resolve(name string) (*Resolved, error) {
	s, ok := c.MCPServers[name]
	if !ok {
		return nil, fmt.Errorf("unknown server %q", name)
	}
	// An alias takes its process definition from its target and keeps its own
	// presentation. Chains are rejected rather than followed: one level is a
	// view, two is a puzzle.
	if s.AliasOf != "" {
		target, ok := c.MCPServers[s.AliasOf]
		if !ok {
			return nil, fmt.Errorf("server %q aliases unknown server %q", name, s.AliasOf)
		}
		if target.AliasOf != "" {
			return nil, fmt.Errorf("server %q aliases %q, which is itself an alias; point at the original",
				name, s.AliasOf)
		}
		merged := *target
		merged.Name = name
		merged.AliasOf = s.AliasOf
		merged.Mcpx = s.Mcpx
		// Only the supervised bit is inherited from the target: an
		// alias is a view of the target's process, so how that
		// process is spawned follows the target, but the rest of the
		// alias's extras are its own view (hiding is per view, and
		// the target's excludeTools must not leak into the alias).
		if target.Mcpx != nil && target.Mcpx.Supervised != nil {
			if merged.Mcpx == nil {
				merged.Mcpx = &Extras{Supervised: target.Mcpx.Supervised}
			} else if merged.Mcpx.Supervised == nil {
				cp := *merged.Mcpx
				cp.Supervised = target.Mcpx.Supervised
				merged.Mcpx = &cp
			}
		}
		s = &merged
	}
	// A per-server protocol overrides upstream.protocol, so it is read
	// through the same declaration: the same aliases, the same refusal.
	if s.Protocol != "" {
		p, err := settings.NormalizePath("upstream.protocol", s.Protocol)
		if err != nil {
			return nil, fmt.Errorf("server %q: protocol: %w", name, err)
		}
		if p != s.Protocol {
			cp := *s
			cp.Protocol = p
			s = &cp
		}
	}
	// Spawn placeholders (decision 0004 §4, #960): unknown or malformed
	// ${mcpx.*} tokens in args/env/cwd are a load-time error naming the
	// server and field, validated here so every load path (ResolveAll
	// is the choke point) is covered.
	if err := ValidatePlaceholders(name, s); err != nil {
		return nil, err
	}
	ex := s.Mcpx
	if ex == nil {
		ex = &Extras{}
	}
	d := c.Pool

	// A server's own allowlist replaces the pool's, as every other field
	// here does; extraIncludeTools from either adds to whichever won. Exclusions add up instead: a pool-wide `delete_*` is a
	// safety rule, and a server listing one more tool to hide must not
	// quietly drop it. These were read from the server alone, so a pool
	// block's lists -- documented as applying to every server -- did nothing.
	allow, err := CompileToolPatterns(concat(pickList(ex.Tools, d.Tools), d.ExtraIncludeTools, ex.ExtraIncludeTools))
	if err != nil {
		return nil, fmt.Errorf("server %q: tools: %w", name, err)
	}
	deny, err := CompileToolPatterns(concat(d.ExcludeTools, ex.ExcludeTools))
	if err != nil {
		return nil, fmt.Errorf("server %q: excludeTools: %w", name, err)
	}

	// Argument rules (#1986): pool rules and the server's own add up,
	// compiled here so a bad pattern or schema fails the load, naming
	// the server, instead of silently constraining nothing at call
	// time. Origins name the file each rule came from, so a refusal
	// can say whose rule it was.
	poolOrigin := "the pool block"
	if c.Path != "" {
		poolOrigin = "the pool block in " + c.Path
	}
	serverOrigin := fmt.Sprintf("server %q", name)
	if f := c.Origin[name]; f != "" {
		serverOrigin = fmt.Sprintf("server %q in %s", name, f)
	} else if c.Path != "" {
		serverOrigin = fmt.Sprintf("server %q in %s", name, c.Path)
	}
	rules, err := CompileArgumentRules(append(
		argumentRuleSources(d.ArgumentRules, poolOrigin),
		argumentRuleSources(ex.ArgumentRules, serverOrigin)...))
	if err != nil {
		return nil, fmt.Errorf("server %q: %w", name, err)
	}

	sharing := Sharing(pick(string(ex.Sharing), string(d.Sharing), string(SharingShared)))
	switch sharing {
	case SharingShared, SharingExclusive:
	default:
		return nil, fmt.Errorf("server %q: invalid sharing %q; want %q or %q",
			name, sharing, SharingShared, SharingExclusive)
	}

	scope := Scope(pick(string(ex.Scope), string(d.Scope), string(ScopeGlobal)))
	if !validScope(scope) {
		return nil, fmt.Errorf("server %q: invalid scope %q; want one of %s",
			name, scope, scopeList())
	}

	// The server's own max, then the daemon-wide pool.max that
	// ApplyPoolSettings folded into d, then the built-in default. A zero in
	// either of the first two means unset, which is why pool.max refuses zero
	// before it can get here (settings.Setting.Floor).
	max := pick(ex.Max, d.Max, DefaultMax)
	// A single-key scope can never need more than one process.
	if scope == ScopeGlobal {
		max = 1
	}
	if max < 1 {
		max = 1
	}

	if len(ex.ToolViews) > 0 {
		// #1933: structural validation that needs no schemas. Unknown
		// targets and pins of non-schema arguments are checked against
		// the target's tools when the daemon loads (registry view
		// validation); what can be known here is known here.
		viewNames := make([]string, 0, len(ex.ToolViews))
		for vn := range ex.ToolViews {
			viewNames = append(viewNames, vn)
		}
		sort.Strings(viewNames)
		for _, vn := range viewNames {
			tv := ex.ToolViews[vn]
			canRename := s.AliasOf != "" && (s.Command != "" || s.URL != "")
			if tv.From != "" && isVirtualEntry(c.MCPServers[name]) {
				// A virtual namespace mounts by qualified name; the
				// target must exist and be a server with a process.
				if _, _, merr := c.mountTarget(name, vn, tv.From); merr != nil {
					return nil, merr
				}
				canRename = true
			}
			if err := validateToolView(name, vn, tv, canRename); err != nil {
				return nil, err
			}
		}
	}

	if ex.Namespace != "" {
		if !nsIdentifier.MatchString(ex.Namespace) {
			return nil, fmt.Errorf("server %q: namespace %q is not a valid identifier; want [A-Za-z_$][A-Za-z0-9_$]*",
				name, ex.Namespace)
		}
		if codegen.ReservedNamespace(ex.Namespace) {
			return nil, fmt.Errorf("server %q: namespace %q is a reserved word or a name the generated client already uses; pick another",
				name, ex.Namespace)
		}
	}
	// Enrich script-declared views before anything holds the map: the
	// generated schema and parsed @param list are per-load facts, and
	// the config's own map must not be mutated (an alias shares it).
	views := ex.ToolViews
	if len(views) > 0 {
		views = make(map[string]ToolView, len(ex.ToolViews))
		for vn, tv := range ex.ToolViews {
			if tv.File != "" {
				enriched, verr := c.enrichScriptView(name, vn, tv)
				if verr != nil {
					return nil, verr
				}
				tv = enriched
			}
			if tv.From != "" && isVirtualEntry(c.MCPServers[name]) {
				ms, mt, merr := c.mountTarget(name, vn, tv.From)
				if merr != nil {
					return nil, merr
				}
				tv.MountServer, tv.MountTool = ms, mt
			}
			views[vn] = tv
		}
	}
	r := &Resolved{
		Server:          s,
		Sharing:         sharing,
		Scope:           scope,
		Max:             max,
		Min:             pick(ex.Min, d.Min, 0),
		IdleTimeout:     parseDur(pick(ex.IdleTimeout, d.IdleTimeout), DefaultIdleTimeout),
		CallTimeout:     parseDur(pick(ex.CallTimeout, d.CallTimeout), DefaultCallTimeout),
		StartTimeout:    parseDur(pick(ex.StartTimeout, d.StartTimeout), DefaultStartTimeout),
		Namespace:       pick(ex.Namespace, SanitizeNamespace(name)),
		Description:     ex.Description,
		Prelude:         pick(ex.Prelude, d.Prelude),
		LogLevel:        pickLoggingLevel(ex.Logging, d.Logging),
		Tools:           allow,
		ExcludeTools:    deny,
		WritePolicy:     pick(ex.WritePolicy, d.WritePolicy),
		ReadOnlyTools:   append(append([]string{}, d.ReadOnlyTools...), ex.ReadOnlyTools...),
		ArgumentRules:   rules,
		Profiles:        append(append([]string{}, d.Profiles...), ex.Profiles...),
		Tags:            append(append([]string{}, d.Tags...), ex.Tags...),
		ToolTags:        mergeToolTags(d.ToolTags, ex.ToolTags),
		Default:         boolOr(ex.Default, d.Default, true),
		RequiresSecrets: ex.RequiresSecrets,
		RequiresServers: ex.RequiresServers,
		Preconditions:   ex.Preconditions,
		ToolViews:       views,
	}
	if r.Min > r.Max {
		r.Min = r.Max
	}
	return r, nil
}

// validateToolView checks one declared tool view without its target's
// schema (#1933). canRename says whether a from target can exist: the
// server is an alias of a server that runs a process.
//
// A script-backed view is checked for everything the call path relies on:
// a command, a description callers can choose it by, an inputSchema that
// compiles, and pins that name properties the schema declares. Hide is
// checked for both kinds: a hidden property must be pinned.
// isVirtualEntry reports whether a server entry declares a virtual
// namespace (#1933 slice 3): no process, no url, no alias target --
// its toolViews are its whole substance.
func isVirtualEntry(s *Server) bool {
	return s != nil && s.AliasOf == "" && s.Command == "" && s.URL == ""
}

// mountTarget splits a qualified From ("server.tool") for a virtual
// namespace: the longest configured server name that prefixes From
// wins, so a server whose own name contains dots still mounts
// unambiguously, and the remainder is the tool's name there. The
// target must exist, must not be the virtual server itself, and must
// have a process of its own (directly or through an alias): a mount
// of a mount would make the catalogue depend on resolution order.
func (c *Config) mountTarget(self, view, from string) (string, string, error) {
	best := ""
	for i := 0; i < len(from); i++ {
		if from[i] != '.' {
			continue
		}
		if _, ok := c.MCPServers[from[:i]]; ok && len(from[:i]) > len(best) {
			best = from[:i]
		}
	}
	if best == "" {
		return "", "", fmt.Errorf("server %q: toolView %q: from %q does not name a configured server; a virtual namespace mounts by qualified server.tool name", self, view, from)
	}
	tool := from[len(best)+1:]
	if tool == "" {
		return "", "", fmt.Errorf("server %q: toolView %q: from %q names server %q but no tool", self, view, from, best)
	}
	if best == self {
		return "", "", fmt.Errorf("server %q: toolView %q: from %q mounts the namespace from itself", self, view, from)
	}
	// The process a mount runs on is the target entry's own, or --
	// when the target is an alias -- the entry the alias points at:
	// an alias of a virtual namespace is as processless as the
	// namespace itself, and accepting it would mount a catalogue
	// that can never fill.
	owner := c.MCPServers[best]
	if owner.AliasOf != "" {
		if base, ok := c.MCPServers[owner.AliasOf]; ok {
			owner = base
		}
	}
	if isVirtualEntry(owner) {
		return "", "", fmt.Errorf("server %q: toolView %q: from %q mounts from %q, which is itself a virtual namespace; mount from a server with a process", self, view, from, best)
	}
	return best, tool, nil
}

func validateToolView(server, view string, tv ToolView, canRename bool) error {
	if view == "" {
		return fmt.Errorf("server %q: toolView name must not be empty", server)
	}
	kinds := 0
	for _, set := range []bool{tv.From != "", tv.Command != "", tv.File != ""} {
		if set {
			kinds++
		}
	}
	switch {
	case kinds == 0:
		return fmt.Errorf("server %q: toolView %q: one of from, command or file is required", server, view)
	case kinds > 1:
		return fmt.Errorf("server %q: toolView %q: from, command and file are exclusive; a view renames an aliased tool or names one script", server, view)
	case tv.From != "" && !canRename:
		return fmt.Errorf("server %q: toolView %q: from needs aliasOf on a server with a process; a view renames another server's tools", server, view)
	case tv.From != "" && (len(tv.Args) > 0 || len(tv.InputSchema) > 0 || tv.Timeout != "" || tv.ReadOnly || tv.Destructive != nil):
		return fmt.Errorf("server %q: toolView %q: args, inputSchema, timeout and the behaviour hints apply only to a script-backed view", server, view)
	case tv.File != "" && len(tv.InputSchema) > 0:
		return fmt.Errorf("server %q: toolView %q: inputSchema is generated from the script's @param header; remove the explicit inputSchema", server, view)
	case tv.File != "" && len(tv.Args) > 0:
		return fmt.Errorf("server %q: toolView %q: args apply only to a command-backed view", server, view)
	case tv.ReadOnly && tv.Destructive != nil && *tv.Destructive:
		return fmt.Errorf("server %q: toolView %q: readOnly and destructive cannot both be true", server, view)
	}
	if tv.Command != "" {
		if strings.TrimSpace(tv.Description) == "" {
			return fmt.Errorf("server %q: toolView %q: description is required for a command-backed view; callers choose a tool by it", server, view)
		}
	}
	if tv.Timeout != "" {
		if d, err := time.ParseDuration(tv.Timeout); err != nil || d <= 0 {
			return fmt.Errorf("server %q: toolView %q: timeout %q is not a positive duration", server, view, tv.Timeout)
		}
	}
	if len(tv.InputSchema) > 0 {
		if _, err := schemaval.Compile(tv.InputSchema); err != nil {
			return fmt.Errorf("server %q: toolView %q: inputSchema does not compile: %v", server, view, err)
		}
		var doc struct {
			Properties map[string]json.RawMessage `json:"properties"`
		}
		if err := json.Unmarshal(tv.InputSchema, &doc); err != nil {
			return fmt.Errorf("server %q: toolView %q: inputSchema must be a JSON object: %v", server, view, err)
		}
		pins := make([]string, 0, len(tv.Pin))
		for k := range tv.Pin {
			pins = append(pins, k)
		}
		sort.Strings(pins)
		for _, k := range pins {
			if _, ok := doc.Properties[k]; !ok {
				return fmt.Errorf("server %q: toolView %q: pin %q is not a property of its inputSchema", server, view, k)
			}
		}
	}
	for _, h := range tv.Hide {
		if _, ok := tv.Pin[h]; !ok {
			return fmt.Errorf("server %q: toolView %q: hide lists %q, which is not pinned; hide removes pinned properties", server, view, h)
		}
	}
	return nil
}

// enrichScriptView turns a file-backed view into the tool the daemon
// advertises (#1933 slice 2): the script's @param header becomes its
// inputSchema, its first comment line its default description, and its
// resolved path and parsed placeholders are kept for the call path.
//
// Reading the file here is deliberate. A declaration naming a script that
// does not exist is a configuration error, and resolving it at load time
// means `mcpx doctor` and the daemon agree before any call is attempted.
func (c *Config) enrichScriptView(server, view string, tv ToolView) (ToolView, error) {
	path := tv.File
	if !filepath.IsAbs(path) {
		base := ""
		if f := c.Origin[server]; f != "" {
			base = filepath.Dir(f)
		} else if c.Path != "" {
			base = filepath.Dir(c.Path)
		}
		if base != "" {
			path = filepath.Join(base, path)
		}
	}
	src, err := os.ReadFile(path)
	if err != nil {
		return tv, fmt.Errorf("server %q: toolView %q: cannot read script %q: %w", server, view, tv.File, err)
	}
	rec := recipes.Parse(view, path, string(src))
	tv.Path = path
	tv.Placeholders = rec.Placeholders
	tv.InputSchema = recipes.FormSchema(rec.Placeholders)
	if strings.TrimSpace(tv.Description) == "" {
		tv.Description = strings.TrimSpace(rec.Summary)
	}
	if strings.TrimSpace(tv.Description) == "" {
		tv.Description = "Runs the script " + tv.File + "."
	}
	if len(tv.Pin) > 0 {
		declared := map[string]bool{}
		for _, p := range rec.Placeholders {
			declared[p.Name] = true
		}
		pins := make([]string, 0, len(tv.Pin))
		for k := range tv.Pin {
			pins = append(pins, k)
		}
		sort.Strings(pins)
		for _, k := range pins {
			if !declared[k] {
				return tv, fmt.Errorf("server %q: toolView %q: pin %q is not a @param of the script", server, view, k)
			}
		}
	}
	return tv, nil
}

func concat(lists ...[]string) []string {
	var out []string
	for _, l := range lists {
		out = append(out, l...)
	}
	return out
}

func pickList(near, far []string) []string {
	if len(near) > 0 {
		return near
	}
	return far
}

// ResolveAll returns every enabled server, sorted by name.
//
// Two enabled servers resolving to the same namespace are refused: the
// generated client would declare that namespace twice and no script
// could run (#1649). ResolveAll is the single choke point every load
// path passes through, and it resolves in sorted name order, so the
// first owner named in the error is deterministic.
func (c *Config) ResolveAll() ([]*Resolved, error) {
	names := make([]string, 0, len(c.MCPServers))
	for n, s := range c.MCPServers {
		if s.Mcpx != nil && s.Mcpx.Disabled {
			continue
		}
		names = append(names, n)
	}
	sort.Strings(names)
	out := make([]*Resolved, 0, len(names))
	owners := make(map[string]string, len(names))
	for _, n := range names {
		r, err := c.Resolve(n)
		if err != nil {
			return nil, err
		}
		if first, dup := owners[r.Namespace]; dup {
			return nil, fmt.Errorf("servers %q and %q both resolve to namespace %q; rename one server or set an explicit mcpx.namespace", first, n, r.Namespace)
		}
		owners[r.Namespace] = n
		out = append(out, r)
	}
	return out, nil
}

// SearchPath returns the ordered list of config locations mcpx will try.
func SearchPath() []string {
	wd, err := os.Getwd()
	if err != nil {
		wd = ""
	}
	return SearchPathFrom(wd)
}

// SearchPathFrom is SearchPath for a directory other than this process's.
//
// The daemon needs it to answer "which daemon serves /some/other/project?"
// without chdir, which in a server would be a race against every other
// request. An empty directory means "no project part", leaving only the
// user-level and system files.
func SearchPathFrom(wd string) []string {
	var out []string
	seen := map[string]bool{}
	add := func(p string) {
		// Dedupe: the upward walk passes through $HOME, so the user-level
		// config would otherwise appear twice (once from the walk, once
		// from the home fallback below). A duplicated source changes the
		// daemon key in FingerprintConfig, making a daemon started from one
		// cwd invisible to a CLI run from another. First occurrence wins,
		// preserving nearest-first precedence.
		if p != "" && !seen[p] {
			seen[p] = true
			out = append(out, p)
		}
	}
	// paths.configFile. Read by name because it decides which files the
	// settings are resolved from, so no resolved setting can exist yet.
	if p := os.Getenv("MCPX_CONFIG"); p != "" {
		return []string{p}
	}
	if wd != "" {
		// Walk up from the working directory so a repo-local config wins.
		// `.config/mcpx` comes first at every level: it is the more explicit
		// spelling and nests with other tools' configuration.
		dir := wd
		for {
			add(filepath.Join(dir, ".config", "mcpx", "config.json"))
			add(filepath.Join(dir, ".mcpx.json"))
			add(filepath.Join(dir, ".mcpx", "config.json"))
			add(filepath.Join(dir, ".mcp.json"))
			parent := filepath.Dir(dir)
			if parent == dir {
				break
			}
			dir = parent
		}
	}
	home, _ := os.UserHomeDir()
	if home != "" {
		if xdg := os.Getenv("XDG_CONFIG_HOME"); xdg != "" {
			add(filepath.Join(xdg, "mcpx", "config.json"))
		}
		add(filepath.Join(home, ".config", "mcpx", "config.json"))
		add(filepath.Join(home, ".mcpx.json"))
	}
	add("/etc/mcpx/config.json")
	return out
}

// Load merges every config on the search path, nearest first.
//
// Merging rather than taking the first file is what lets a project *add* a
// server. First-file-wins meant a repo-local config hid every user-level
// server, so adding one server for one repository required copying the whole
// file and keeping the copy current.
//
// A nearer file wins per server name and may set "disabled": true to drop one
// it inherited. Top-level scalars and defaults follow the same rule. An
// explicit --config is used alone, because naming a file means meaning it.
func Load(explicit string) (*Config, error) {
	wd, err := os.Getwd()
	if err != nil {
		wd = ""
	}
	return LoadFrom(explicit, wd)
}

// LoadFrom is Load for a directory other than this process's, so one daemon
// can resolve configuration on behalf of a caller sitting somewhere else.
func LoadFrom(explicit, wd string) (*Config, error) {
	if explicit != "" {
		b, err := os.ReadFile(explicit)
		if err != nil {
			return nil, fmt.Errorf("read config %s: %w", explicit, err)
		}
		c, err := parse(b)
		if err != nil {
			return nil, fmt.Errorf("parse config %s: %w", explicit, err)
		}
		c.Path = explicit
		c.Sources = []string{explicit}
		c.ignoredIn(explicit)
		c.Origin = originsOf(c, explicit)
		return c, nil
	}

	chain, chainInfo, cerr := ResolveChainFrom(wd)
	if cerr != nil {
		return nil, cerr
	}
	merged := &Config{MCPServers: map[string]*Server{}, Origin: map[string]string{}, Chain: chainInfo}
	for _, p := range chain {
		b, err := os.ReadFile(p)
		if err != nil {
			continue
		}
		c, err := parse(b)
		if err != nil {
			return nil, fmt.Errorf("parse config %s: %w", p, err)
		}
		if merged.Path == "" {
			merged.Path = p
		}
		merged.Sources = append(merged.Sources, p)
		c.ignoredIn(p)
		merged.Ignored = append(merged.Ignored, c.Ignored...)
		mergeInto(merged, c, p)
	}
	return merged, nil
}

// mergeInto folds a farther config into a nearer one. Only unset fields are
// taken, so nearer always wins without needing to know which fields exist.
func mergeInto(near, far *Config, farPath string) {
	for name, s := range far.MCPServers {
		if existing, taken := near.MCPServers[name]; taken {
			// The nearer file's server definition wins, as for
			// every other field -- but argument rules are the one
			// exception, by their own guarantee (#1986): rules
			// only tighten, so a nearer file that repeats a server
			// without restating its rules must not silently drop
			// the farther file's. Compose them into the surviving
			// definition, as mergeExtras does for the pool block.
			if s.Mcpx != nil && len(s.Mcpx.ArgumentRules) > 0 {
				if existing.Mcpx == nil {
					existing.Mcpx = &Extras{}
				}
				existing.Mcpx.ArgumentRules = mergeArgumentRules(existing.Mcpx.ArgumentRules, s.Mcpx.ArgumentRules)
			}
			continue
		}
		near.MCPServers[name] = s
		near.Origin[name] = farPath
	}
	if near.SocketPath == "" {
		near.SocketPath = far.SocketPath
	}
	if near.Runtime == "" {
		near.Runtime = far.Runtime
	}
	near.Permissions = pick(near.Permissions, far.Permissions)
	// Script lines layer rather than merge: the whole point is that a nearer
	// file can say "mine, then whatever I inherited".
	near.scriptLayers = append(near.scriptLayers, far.Script)
	near.Logging.Format = pick(near.Logging.Format, far.Logging.Format)
	near.Logging.Level = pick(near.Logging.Level, far.Logging.Level)
	near.Logging.Source = pick(near.Logging.Source, far.Logging.Source)
	near.Logging.Dir = pick(near.Logging.Dir, far.Logging.Dir)
	near.Logging.Include = pick(near.Logging.Include, far.Logging.Include)
	near.Pool = mergeExtras(near.Pool, far.Pool)
}

// mergeExtras takes each unset field from the farther defaults.
func mergeExtras(near, far Extras) Extras {
	near.Sharing = pick(near.Sharing, far.Sharing)
	near.Scope = pick(near.Scope, far.Scope)
	near.Max = pick(near.Max, far.Max)
	near.Min = pick(near.Min, far.Min)
	near.IdleTimeout = pick(near.IdleTimeout, far.IdleTimeout)
	near.CallTimeout = pick(near.CallTimeout, far.CallTimeout)
	near.StartTimeout = pick(near.StartTimeout, far.StartTimeout)
	near.Namespace = pick(near.Namespace, far.Namespace)
	near.WritePolicy = pick(near.WritePolicy, far.WritePolicy)
	// Declarations accumulate across layered files, as
	// ExtraIncludeTools does: a nearer file adds its servers' tools
	// to the farther file's list rather than replacing it (#6116).
	near.ReadOnlyTools = concat(far.ReadOnlyTools, near.ReadOnlyTools)
	near.Description = pick(near.Description, far.Description)
	near.Prelude = pick(near.Prelude, far.Prelude)
	if len(near.Tools) == 0 {
		near.Tools = far.Tools
	}
	if len(near.ExcludeTools) == 0 {
		near.ExcludeTools = far.ExcludeTools
	}
	if len(near.RequiresSecrets) == 0 {
		near.RequiresSecrets = far.RequiresSecrets
	}
	if len(near.RequiresServers) == 0 {
		near.RequiresServers = far.RequiresServers
	}
	if len(near.Preconditions) == 0 {
		near.Preconditions = far.Preconditions
	}
	if len(near.Tags) == 0 {
		near.Tags = far.Tags
	}
	if len(near.ToolTags) == 0 {
		near.ToolTags = far.ToolTags
	}
	// Appending is the point of the field, across files as within one.
	near.ExtraIncludeTools = concat(far.ExtraIncludeTools, near.ExtraIncludeTools)
	// Rules only tighten (#1986): a farther file's argument rules
	// survive into the nearer config, and a key both files use
	// composes with allOf rather than being replaced.
	near.ArgumentRules = mergeArgumentRules(near.ArgumentRules, far.ArgumentRules)
	if near.Supervised == nil {
		near.Supervised = far.Supervised
	}
	return near
}

// mergeToolTags overlays near (the server's own) per-tool tags on far
// (pool defaults): a tool named in both keeps the near list, matching how
// the scalar Extras fields resolve.
func mergeToolTags(far, near map[string][]string) map[string][]string {
	if len(far) == 0 {
		return near
	}
	if len(near) == 0 {
		return far
	}
	out := make(map[string][]string, len(far)+len(near))
	for k, v := range far {
		out[k] = v
	}
	for k, v := range near {
		out[k] = v
	}
	return out
}

func originsOf(c *Config, path string) map[string]string {
	out := map[string]string{}
	for name := range c.MCPServers {
		out[name] = path
	}
	return out
}

func parse(b []byte) (*Config, error) {
	c := &Config{}
	stripped := stripComments(b)
	// UseNumber: a tool view's pin (#1933) is forwarded verbatim on
	// every call through the view, and the caller cannot override it.
	// Decoding an integer pin past the exact float64 range through
	// float64 would silently forward a different value on every call
	// (9007199254740993 would arrive as 9007199254740992), so numbers
	// in free-form values stay exact.
	dec := json.NewDecoder(bytes.NewReader(stripped))
	dec.UseNumber()
	if err := dec.Decode(c); err != nil {
		return nil, err
	}
	// A single Decode stops at the end of the first document, so
	// trailing garbage or a concatenated second document would be
	// silently dropped -- and checkKeys, whose own Unmarshal fails on
	// the same bytes, assumes this decode validated the whole file.
	// Require EOF instead (Codex, PR #2976).
	if err := dec.Decode(&struct{}{}); err != io.EOF {
		return nil, fmt.Errorf("config has data after the first JSON document")
	}
	if err := checkKeys(stripped, c); err != nil {
		return nil, err
	}
	if c.MCPServers == nil {
		c.MCPServers = map[string]*Server{}
	}
	for name, s := range c.MCPServers {
		s.Name = name
		// A server with only script-backed tool views has no process of
		// its own, so its toolViews stand in for the process definition.
		scripted := s.Mcpx != nil && len(s.Mcpx.ToolViews) > 0
		if s.Command == "" && s.URL == "" && s.AliasOf == "" && !scripted {
			return nil, fmt.Errorf("server %q: needs command, url, aliasOf or toolViews", name)
		}
		if s.URL != "" && s.Transport == "" {
			if strings.HasPrefix(s.URL, "unix://") {
				s.Transport = "unix"
			} else {
				s.Transport = "http"
			}
		}
		// Phase 3 of #1384 (#9963): supervised stdio is the default.
		// Materialize it here, at file load, so every consumer of a
		// parsed config (daemon, CLI, settings views) sees the same
		// resolved value and an explicit "supervised": false remains
		// the one opt-out into the legacy direct-spawn path. The
		// default was paused between #11343 and the #9963 restore
		// because the supervisor socket was keyed by server name
		// alone (a second scoped instance was refused by the first
		// one's supervisor) and supervisors outlived `mcpx stop`;
		// sockets are now keyed per instance and stop reaps them.
		if s.Command != "" {
			if s.Mcpx == nil {
				s.Mcpx = &Extras{}
			}
			if s.Mcpx.Supervised == nil {
				tr := true
				s.Mcpx.Supervised = &tr
			}
		}
	}
	return c, nil
}

// StripJSONC removes JSONC comments, string-literal aware. Exported so that
// anything else reading the same files parses them the same way; a file that
// loads here and fails elsewhere is the worst kind of inconsistency.
// stripComments removes // and /* */ comments so JSONC configs load. It is
// string-literal aware.
func StripJSONC(b []byte) []byte { return stripComments(b) }

func stripComments(b []byte) []byte {
	var out strings.Builder
	out.Grow(len(b))
	inStr, inLine, inBlock, esc := false, false, false, false
	for i := 0; i < len(b); i++ {
		c := b[i]
		switch {
		case inLine:
			if c == '\n' {
				inLine = false
				out.WriteByte(c)
			}
		case inBlock:
			if c == '*' && i+1 < len(b) && b[i+1] == '/' {
				inBlock = false
				i++
			}
		case inStr:
			out.WriteByte(c)
			if esc {
				esc = false
			} else if c == '\\' {
				esc = true
			} else if c == '"' {
				inStr = false
			}
		default:
			if c == '"' {
				inStr = true
				out.WriteByte(c)
			} else if c == '/' && i+1 < len(b) && b[i+1] == '/' {
				inLine = true
				i++
			} else if c == '/' && i+1 < len(b) && b[i+1] == '*' {
				inBlock = true
				i++
			} else {
				out.WriteByte(c)
			}
		}
	}
	return []byte(out.String())
}

func scopeList() string {
	names := make([]string, 0, len(ValidScopes))
	for _, v := range ValidScopes {
		names = append(names, string(v))
	}
	return strings.Join(names, ", ")
}

// boolOr returns the first set pointer, else the fallback.
func boolOr(vals ...any) bool {
	for _, v := range vals {
		switch x := v.(type) {
		case *bool:
			if x != nil {
				return *x
			}
		case bool:
			return x
		}
	}
	return true
}

// Profile decides which servers a request covers.
type Profile struct {
	// Names selected with --profile. Empty means "whatever is default".
	Names []string
	// SkipDefault drops servers that would be included by default, leaving
	// only those matching Names.
	SkipDefault bool
	// All includes every configured server regardless.
	All bool
}

// Includes reports whether a server is covered.
//
// With no profile requested, a server is included when it is default-on. With
// profiles requested, a server is included when it belongs to one of them, and
// additionally when it is default-on unless --skip-default says otherwise. So
// `--profile web` adds the web servers to the usual set, and
// `--profile web --skip-default` narrows to exactly the web servers.
func (p Profile) Includes(r *Resolved) bool {
	if p.All {
		return true
	}
	if len(p.Names) > 0 {
		for _, want := range p.Names {
			for _, has := range r.Profiles {
				if strings.EqualFold(want, has) {
					return true
				}
			}
		}
		if p.SkipDefault {
			return false
		}
	}
	return r.Default
}
