// Package runner executes agent-authored TypeScript against the generated
// mcpx client.
//
// The design choice that matters here: the client module is written to a real
// file on disk and imported with a relative path. lootbox imported its client
// over HTTP with `deno run --reload`, which forced a re-download and a full
// type check of the module graph on every single execution and cost ~10s per
// script. A local file lets the runtime's own module cache do its job, so the
// same work takes tens of milliseconds.
package runner

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"sort"

	"github.com/developing-today/code/pkgs/mcpx/internal/cache"
	"github.com/developing-today/code/pkgs/mcpx/internal/codegen"
	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/launcher"
	"github.com/developing-today/code/pkgs/mcpx/internal/logging"
	"github.com/developing-today/code/pkgs/mcpx/internal/preflight"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"
)

// Options configure one script execution.
type Options struct {
	// Source is the TypeScript to run. Exactly one of Source or File.
	Source string
	// SourceName is the name of the file Source was rendered from,
	// when the caller rendered a declared file's body itself (a
	// script-backed tool view, #1933 slice 2). It is language
	// evidence only -- the runner executes Source, never a file by
	// this name -- so a .py declaration with no shebang is Python
	// even though its rendered body arrives as text.
	SourceName string
	// File is a path to a script. Its directory is used as the working dir.
	File string
	// ClientSource is the generated client module of the default target,
	// TypeScript. It is installed as mcpx-client.ts, unless the script's
	// language selects another target from Clients (#1917 Phase 2).
	ClientSource string
	// Clients are the generated clients for script languages other than
	// the default target, keyed by internal/codegen language name. A run
	// whose script language has an entry here installs that entry's module
	// and ambient declarations under that language's file names, instead
	// of ClientSource/GlobalsSource. Today "python" is the only such
	// language; the next one is an entry here plus a caller that renders
	// it, not a branch in the runner.
	Clients map[string]Client
	// WorkDir holds the generated client; defaults to a per-session temp dir.
	WorkDir string
	// WorkRoot is where the runner keeps one directory per distinct client,
	// named for the hash of its contents.
	//
	// Sharing a single directory between every run was wrong twice: two
	// projects overwrote each other's generated client, so a script was
	// type-checked and run against another project's catalogue, and the
	// runtime's check cache was invalidated every time the catalogue
	// changed. Content addressing fixes both -- same catalogue, same
	// directory, and two different ones never meet.
	//
	// Ignored when WorkDir is set.
	WorkRoot string
	// Runtime is "auto", a kind (deno, bun, node), a name declared in
	// Setup.Runtimes, or a path or binary name whose basename is a kind.
	Runtime string
	// Language is the explicit script-language selection for this run
	// (script.language / --language / ExecOptions.language): auto,
	// typescript, javascript, python or roc. Empty means auto. It decides the
	// language -- and so which generated client is installed -- when no
	// shebang or configured interpreter dispatch decides first (#1917).
	Language string
	// Setup carries the configured runtimes, auto-detection order and
	// permission profiles. The zero value means the built-ins.
	Setup Setup
	// Timeout bounds execution; 0 means no limit.
	Timeout time.Duration
	// Env adds environment variables.
	Env map[string]string
	// Args are passed through to the script.
	Args []string
	// Prelude is prepended to an inline Source snippet. The CLI builds it so
	// every namespace is in scope as a bare identifier as well as via `tools`.
	Prelude string
	// Dir is the working directory for the script. Empty inherits the caller's.
	Dir string
	// Log renders structured records the script emits. When nil, the script's
	// stderr is forwarded unchanged.
	Log *logging.Writer
	// Enrich adds ambient context to every record.
	Enrich map[string]any
	// CollectLogs receives each parsed record, for `run --json`.
	CollectLogs func(logging.Record)
	// OnResult receives values a script streamed with emit().
	OnResult func(logging.Streamed)

	// OnFinal fires when the generated client reports the snippet's
	// final top-level expression (CODE-19): Run rewrites an inline
	// source whose last statement is an expression so the client
	// captures its value, and the record arrives here kept apart
	// from stdout and from result()/emit() values. Nil drops it,
	// like OnResult.
	OnFinal func(logging.Streamed)
	// OnArtifact receives files a script registered with artifact().
	OnArtifact func(logging.Artifacted)
	// OnWarning receives each non-fatal preflight diagnostic, in order,
	// as the runner produces it. The same text still goes to Stderr; a
	// caller that captures Stderr and only surfaces it on a non-zero
	// exit (the daemon's exec buffer) uses this to deliver the
	// diagnostic through its own result and stream even when the run
	// succeeds, where a stderr-only caller never saw it (Codex review,
	// PR #6111).
	OnWarning func(string)
	// Export names the function to call instead of the default export.
	Export string
	// Permissions is the sandbox setting; empty means wide open.
	Permissions string
	// Interpreter is the script.interpreter setting: a command line that
	// runs the script instead of a JavaScript runtime, when the script
	// does not name its own interpreter with a shebang. See dispatch.go
	// for the full order.
	Interpreter string
	// CwdPolicy is the script.cwd setting: caller, script, config or
	// workdir. Empty means caller.
	CwdPolicy string
	// ConfigDir is the directory holding the configuration in force,
	// for CwdPolicy "config". Empty makes that policy an explicit error.
	ConfigDir string
	// GlobalsSource is the ambient declaration file written beside the client.
	GlobalsSource string
	// CaptureConsole mirrors console output into the record stream.
	CaptureConsole bool
	// Deps is the script's resolved dependency set (#1913), materialised
	// into the workdir before the run. Nil means no set was resolved and
	// the run behaves exactly as it did before the chain existed.
	Deps *Deps
	// Phases are lines injected at named points in the generated launcher.
	// Every point a user might want is named, because a launcher that is
	// half-configurable invites forking it.
	Phases Phases
	// Launcher replaces the generated shim. Empty means the built-in
	// template; LauncherNone means run the script with no shim at all.
	Launcher string
	// LauncherName is where Launcher came from, for error messages.
	LauncherName string
	// AllowRepeat names placeholders permitted to resolve more than once.
	AllowRepeat []string
	// PlaceholderFiles declare additional @names a launcher may use.
	PlaceholderFiles []string
	// TypeCheck checks the program before running it: "syntax" asks the
	// selected runtime's parser only, "types" and "strict" resolve
	// imports and check types under Deno.
	TypeCheck string
	// TypeCheckOnError selects how a failed checker affects execution.
	TypeCheckOnError string
	// TypeCheckOnUnsupported selects what to do when the runtime cannot check.
	TypeCheckOnUnsupported string
	// TypeCheckDefaulted says the check is on only because a
	// per-command default switched it on, not because anybody asked:
	// the Deno-only notice is suppressed then (#1868 point 4). The
	// zero value is deliberate -- a caller that names a mode in
	// Options asked for the check.
	TypeCheckDefaulted bool
	// CheckJs suppresses the type check for JavaScript entries when
	// false (#1911 slice 2). True (the default) checks // @ts-check
	// regions and their .d.ts declarations in types/strict mode.
	CheckJs bool
	// Compile is off, auto or always. Compiled output is stored in the
	// existing WorkRoot directory for this client/dependency catalogue.
	Compile string
	// TypeCheckTimeout bounds that check.
	TypeCheckTimeout time.Duration
	// Imports selects the preflight import-graph stage: "off" or "report"
	// (script.imports). Empty means the stage does not run, as with
	// TypeCheck; the CLI resolves the registry default into it.
	Imports string
	// ImportsOnDynamic selects what a computed dynamic import does:
	// "warn", "fail" or "ignore" (script.importsOnDynamic).
	ImportsOnDynamic string
	// ImportsOnMissing controls unresolved package handling.
	ImportsOnMissing string
	// ImportsCrossProject controls whether foreign manifests stay isolated.
	ImportsCrossProject string
	// ImportsNetwork controls registry lookups for undeclared packages.
	ImportsNetwork string
	// ImportsTimeout bounds the graph computation.
	ImportsTimeout time.Duration
	// Devshell selects the environment the script process runs inside
	// (script.devshell): "" or "host" runs the runtime directly, and
	// "flake:<ref>" wraps the spawn in `nix develop <ref> -c`. The CLI
	// resolves the registry default into it.
	Devshell       string
	Stdout, Stderr interface{ Write([]byte) (int, error) }
	// Stdin is what the script reads. Nil inherits the caller's, which is
	// right for a terminal and wrong for a daemon: a script run on somebody
	// else's behalf must not be able to read the daemon's standard input.
	Stdin io.Reader
	// Placeholders are values a caller supplied for @names a launcher
	// template refers to. They lose to the built-in fills, which name the
	// machinery the launcher cannot work without.
	Placeholders map[string]string
}

// Phases are the injection points in a file script's launcher, in the order
// they run.
type Phases struct {
	// Before runs first, ahead of even the globals being installed.
	Before []string
	// Prefix runs after the standard surface is installed and before the
	// module is imported, so it can patch what the script will see.
	Prefix []string
	// OnSuccess runs when the entry point returns, with result.value set.
	OnSuccess []string
	// OnError runs when it throws, with result.error set. The error is
	// re-thrown afterwards; this is a hook, not a handler.
	OnError []string
	// Suffix runs in a finally, on both paths.
	Suffix []string
}

// Empty reports whether any phase carries lines.
func (p Phases) Empty() bool {
	return len(p.Before) == 0 && len(p.Prefix) == 0 &&
		len(p.OnSuccess) == 0 && len(p.OnError) == 0 && len(p.Suffix) == 0
}

// Client is one generated client: the module a run of that language imports,
// and the ambient declarations written beside it. Which file names they take
// is the language's (internal/codegen Language), not the caller's.
type Client struct {
	Module  string
	Globals string
}

// Result reports how a script run finished.
type Result struct {
	ExitCode int
	Duration time.Duration
	Runtime  string
	Script   string
	Client   string
	TimedOut bool
	// Notice is set on a dispatched (non-JavaScript) run: the one
	// statement of what the run does not have (a generated client,
	// enforced permission profiles). See dispatch.go.
	Notice string
	// Stdout is captured only when Options.Stdout is nil.
	Stdout string
}

const clientFileName = "mcpx-client.ts"

// warnSink is where preflight warnings go: the caller's configured
// diagnostic writer (execsvc installs a buffer there, so daemon callers
// receive the warnings with the result), or the process's stderr for a
// direct CLI run. Writing to os.Stderr unconditionally sent daemon
// warnings to the daemon's own log, where the caller never saw them.
func warnSink(opts Options) io.Writer {
	if opts.Stderr != nil {
		return opts.Stderr
	}
	return os.Stderr
}

// reportWarning emits one non-fatal preflight diagnostic: to the
// caller's diagnostic writer, and to OnWarning when one is installed.
// A service that captures Stderr and only reads it on a non-zero exit
// (execsvc) delivers the first write nowhere on success, so the
// callback is how a `checkOnError=warn` diagnostic reaches a remote
// caller whose script otherwise runs fine (Codex review, PR #6111).
func reportWarning(opts Options, w preflight.Problem) {
	msg := w.String()
	_, _ = fmt.Fprintln(warnSink(opts), "mcpx:", msg)
	if opts.OnWarning != nil {
		opts.OnWarning(msg)
	}
}

// workDirKeyMaterial is the WorkRoot directory key's input: the
// runtime kind, the client source, and the dependency set's
// fingerprint. For Deno the generated deno.json also carries the
// project's own configuration (see materialiseDeps), which the dep
// fingerprint does not cover, so its identity joins the key -- two
// projects with identical payloads would otherwise share one workdir
// and overwrite each other's config (Codex review, PR #2589).
// installEnvIdentity identifies the parts of a run's environment that
// change what an installer puts on disk: NODE_ENV (npm omits dev
// dependencies under production) and the NPM_CONFIG_* family (omit,
// include, registry and friends). Two runs whose dependency payloads
// are identical but whose installation environments differ produce
// different installed trees, so the identity joins the workdir key
// and the install markers: sharing one tree made a development run
// reuse a production install that had never laid its dev dependencies
// down (Codex review, PR #2589).
func installEnvIdentity(env map[string]string, npmrc []byte) string {
	var keys []string
	seen := map[string]bool{}
	add := func(k string) {
		if !seen[k] {
			keys = append(keys, k)
			seen[k] = true
		}
	}
	for k := range env {
		if k == "NODE_ENV" || strings.HasPrefix(k, "NPM_CONFIG_") {
			add(k)
		}
	}
	// The installer inherits the process environment too (installEnv
	// hands it os.Environ overlaid with the run env), so an inherited
	// NODE_ENV or NPM_CONFIG_* value changes the installed tree even
	// when the caller supplied no override for it.
	for _, kv := range os.Environ() {
		k, _, _ := strings.Cut(kv, "=")
		if k == "NODE_ENV" || strings.HasPrefix(k, "NPM_CONFIG_") {
			add(k)
		}
	}
	// A transported .npmrc may interpolate arbitrary environment
	// variables (${VAR} in npmrc values: omit=${DEPS_OMIT} and
	// friends), which makes those variables installation-affecting
	// too: two runs differing only in a referenced variable produce
	// different installed trees and must not share an installation
	// identity (Codex review, PR #2589). The effective value is the
	// run env's override when present, else the process env's, which
	// is exactly the environment installEnv hands the installer.
	for _, name := range npmrcReferencedVars(npmrc) {
		if !seen[name] {
			keys = append(keys, name)
			seen[name] = true
		}
	}
	if len(keys) == 0 {
		return ""
	}
	sort.Strings(keys)
	var b strings.Builder
	for _, k := range keys {
		v, ok := env[k]
		if !ok {
			v = os.Getenv(k)
		}
		b.WriteString(k + "=" + v + "\x00")
	}
	return b.String()
}

// npmrcReferencedVars returns the variable names an .npmrc body
// interpolates, in ${VAR} (optionally ${VAR:-default} and similar)
// form -- the form npm documents for .npmrc values.
func npmrcReferencedVars(npmrc []byte) []string {
	var names []string
	seen := map[string]bool{}
	text := string(npmrc)
	for i := 0; i+1 < len(text); i++ {
		if text[i] != '$' || text[i+1] != '{' {
			continue
		}
		j := i + 2
		start := j
		for j < len(text) && (text[j] == '_' || ('A' <= text[j] && text[j] <= 'Z') || ('a' <= text[j] && text[j] <= 'z') || ('0' <= text[j] && text[j] <= '9')) {
			j++
		}
		if j == start {
			continue
		}
		name := text[start:j]
		if c := name[0]; c != '_' && ('A' > c || c > 'Z') && ('a' > c || c > 'z') {
			continue
		}
		if !seen[name] {
			seen[name] = true
			names = append(names, name)
		}
		i = j - 1
	}
	return names
}

func workDirKeyMaterial(kind string, opts Options) string {
	material := kind + "\x00" + opts.ClientSource + "\x00" + opts.Deps.fingerprint()
	var npmrc []byte
	if opts.Deps != nil {
		npmrc = opts.Deps.NPMRC
	}
	if id := installEnvIdentity(opts.Env, npmrc); id != "" {
		material += "\x00env:" + id
	}
	if kind == KindDeno && opts.Deps != nil {
		material += "\x00" + projectDenoConfigIdentity(depsProjectDir(opts))
	}
	if opts.Deps != nil {
		base := opts.Deps.ManifestDir
		if base == "" {
			base = depsProjectDir(opts)
		}
		if id := localDepsIdentity(opts.Deps, base); id != "" {
			material += "\x00" + id
		}
	}
	return material
}

// evidenceFile names the file whose extension may speak for the
// script's language: the execution target when there is one, else the
// file Source was rendered from.
func (o Options) evidenceFile() string {
	if o.File != "" {
		return o.File
	}
	return o.SourceName
}

// Run generates the client, writes the script and executes it.
// wrapDevshell applies the script.devshell setting to a spawn: "host"
// (or empty) is the runtime command unchanged; "flake:<ref>" prefixes
// `nix develop <ref> -c` so the runtime resolves inside the flake's
// devshell. The environment the caller built is inherited by nix
// develop unchanged, so MCPX_* values and script.env survive, with the
// devshell's PATH taking precedence inside. A missing nix or an
// unknown value is a loud error naming the setting — never a silent
// host fallback.
// devshellIsFlake reports whether the setting selects a flake devshell.
func devshellIsFlake(devshell string) bool {
	return strings.HasPrefix(devshell, "flake:")
}

// devshellSpawnName picks the command a spawn should invoke. Under a
// flake devshell the shell owns command resolution, so the unresolved
// invocation name is what must reach `nix develop -c`: handing it the
// host-resolved absolute path would run the host's runtime version
// inside the shell, defeating the pin (Codex review, PR #8381). On the
// host the resolved binary is used exactly as before.
func devshellSpawnName(devshell, bin, invoke string) string {
	if devshellIsFlake(devshell) && invoke != "" {
		return invoke
	}
	return bin
}

func wrapDevshell(devshell, bin string, args []string, lookPath func(string) (string, error)) (string, []string, error) {
	switch {
	case devshell == "" || devshell == "host":
		return bin, args, nil
	case strings.HasPrefix(devshell, "flake:"):
		ref := strings.TrimPrefix(devshell, "flake:")
		if ref == "" {
			return "", nil, fmt.Errorf("script.devshell %q: the flake reference is empty", devshell)
		}
		nix, err := lookPath("nix")
		if err != nil {
			return "", nil, fmt.Errorf("script.devshell %q requires nix on PATH: %w", devshell, err)
		}
		return nix, append([]string{"develop", ref, "-c", bin}, args...), nil
	default:
		return "", nil, fmt.Errorf("script.devshell %q: want \"host\" or \"flake:<ref>\"", devshell)
	}
}

func Run(ctx context.Context, opts Options) (*Result, error) {
	if opts.Source == "" && opts.File == "" {
		return nil, errors.New("runner: need Source or File")
	}
	if _, lerr := NormalizeLanguage(opts.Language); lerr != nil {
		return nil, lerr
	}
	// Dispatch ranks 1-2 (#2167): a shebang or a configured interpreter
	// runs the script under that interpreter, before any JavaScript
	// runtime is considered. Rank 3 (the script's language, #1917 Phase 2)
	// runs a Python file under the machine's Python and installs the
	// Python client; rank 4 is everything below, unchanged.
	var jsEnv jsChoice
	if d, js, derr := decideDispatch(opts); derr != nil {
		return nil, derr
	} else if d != nil {
		// A Python interpreter makes this a harnessed run: the generated
		// Python client is installed beside the script (#1917 Phase 2).
		// Every other interpreter stays a raw dispatch, which has no
		// client to install and says so.
		harnessClient(opts, d)
		return runDispatched(ctx, opts, d)
	} else if js.runtime != "" {
		// A JavaScript shebang chose this runtime (rank 1); the harness
		// below runs under it instead of the configured preference.
		// The env(1) wrapper's environment changes ride along, so the
		// harness path honours what the raw path preserves.
		opts.Runtime = js.runtime
		jsEnv = js
	} else if lang := EffectiveScriptLanguage(opts.evidenceFile(), opts.Source, opts.Language); lang == codegen.Python.Name || lang == codegen.Roc.Name {
		// Rank 3: nothing named an interpreter and the script is Python
		// by extension, so the run is a Python harness run rather than a
		// TypeScript one. Installing the client is the difference from a
		// raw dispatch: `import mcpx_client` works, and the script's own
		// top-level code is the program.
		var d *dispatch
		var derr error
		if lang == codegen.Roc.Name {
			d, derr = rocDispatch(opts)
		} else {
			d, derr = pythonDispatch(opts)
		}
		if derr != nil {
			return nil, derr
		}
		harnessClient(opts, d)
		return runDispatched(ctx, opts, d)
	}
	var rt *Runtime
	var err error
	if opts.Compile == "auto" || opts.Compile == "always" {
		rt, err = ResolveForCompile(opts.Runtime, opts.Permissions, opts.Setup)
	} else {
		rt, err = Resolve(opts.Runtime, opts.Permissions, opts.Setup)
	}
	if err != nil {
		// A JavaScript shebang's runtime is looked up against the PATH
		// the shebang establishes, below, once the run's directory is
		// known. Rejecting here searched mcpx's inherited PATH instead,
		// so `#!/usr/bin/env -S PATH=/project/node/bin node` failed
		// before the shebang's own PATH was ever consulted (#2611
		// review). The later block fills in Bin, and reports a runtime
		// that is missing from both.
		if jsEnv.runtime == "" {
			// A flake devshell may provide a runtime the host lacks:
			// defer the lookup to the shell the same way the shebang
			// case below defers it, so the run reaches the spawn and
			// the shell's pinned runtime is what executes (Codex
			// review, PR #8381). Only an explicit kind name can be
			// deferred; auto order has no single name to hand the
			// shell, so its error stands.
			if !devshellIsFlake(opts.Devshell) {
				return nil, err
			}
			rt, err = ResolveDeferred(opts.Runtime, opts.Permissions, opts.Setup)
			if err != nil {
				return nil, err
			}
		} else {
			rt, err = ResolveDeferred(jsEnv.runtime, opts.Permissions, opts.Setup)
			if err != nil {
				return nil, err
			}
		}
	}

	workDir := opts.WorkDir
	cleanup := func() {}
	switch {
	case workDir != "":
		if err := os.MkdirAll(workDir, 0o700); err != nil {
			return nil, err
		}
	case opts.WorkRoot != "":
		// The key hashes the runtime kind and the dependency set's
		// fingerprint beside the client source: runs sharing a client
		// but resolving different packages get different directories,
		// so materialised package.json / deno.json / lockfiles /
		// node_modules from one set can never leak into another set's
		// run -- or into a run with no set at all (Codex review,
		// PR #2589). The runtime belongs in the key because Node and
		// Bun payloads can be identical while carrying separate npm
		// and Bun lockfiles: sharing one directory would let a later
		// Node install delete a live Bun run's dependencies (Codex
		// review, PR #2589, ace6c3609 round).
		sum := sha256.Sum256([]byte(workDirKeyMaterial(rt.Kind, opts)))
		workDir = filepath.Join(opts.WorkRoot, hex.EncodeToString(sum[:])[:16])
		if err := os.MkdirAll(workDir, 0o700); err != nil {
			return nil, err
		}
		pruneWorkDirs(opts.WorkRoot, workDir)
		// Lease the workdir while this run uses it, so another run's
		// pruning cannot delete it from under a live exec (#1908).
		if lease, lerr := cache.Acquire(workDir); lerr == nil {
			cleanup = lease.Release
		}
	default:
		d, err := os.MkdirTemp("", "mcpx-run-")
		if err != nil {
			return nil, err
		}
		workDir = d
		cleanup = func() { _ = os.RemoveAll(d) }
	}
	// Called through the variable, not captured by value: the script block
	// below extends cleanup, and `defer cleanup()` would have deferred the
	// function as it stood here -- which is why every generated program was
	// left behind in a shared working directory.
	defer func() { cleanup() }()

	clientPath := filepath.Join(workDir, clientFileName)
	if err := writeIfChanged(clientPath, opts.ClientSource); err != nil {
		return nil, err
	}
	if opts.GlobalsSource != "" {
		// Best effort: an editor convenience should never fail a run.
		_ = writeIfChanged(filepath.Join(workDir, GlobalsFileName), opts.GlobalsSource)
	}

	scriptPath := opts.File
	if scriptPath == "" {
		// Named for its own contents, which does three things at once: two
		// concurrent runs never write the same path unless they are running
		// the same program, the same program run twice reuses the path and
		// so hits the runtime's type-check cache, and a different program
		// cannot be mistaken for it.
		source := opts.Source
		if opts.Export == "" && strings.TrimSpace(opts.Launcher) != LauncherNone && opts.Log != nil && opts.OnFinal != nil && strings.Contains(opts.ClientSource, "__mcpxFinal") && launcherInstallsCaptureGlobal(opts) {
			// CODE-19: a snippet's final top-level expression is
			// its result; rewrite it to report through the client
			// (whose capture global exists only when the client
			// carries it). With no launcher shim there are no
			// globals at all, so bare-runtime runs keep their
			// source too. The rewrite also requires a consumer:
			// records are demultiplexed only when a Log writer
			// is set, and a caller without an OnFinal handler
			// (saved-recipe and resolve executions, for one)
			// would leak the record into its stderr and lose
			// the answer, so those sources run as written. A
			// selected named export is an entry
			// point with its own result rule, like the default
			// export the transform itself abstains on. The
			// transform abstains on anything it cannot classify,
			// leaving the source as written.
			source, _ = rewriteFinalExpression(source)
		}
		src := opts.Prelude + source
		sum := sha256.Sum256([]byte(src))
		scriptPath = filepath.Join(workDir, "script-"+hex.EncodeToString(sum[:])[:16]+".ts")
		// Written only when absent or different, so a concurrent run of the
		// same program does not rewrite the file underneath it.
		if err := writeIfChanged(scriptPath, src); err != nil {
			return nil, err
		}
		// Kept, not deleted: it is the cache entry. Bounded instead.
		prunePrograms(workDir, scriptPath)
		if lease, lerr := cache.Acquire(scriptPath); lerr == nil {
			defer lease.Release()
		}
	} else {
		abs, err := filepath.Abs(scriptPath)
		if err != nil {
			return nil, err
		}
		scriptPath = abs
		// A file script imports the client from the same directory, so place a
		// copy next to it. This keeps `import { tools } from "./mcpx-client.ts"`
		// working for hand-written scripts too.
		sideCar := filepath.Join(filepath.Dir(scriptPath), clientFileName)
		if err := writeIfChanged(sideCar, opts.ClientSource); err != nil {
			return nil, fmt.Errorf("write client next to script: %w", err)
		}
		if opts.GlobalsSource != "" {
			_ = writeIfChanged(filepath.Join(filepath.Dir(scriptPath), GlobalsFileName), opts.GlobalsSource)
		}
		clientPath = sideCar
	}

	// The run timeout bounds the whole run, dependency installs
	// included: a stalled npm ci, bun install or directory-lock wait
	// on the caller's context alone would outlive opts.Timeout,
	// which was applied only to the script itself (CodeRabbit
	// review, PR #2589). The context is created here, before the
	// dependency block, and the script run reuses it.
	runCtx := ctx
	var cancel context.CancelFunc
	if opts.Timeout > 0 {
		runCtx, cancel = context.WithTimeout(ctx, opts.Timeout)
		defer cancel()
	}

	// The dependency set is materialised before the launcher and the
	// type check, because both resolve the script's imports (#1913).
	var depsFlags []string
	// depsFileLinkLocked records that the deps block below took the
	// script directory's lock for its beside-script link, so the
	// prepared-environment wiring in the imports block does not try
	// to take the same single-capacity lock a second time.
	depsFileLinkLocked := false
	if opts.Deps != nil {
		projectDir := depsProjectDir(opts)
		flags, derr := materialiseDeps(workDir, rt.Kind, opts.Deps, opts.File != "", projectDir)
		if derr != nil {
			return nil, derr
		}
		depsFlags = flags
		if len(flags) > 0 {
			inner := rt.Args
			rt.Args = func(script string) []string {
				a := inner(script)
				out := append([]string{}, a[:len(a)-1]...)
				out = append(out, flags...)
				return append(out, a[len(a)-1])
			}
		}
		if opts.Deps.frozenNPM(rt.Kind) {
			if cerr := installFrozenNPM(runCtx, workDir, opts.Deps, opts.Env); cerr != nil {
				return nil, preflightErr(runCtx, cerr)
			}
		}
		if opts.Deps.frozenBun(rt.Kind) {
			if cerr := installFrozenBun(runCtx, rt.Bin, workDir, opts.Deps, opts.Env); cerr != nil {
				return nil, preflightErr(runCtx, cerr)
			}
		} else if rt.Kind == KindBun && (opts.Deps.AutoInstall == "fallback" || opts.Deps.AutoInstall == "always") && (len(opts.Deps.Packages) > 0 || opts.Deps.Manifest != "") {
			if cerr := installBun(runCtx, rt.Bin, workDir, opts.Deps, opts.Env); cerr != nil {
				return nil, preflightErr(runCtx, cerr)
			}
		}
		// A file script resolves bare imports from its own directory
		// upward, never from the exec workdir, so an installed set was
		// invisible to it (ERR_MODULE_NOT_FOUND after a successful
		// install). Link the materialised modules beside the script --
		// beside is where this runner already places the client and
		// the launcher; nothing is installed into the project itself
		// (Codex review, PR #2589).
		if opts.File != "" && (rt.Kind == KindNode || rt.Kind == KindBun) {
			// The link beside the script is shared by every file run
			// in that directory, and refreshing it mid-flight would
			// swap the dependency set under a run still importing
			// (Codex review, PR #2589). Serialize file runs per
			// script directory for the link's whole lifetime: the
			// lock is taken before linking and released only when
			// this Run returns, after the process has exited.
			// Both directories are locked in one globally sorted
			// order (see lockScriptDirs): script-then-manifest
			// ordering is not a global order -- crossed manifests
			// (/a script + /b manifest vs /b script + /a manifest)
			// could each hold one lock and wait forever on the
			// other, and opts.Timeout applies only after these
			// acquisitions, so it could not break the deadlock
			// (Codex review, PR #2589).
			lockDirs := []string{filepath.Dir(scriptPath)}
			if md := opts.Deps.ManifestDir; md != "" {
				lockDirs = append(lockDirs, md)
			}
			unlock, lerr2 := lockScriptDirs(runCtx, lockDirs...)
			if lerr2 != nil {
				return nil, preflightErr(runCtx, lerr2)
			}
			defer unlock()
			depsFileLinkLocked = true
			// The set must also be visible at the selected
			// manifest's directory: a module ABOVE the entry
			// script (a helper the script imports from its
			// parent directory) resolves bare imports from the
			// manifest's scope, never from the script's child
			// directory, so linking only beside the script left
			// it with ERR_MODULE_NOT_FOUND after a successful
			// install (Codex review, PR #2589). The manifest
			// directory's link is shared the same way, so it is
			// taken under that directory's lock too.
			if lerr := linkDepsForFileRun(filepath.Dir(scriptPath), opts.Deps.ManifestDir, workDir); lerr != nil {
				return nil, fmt.Errorf("deps: link node_modules beside script: %w", lerr)
			}
		}
	}

	// programPath is the program itself, before a launcher takes its
	// place as what the runtime is handed: the syntax check parses the
	// program, not the generated launcher around it (#1911 slice 3).
	var programPath string

	// A module with a default export is a program with an entry point; one
	// without is a program that ran on import. Supporting both is what lets a
	// single file be imported as a library and still invoked directly.
	{
		programPath = scriptPath
		launcher, lerr := writeLauncher(workDir, scriptPath, opts.Export,
			opts.Phases, opts.CaptureConsole, opts)
		if lerr != nil {
			return nil, lerr
		}
		if launcher != "" {
			scriptPath = launcher
		}
		if lease, lerr := cache.Acquire(scriptPath); lerr == nil {
			defer lease.Release()
		}
	}

	// The execution directory is resolved here, once, because three
	// consumers must agree on it: import preflight (a --config=./deno.json
	// argument means the directory the run executes in, not the caller's),
	// a JavaScript shebang's runtime lookup (relative PATH entries mean
	// the directory the run moves to), and the subprocess itself. It was
	// previously computed only for the subprocess, after preflight had
	// already run against opts.Dir (Codex review, PR #2611).
	execDir, derr := ResolveCwd(opts.CwdPolicy, opts.Dir, scriptPath, opts.ConfigDir, workDir)
	if derr != nil {
		return nil, derr
	}
	execDir = applyChdir(execDir, jsEnv.chdir)

	// A JavaScript shebang's runtime is resolved against the PATH the
	// shebang itself establishes and the run's effective directory,
	// the way env(1) resolves it: Resolve above used mcpx's inherited
	// PATH, so #!/usr/bin/env -S PATH=/opt/project/node/bin node picked
	// the wrong Node -- or none, when Node lived only there. Declared
	// runtimes keep their configured binary; a path in the shebang is
	// already verbatim.
	if jsEnv.runtime != "" && !strings.Contains(jsEnv.runtime, "/") {
		_, declared := opts.Setup.Runtimes[jsEnv.runtime]
		_, declaredBase := opts.Setup.Runtimes[filepath.Base(jsEnv.runtime)]
		if !declared && !declaredBase {
			abs, lerr := lookPathInDir(jsEnv.runtime, jsEnv.path, execDir)
			if lerr != nil {
				return nil, fmt.Errorf("runner: shebang runtime %q not found on the shebang's PATH %q: %w", jsEnv.runtime, jsEnv.path, lerr)
			}
			rt.Bin = abs
		}
	}
	if opts.Compile == "off" && rt.Kind == KindNode && (!devshellIsFlake(opts.Devshell) || rt.Bin != rt.Invoke) {
		// A devshell-deferred runtime has no host binary to probe: Bin
		// is still the bare name the shell will resolve. Probing it
		// here would fail the run before the shell gets its chance.
		if err := checkNodeTransformTypes(rt.Bin); err != nil {
			return nil, err
		}
	}

	// Checked after the launcher is written, because the launcher is what
	// actually gets run and therefore what has to be valid. Doing it here
	// also means a broken import is found before a single server starts.
	// script.checkJs=false suppresses JavaScript checking without
	// changing TypeScript checking (#1911 slice 2). Key on the user
	// script, not the generated launcher, which is always TypeScript.
	checkEntry := opts.File
	if checkEntry == "" {
		checkEntry = scriptPath
	}
	if opts.TypeCheck == string(preflight.TypeCheckSyntax) {
		// Syntax only (#1911 slice 3): the selected runtime's own
		// parser reads the program, with no import resolved and no
		// type checked. script.checkJs is about type checking
		// JavaScript, so it does not gate a parse.
		timeout := opts.TypeCheckTimeout
		if timeout == 0 {
			timeout = defaults.TypecheckTimeout
		}
		entry := programPath
		if entry == "" {
			entry = scriptPath
		}
		rep := preflight.SyntaxCheck(ctx, preflight.SyntaxRuntime{Kind: rt.Kind, Bin: rt.Bin}, entry, timeout, opts.Dir,
			opts.TypeCheckOnError, opts.TypeCheckOnUnsupported, !opts.TypeCheckDefaulted)
		if err := rep.Err(); err != nil {
			return nil, err
		}
		for _, w := range rep.Warnings() {
			reportWarning(opts, w)
		}
	} else if mode := opts.TypeCheck; mode != "" && mode != string(preflight.TypeCheckOff) &&
		!preflight.ShouldSkipJSCheck(checkEntry, opts.CheckJs) {
		timeout := opts.TypeCheckTimeout
		if timeout == 0 {
			timeout = defaults.TypecheckTimeout
		}
		// The checker is not necessarily the execution runtime: the
		// switch policy checks a Node or Bun script with Deno. depsFlags
		// describes the EXECUTION runtime (Bun's --no-install, or none
		// for Node), and ResolutionArgs drops what a checker cannot use,
		// so a deps.autoInstall=off set would let the Deno checker fetch
		// uncached dependencies before execution even starts. Give the
		// checker the flags its own runtime would carry for this set
		// (Codex review, PR #6111).
		checkerFlags := checkerDepsFlags(rt.Kind, opts.TypeCheckOnUnsupported, opts.Deps, depsFlags)
		rep := preflight.TypeCheckWithPolicyExplicit(ctx, rt.Bin, scriptPath, preflight.TypeCheckMode(mode), timeout,
			append(append([]string{}, rt.ConfigArgs...), checkerFlags...), opts.Dir,
			opts.TypeCheckOnError, opts.TypeCheckOnUnsupported, !opts.TypeCheckDefaulted)
		if err := rep.Err(); err != nil {
			return nil, err
		}
		for _, w := range rep.Warnings() {
			reportWarning(opts, w)
		}
	}

	// The import graph belongs at the same point as the type check, for
	// the same reason: it is computed on the launcher, and an unresolved
	// import is found before a single server starts. A script that arrived
	// as text has no file graph; it degrades to analysing the specifiers
	// visible in the source (preflight.CheckImportsText).
	if mode := opts.Imports; mode != "" && mode != string(preflight.ImportsOff) {
		timeout := opts.ImportsTimeout
		if timeout == 0 {
			timeout = defaults.TypecheckTimeout
		}
		var rep *preflight.Report
		if opts.File == "" && opts.Source != "" {
			// Scan the launcher's executable content as well as the
			// script: writeLauncher injects the phase snippets (and a
			// custom launcher replaces the shim entirely), and a phase
			// containing a computed import executes exactly like the
			// script does -- the file-backed path sees it because its
			// graph is computed on the launcher (Codex review, PR
			// #2575). scriptPath at this point IS the launcher (or,
			// with launcher "none", the script file itself, whose
			// prelude + source only repeats this scan harmlessly).
			rep = preflight.CheckImportsText("the script", textScanSource(opts, scriptPath),
				preflight.DynamicImportMode(opts.ImportsOnDynamic))
		} else {
			denoBin := ""
			// The kind, not the binary's name: a declared runtime such
			// as {"kind":"deno","bin":"/opt/js"} is Deno whatever its
			// executable is called (Codex review, PR #2575).
			if rt.Kind == KindDeno {
				denoBin = rt.Bin
			} else if found, lerr := exec.LookPath("deno"); lerr == nil {
				// The graph is a property of the source, not of the
				// runtime that will execute it, so a deno beside a bun
				// or node run still serves as the graph oracle.
				denoBin = found
			}
			resolveOpts := preflight.ResolveOptions{
				Missing:      preflight.MissingMode(opts.ImportsOnMissing),
				CrossProject: preflight.CrossProjectMode(opts.ImportsCrossProject),
				Network:      opts.ImportsNetwork != "off",
			}
			if opts.Deps != nil {
				resolveOpts.Explicit = append([]string(nil), opts.Deps.Packages...)
			}
			rep = preflight.CheckImportsResolved(ctx, denoBin, scriptPath,
				preflight.ImportsMode(mode),
				preflight.DynamicImportMode(opts.ImportsOnDynamic), timeout,
				append(append([]string{}, rt.ConfigArgs...), depsFlags...), execDir, resolveOpts)
		}
		if rep.Prepared != nil {
			defer rep.Prepared.ReleaseWarmLeases()
		}
		if err := rep.Err(); err != nil {
			return nil, err
		}
		for _, w := range rep.Warnings() {
			reportWarning(opts, w)
		}
		// Stage 3 of #1915: when the pipeline prepared an environment
		// for this run's resolved imports, point the run at it; when
		// it prepared none, clear the link an earlier prepare run
		// left, so this run does not silently keep importing it. A
		// text script never prepares (CheckImportsText resolves no
		// graph), so only file runs reach the wiring.
		if opts.File != "" {
			release, pflags, perr := pointRunAtPreparedEnv(runCtx, opts, rt.Kind, rep.Prepared, workDir, depsFileLinkLocked)
			if perr != nil {
				return nil, perr
			}
			if len(pflags) > 0 {
				// The Deno form of the wiring speaks in flags
				// (--import-map), spliced before the script path
				// exactly as the deps block's flags are.
				inner := rt.Args
				rt.Args = func(script string) []string {
					a := inner(script)
					out := append([]string{}, a[:len(a)-1]...)
					out = append(out, pflags...)
					return append(out, a[len(a)-1])
				}
			}
			if release != nil {
				defer release()
			}
		}
	}

	// Compile only after checks have run against the source launcher. The
	// bundle is a content-addressed file inside this run's existing WorkRoot,
	// so it follows the catalogue/dependency lifecycle rather than creating a
	// second cache. Keep the normal path byte-for-byte direct when compilation
	// is off, and let auto use Node's own parser capability before bundling.
	compiled := false
	if compile, cerr := preflight.ShouldCompile(runCtx, opts.Compile,
		preflight.SyntaxRuntime{Kind: string(rt.Kind), Bin: rt.Bin}, scriptPath); cerr != nil {
		return nil, cerr
	} else if compile {
		source, rerr := os.ReadFile(scriptPath)
		if rerr != nil {
			return nil, fmt.Errorf("read script before compilation: %w", rerr)
		}
		sum := sha256.Sum256(source)
		compiledPath := filepath.Join(workDir, "compiled-"+hex.EncodeToString(sum[:])[:16]+".mjs")
		if err := preflight.Compile(runCtx, "", scriptPath, compiledPath); err != nil {
			return nil, err
		}
		scriptPath = compiledPath
		compiled = true
	}

	// Every supported runtime passes anything after the script path straight
	// through to the script, so no "--" separator is needed.
	runtimeArgs := rt.Args(scriptPath)
	ext := strings.ToLower(filepath.Ext(scriptPath))
	typescript := ext == ".ts" || ext == ".mts" || ext == ".cts" || ext == ".tsx"
	if rt.Kind == KindNode && (compiled || (opts.Compile != "" && opts.Compile != "off" && !typescript)) {
		filtered := runtimeArgs[:0]
		for _, arg := range runtimeArgs {
			if arg != "--experimental-transform-types" {
				filtered = append(filtered, arg)
			}
		}
		runtimeArgs = filtered
	}
	args := append(runtimeArgs, opts.Args...)

	bin, cmdArgs, werr := wrapDevshell(opts.Devshell, devshellSpawnName(opts.Devshell, rt.Bin, rt.Invoke), args, exec.LookPath)
	if werr != nil {
		return nil, werr
	}
	cmd := exec.Command(bin, cmdArgs...)
	// The script.cwd policy decides the working directory. The default,
	// caller, inherits the caller's directory rather than the script's:
	// a relative path in a script should mean what it means on the
	// command line; the client import still resolves against the script
	// file, because ESM resolves relative specifiers against the
	// importing module.
	cmd.Dir = execDir
	// The kind, not the configured name: a script branching on its runtime
	// cares whether it is under Deno, not what somebody called the binary.
	// A JavaScript shebang's env(1) changes apply here too, and names the
	// run owns are never inherited (a stale outer value would shadow the
	// contract: first duplicate wins).
	cmd.Env = append(childBaseEnv(jsEnv.set, jsEnv.unset, jsEnv.clear), "MCPX_RUNTIME="+rt.Kind)
	// Resolved here rather than by the caller: only the runner knows the final
	// location of the entry script and the client it wrote beside it.
	cmd.Env = append(cmd.Env, "MCPX_ENTRY="+scriptPath, "MCPX_CLIENT="+clientPath)
	if allowsRead(rt.Kind, rt.Perms) {
		cmd.Env = append(cmd.Env, "MCPX_ALLOW_READ=1")
	}
	for k, v := range opts.Env {
		cmd.Env = append(cmd.Env, k+"="+v)
	}
	if opts.Stdout != nil {
		cmd.Stdout = opts.Stdout
	} else {
		cmd.Stdout = os.Stdout
	}
	// Structured records arrive interleaved on stderr and must be pulled out
	// before anything else sees them.
	var stderrDone chan struct{}
	if opts.Log != nil {
		pr, pw, perr := os.Pipe()
		if perr != nil {
			return nil, perr
		}
		cmd.Stderr = pw
		passthrough := opts.Stderr
		if passthrough == nil {
			passthrough = os.Stderr
		}
		stderrDone = make(chan struct{})
		go func() {
			defer close(stderrDone)
			defer func() { _ = pr.Close() }()
			_ = logging.Stream(pr, opts.Log, logging.StreamOptions{
				Enrich:      opts.Enrich,
				Passthrough: passthrough,
				Collect:     opts.CollectLogs,
				Result:      opts.OnResult,
				Artifact:    opts.OnArtifact,
				Final:       opts.OnFinal,
			})
		}()
		defer func() {
			_ = pw.Close()
			<-stderrDone
		}()
	} else if opts.Stderr != nil {
		cmd.Stderr = opts.Stderr
	} else {
		cmd.Stderr = os.Stderr
	}
	if opts.Stdin != nil {
		cmd.Stdin = opts.Stdin
	} else {
		cmd.Stdin = os.Stdin
	}
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}

	start := time.Now()
	if err := cmd.Start(); err != nil {
		return nil, fmt.Errorf("start %s: %w", rt.Name, err)
	}

	waitCh := make(chan error, 1)
	go func() { waitCh <- cmd.Wait() }()

	res := &Result{Runtime: rt.Name, Script: scriptPath, Client: clientPath}
	select {
	case <-runCtx.Done():
		res.TimedOut = true
		if cmd.Process != nil {
			_ = syscall.Kill(-cmd.Process.Pid, syscall.SIGTERM)
			select {
			case recvErr := <-waitCh:
				_ = recvErr
			case <-time.After(defaults.ShutdownGrace):
				_ = syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL)
				recvErr := <-waitCh
				_ = recvErr
			}
		}
		res.Duration = time.Since(start)
		res.ExitCode = 124
		return res, fmt.Errorf("script timed out after %s", opts.Timeout)
	case err := <-waitCh:
		res.Duration = time.Since(start)
		if err != nil {
			var ee *exec.ExitError
			if errors.As(err, &ee) {
				res.ExitCode = ee.ExitCode()
				return res, nil
			}
			return res, err
		}
		return res, nil
	}
}

// fileScriptLocks serializes file runs per script directory (see the
// linkNodeModules call site in Run): one single-capacity channel per
// directory acting as a semaphore, held from linking until the run's
// process has exited.
var fileScriptLocks sync.Map // map[string]chan struct{}

// lockScriptDir acquires the directory's semaphore, observing ctx
// while it waits: a queued run whose request was cancelled must
// return promptly instead of blocking behind a long-running script
// until that script exits, however long that takes (Codex review,
// PR #2589).
// lockScriptDirs acquires the per-directory locks for dirs in a
// single globally consistent order -- cleaned, deduplicated and
// sorted -- so concurrent runs whose directory sets overlap (a
// script directory that is another run's manifest directory, and
// vice versa) cannot deadlock by acquiring in opposite orders
// (Codex review, PR #2589). The returned function releases every
// acquired lock.
// preflightErr preserves the run deadline's signal on a preparation
// failure. The ctx-bound preflight steps (dependency installs,
// directory-lock waits) run on the run's timeout context, but an
// install killed by that context reports only "signal: killed", so
// without this wrap a pre-execution timeout is indistinguishable
// from a plain startup failure downstream (Codex review, PR #9205).
// When the context has fired, its error leads and the step's own
// error stays in the chain; otherwise the error passes unchanged.
func preflightErr(ctx context.Context, err error) error {
	if err == nil {
		return nil
	}
	if cerr := ctx.Err(); cerr != nil && !errors.Is(err, cerr) {
		return fmt.Errorf("%w: %w", cerr, err)
	}
	return err
}

func lockScriptDirs(ctx context.Context, dirs ...string) (func(), error) {
	cleaned := make([]string, 0, len(dirs))
	seen := map[string]bool{}
	for _, d := range dirs {
		c := filepath.Clean(d)
		if !seen[c] {
			seen[c] = true
			cleaned = append(cleaned, c)
		}
	}
	sort.Strings(cleaned)
	var unlocks []func()
	for _, d := range cleaned {
		unlock, err := lockScriptDir(ctx, d)
		if err != nil {
			for i := len(unlocks) - 1; i >= 0; i-- {
				unlocks[i]()
			}
			return nil, err
		}
		unlocks = append(unlocks, unlock)
	}
	return func() {
		for i := len(unlocks) - 1; i >= 0; i-- {
			unlocks[i]()
		}
	}, nil
}

func lockScriptDir(ctx context.Context, dir string) (func(), error) {
	c, _ := fileScriptLocks.LoadOrStore(dir, make(chan struct{}, 1))
	ch := c.(chan struct{})
	select {
	case ch <- struct{}{}:
		return func() { <-ch }, nil
	case <-ctx.Done():
		return nil, fmt.Errorf("deps: waiting for the script directory lock: %w", ctx.Err())
	}
}

// linkDepsForFileRun links the materialised set beside the entry
// script and at the selected manifest's directory when the two
// differ: Node resolution from any module in the manifest's scope
// walks up to the manifest directory, so the set placed there is
// visible throughout that scope, while the beside-script link
// covers scripts outside it (an explicit manifest named from
// elsewhere).
func linkDepsForFileRun(scriptDir, manifestDir, workDir string) error {
	if err := linkNodeModules(scriptDir, workDir); err != nil {
		return err
	}
	if manifestDir != "" && filepath.Clean(manifestDir) != filepath.Clean(scriptDir) {
		return linkNodeModules(manifestDir, workDir)
	}
	return nil
}

// linkNodeModules symlinks workDir/node_modules beside a file script
// so the script's bare imports resolve to the materialised dependency
// set. What already sits at that path decides:
//   - a real install or directory is the project's own and wins
//     untouched;
//   - a symlink to THIS set's modules is already right;
//   - a symlink into an earlier mcpx workdir (runner-owned: its
//     parent holds the generated client) is stale the moment the
//     dep set changes -- the new fingerprint picked a new workdir,
//     and keeping the old link would keep importing the old set
//     (Codex review, PR #2589) -- so it is refreshed;
//   - a dangling link the runner left (its content-addressed target
//     was pruned) is replaced; a dangling user-managed link, and any
//     other symlink, is left as the project put it.
//
// runnerOwnedLinkTarget reports whether a node_modules symlink
// target is one this runner left: the generated client sits beside
// it in its workdir, or its parent is a sibling workdir -- a direct
// child of the same work root, named by the 16-hex-digit workdir
// key every workdir carries.
func runnerOwnedLinkTarget(target, workDir string) bool {
	if _, err := os.Stat(filepath.Join(filepath.Dir(target), clientFileName)); err == nil {
		return true
	}
	parent := filepath.Dir(target)
	if parent == workDir || filepath.Dir(parent) != filepath.Dir(workDir) {
		return false
	}
	name := filepath.Base(parent)
	if len(name) != 16 {
		return false
	}
	for _, c := range name {
		if (c < '0' || c > '9') && (c < 'a' || c > 'f') {
			return false
		}
	}
	return true
}

func linkNodeModules(scriptDir, workDir string) error {
	modules := filepath.Join(workDir, "node_modules")
	if st, err := os.Stat(modules); err != nil || !st.IsDir() {
		// This set installed nothing beside the script. A link an
		// earlier run left there still resolves, so a later run
		// with no dependency set would import the earlier set's
		// packages instead of failing (CodeRabbit review,
		// PR #2589): remove a runner-owned link, leave anything
		// else exactly as the project put it.
		link := filepath.Join(scriptDir, "node_modules")
		fi, err := os.Lstat(link)
		if err != nil || fi.Mode()&os.ModeSymlink == 0 {
			return nil
		}
		target, rerr := os.Readlink(link)
		if rerr != nil {
			return nil
		}
		if !filepath.IsAbs(target) {
			target = filepath.Join(scriptDir, target)
		}
		if runnerOwnedLinkTarget(filepath.Clean(target), workDir) {
			_ = os.Remove(link)
		}
		return nil
	}
	link := filepath.Join(scriptDir, "node_modules")
	fi, err := os.Lstat(link)
	if err != nil {
		return os.Symlink(modules, link)
	}
	if fi.Mode()&os.ModeSymlink == 0 {
		return nil // a real directory or file: the project's own
	}
	target, rerr := os.Readlink(link)
	if rerr != nil {
		return nil
	}
	if !filepath.IsAbs(target) {
		target = filepath.Join(scriptDir, target)
	}
	if filepath.Clean(target) == filepath.Clean(modules) {
		return nil // already points at this set
	}
	if _, serr := os.Stat(target); serr != nil {
		// Dangling: replace it only when the runner left it --
		// a user-managed link that happens to dangle is the
		// project's own and stays (CodeRabbit review, PR #2589).
		if !runnerOwnedLinkTarget(target, workDir) {
			return nil
		}
		_ = os.Remove(link)
		return os.Symlink(modules, link)
	}
	// A live link elsewhere: refresh it only when it is one this
	// runner left -- an earlier workdir, recognisable by the
	// generated client sitting beside its node_modules.
	if _, serr := os.Stat(filepath.Join(filepath.Dir(target), clientFileName)); serr == nil {
		_ = os.Remove(link)
		return os.Symlink(modules, link)
	}
	return nil
}

// pointRunAtPreparedEnv points a file run at the environment stage
// 3 of #1915 prepared for its resolved imports, in the form its
// runtime consumes. Node and Bun take the node_modules form: the
// prepared entry's node_modules is linked beside the script and at
// the selected manifest's directory when the two differ -- the same
// two placements the declared-dependency set gets from
// linkDepsForFileRun, because a module above the entry script
// resolves bare imports from the manifest's scope, never from the
// script's child directory. Deno takes
// the import-map form (pointDenoRunAtPreparedEnv), rendered from the
// same entry and passed with --import-map; a map is not
// directory-scoped, so it needs no second placement. The returned
// function releases what the wiring holds (the locked directories'
// locks, unless the deps block already holds them, and the cache
// lease) and is deferred by Run, so both are held until the process
// exits; the
// returned flags, when any, are spliced into the run's arguments by
// Run the same way the deps block's flags are.
//
// When the run prepared no environment -- report mode, an empty
// resolved set, or no graph to resolve -- the wiring instead removes
// a prepared link an earlier prepare run left at either placement,
// so a run that did not ask for a prepared set does not silently
// keep importing one: the same discipline linkNodeModules applies
// to a set-less deps run.
//
// A prepared entry whose node_modules is gone is an error, not a
// fall-back: prepare reported success, so running on without the
// environment would surface the same missing packages as a runtime
// module error -- the failure shape the pipeline exists to replace.
func pointRunAtPreparedEnv(ctx context.Context, opts Options, kind string, prepared *preflight.PreparedSet, workDir string, alreadyLocked bool) (func(), []string, error) {
	if kind == KindDeno {
		return pointDenoRunAtPreparedEnv(prepared, workDir)
	}
	if kind != KindNode && kind != KindBun {
		return nil, nil, nil
	}
	abs, err := filepath.Abs(opts.File)
	if err != nil {
		return nil, nil, err
	}
	scriptDir := filepath.Dir(abs)
	manifestDir := preparedManifestScope(opts, scriptDir)
	if prepared == nil || (prepared.Dir == "" && len(prepared.PreparedSubsets) == 0) {
		if alreadyLocked {
			removePreparedLink(scriptDir)
			if manifestDir != "" {
				removePreparedLink(manifestDir)
			}
			return nil, nil, nil
		}
		// The removal is a link change like any other: take the
		// directories' locks and hold them for the run, so a
		// concurrent prepare run cannot swap a prepared link in
		// under this run -- or have its own link removed from
		// under it.
		lockDirs := []string{scriptDir}
		if manifestDir != "" {
			lockDirs = append(lockDirs, manifestDir)
		}
		unlock, lerr := lockScriptDirs(ctx, lockDirs...)
		if lerr != nil {
			return nil, nil, preflightErr(ctx, lerr)
		}
		removePreparedLink(scriptDir)
		if manifestDir != "" {
			removePreparedLink(manifestDir)
		}
		return unlock, nil, nil
	}
	if prepared.Dir != "" {
		modules := filepath.Join(prepared.Dir, "node_modules")
		if st, serr := os.Stat(modules); serr != nil || !st.IsDir() {
			return nil, nil, fmt.Errorf("imports: the prepared dependency environment at %s has no node_modules to run against", prepared.Dir)
		}
	}
	// Lease the cache entry for the run's lifetime so pruning cannot
	// delete it from under a live exec (#1908) -- the same lease the
	// exec workdir takes above.
	var lease *cache.Lease
	if prepared.Dir != "" {
		if l, lerr := cache.Acquire(prepared.Dir); lerr == nil {
			lease = l
		}
	}
	release := func() {
		if lease != nil {
			lease.Release()
		}
	}
	lockDirs := make([]string, 0, 2+len(prepared.PreparedSubsets))
	lockDirs = append(lockDirs, scriptDir)
	if manifestDir != "" {
		lockDirs = append(lockDirs, manifestDir)
	}
	for _, subset := range prepared.PreparedSubsets {
		if subset.ManifestDir != "" {
			lockDirs = append(lockDirs, subset.ManifestDir)
		}
	}
	if !alreadyLocked {
		// Acquire every placement in one sorted pass so overlapping
		// project scopes cannot deadlock between concurrent runs. The
		// deps block already owns the entry script/manifest locks when
		// alreadyLocked is true.
		unlock, lerr := lockScriptDirs(ctx, lockDirs...)
		if lerr != nil {
			release()
			return nil, nil, preflightErr(ctx, lerr)
		}
		inner := release
		release = func() { unlock(); inner() }
	} else {
		// The deps block owns only the script and entry-manifest scopes;
		// acquire foreign scopes together, without re-taking those locks.
		var foreignDirs []string
		for _, subset := range prepared.PreparedSubsets {
			if subset.ManifestDir != "" && filepath.Clean(subset.ManifestDir) != filepath.Clean(scriptDir) && filepath.Clean(subset.ManifestDir) != filepath.Clean(manifestDir) {
				foreignDirs = append(foreignDirs, subset.ManifestDir)
			}
		}
		if len(foreignDirs) > 0 {
			unlock, lerr := lockScriptDirs(ctx, foreignDirs...)
			if lerr != nil {
				release()
				return nil, nil, preflightErr(ctx, lerr)
			}
			inner := release
			release = func() { unlock(); inner() }
		}
	}
	if prepared.Dir != "" {
		if lerr := linkPreparedNodeModules(scriptDir, prepared.Dir, workDir); lerr != nil {
			release()
			return nil, nil, fmt.Errorf("imports: link the prepared environment beside the script: %w", lerr)
		}
		if manifestDir != "" {
			if lerr := linkPreparedNodeModules(manifestDir, prepared.Dir, workDir); lerr != nil {
				release()
				return nil, nil, fmt.Errorf("imports: link the prepared environment at the manifest's directory: %w", lerr)
			}
		}
	}
	for _, subset := range prepared.PreparedSubsets {
		if subset.ManifestDir == "" || subset.Dir == "" {
			release()
			return nil, nil, fmt.Errorf("imports: prepared cross-project subset has no manifest scope or cache directory")
		}
		subsetModules := filepath.Join(subset.Dir, "node_modules")
		if st, serr := os.Stat(subsetModules); serr != nil || !st.IsDir() {
			release()
			return nil, nil, fmt.Errorf("imports: prepared cross-project environment at %s has no node_modules to run against", subset.Dir)
		}
		lease, lerr := cache.Acquire(subset.Dir)
		if lerr != nil {
			release()
			return nil, nil, fmt.Errorf("imports: lease cross-project environment at %s: %w", subset.Dir, lerr)
		}
		inner := release
		release = func() { lease.Release(); inner() }
		changed, lerr := linkPreparedNodeModulesOwned(subset.ManifestDir, subset.Dir, workDir)
		if lerr != nil {
			release()
			return nil, nil, fmt.Errorf("imports: link the prepared environment for %s: %w", subset.ManifestPath, lerr)
		}
		if changed {
			inner := release
			release = func() {
				removePreparedNodeModulesLink(subset.ManifestDir, subset.Dir)
				inner()
			}
		}
	}
	return release, nil, nil
}

// preparedManifestScope returns the directory of the manifest the
// run's dependency set was selected from, when it names a scope the
// beside-script link does not already cover: the directory a module
// above the entry script resolves bare imports from. It is the
// manifest placement linkDepsForFileRun gives the declared set --
// the input the prepared pipeline did not have when its wiring
// first landed (#1915). No manifest, or a manifest in the script's
// own directory, leaves the beside-script link as the only
// placement.
func preparedManifestScope(opts Options, scriptDir string) string {
	if opts.Deps == nil {
		return ""
	}
	md := opts.Deps.ManifestDir
	if md == "" || filepath.Clean(md) == filepath.Clean(scriptDir) {
		return ""
	}
	return md
}

// linkPreparedNodeModules symlinks a prepared environment's
// node_modules at a placement directory -- beside a file script, or
// at the selected manifest's directory -- so bare imports resolving
// from that directory reach the environment stage 3 materialised.
// What already sits at that path decides, by the same rules as
// linkNodeModules:
//   - a real install or directory is the project's own and wins
//     untouched;
//   - a symlink to THIS environment is already right;
//   - a symlink to an earlier prepared environment, or to a runner
//     workdir's materialised set, is stale the moment the resolved
//     set changes, so it is refreshed;
//   - a dangling link is replaced only when one of those mechanisms
//     left it; any other symlink is left as the project put it.
func linkPreparedNodeModules(scriptDir, preparedDir, workDir string) error {
	_, err := linkPreparedNodeModulesOwned(scriptDir, preparedDir, workDir)
	return err
}

// linkPreparedNodeModulesOwned has the same ownership rules as
// linkPreparedNodeModules and reports whether this call created or refreshed
// the symlink. Subset links are removed at run end only when this call owned
// the change and the target still matches the prepared cache entry.
func linkPreparedNodeModulesOwned(scriptDir, preparedDir, workDir string) (bool, error) {
	modules := filepath.Join(preparedDir, "node_modules")
	link := filepath.Join(scriptDir, "node_modules")
	fi, err := os.Lstat(link)
	if err != nil {
		if err := os.Symlink(modules, link); err != nil {
			return false, err
		}
		return true, nil
	}
	if fi.Mode()&os.ModeSymlink == 0 {
		return false, nil // a real directory or file: the project's own
	}
	target, rerr := os.Readlink(link)
	if rerr != nil {
		return false, nil
	}
	if !filepath.IsAbs(target) {
		target = filepath.Join(scriptDir, target)
	}
	target = filepath.Clean(target)
	if target == filepath.Clean(modules) {
		return false, nil // already points at this environment
	}
	if _, serr := os.Stat(target); serr != nil {
		if !preflight.IsPreparedNodeModules(target) && !runnerOwnedLinkTarget(target, workDir) {
			return false, nil
		}
		if err := os.Remove(link); err != nil {
			return false, err
		}
		if err := os.Symlink(modules, link); err != nil {
			return false, err
		}
		return true, nil
	}
	if preflight.IsPreparedNodeModules(target) {
		if err := os.Remove(link); err != nil {
			return false, err
		}
		if err := os.Symlink(modules, link); err != nil {
			return false, err
		}
		return true, nil
	}
	if _, serr := os.Stat(filepath.Join(filepath.Dir(target), clientFileName)); serr == nil {
		if err := os.Remove(link); err != nil {
			return false, err
		}
		if err := os.Symlink(modules, link); err != nil {
			return false, err
		}
		return true, nil
	}
	return false, nil
}

func removePreparedNodeModulesLink(scope, preparedDir string) {
	link := filepath.Join(scope, "node_modules")
	fi, err := os.Lstat(link)
	if err != nil || fi.Mode()&os.ModeSymlink == 0 {
		return
	}
	target, err := os.Readlink(link)
	if err != nil {
		return
	}
	if !filepath.IsAbs(target) {
		target = filepath.Join(scope, target)
	}
	if filepath.Clean(target) == filepath.Clean(filepath.Join(preparedDir, "node_modules")) {
		_ = os.Remove(link)
	}
}

// removePreparedLink removes the node_modules link at a placement
// directory when it points at a prepared environment, so a run that
// prepared none does not keep importing an earlier run's set. Links
// to anything else -- a workdir set, a user target, a real
// directory -- are left exactly as they are.
func removePreparedLink(scriptDir string) {
	link := filepath.Join(scriptDir, "node_modules")
	fi, err := os.Lstat(link)
	if err != nil || fi.Mode()&os.ModeSymlink == 0 {
		return
	}
	target, rerr := os.Readlink(link)
	if rerr != nil {
		return
	}
	if !filepath.IsAbs(target) {
		target = filepath.Join(scriptDir, target)
	}
	if preflight.IsPreparedNodeModules(filepath.Clean(target)) {
		_ = os.Remove(link)
	}
}

// writeIfChanged avoids touching mtime when content is identical, which keeps
// the runtime's compile cache warm across runs.
func writeIfChanged(path, content string) error {
	if existing, err := os.ReadFile(path); err == nil {
		if sha256sum(existing) == sha256sum([]byte(content)) {
			return nil
		}
	}
	f, err := os.CreateTemp(filepath.Dir(path), filepath.Base(path)+".*.tmp")
	if err != nil {
		return err
	}
	tmp := f.Name()
	defer func() { _ = os.Remove(tmp) }()
	if _, err := f.WriteString(content); err != nil {
		_ = f.Close()
		return err
	}
	if err := f.Close(); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}

func sha256sum(b []byte) string {
	s := sha256.Sum256(b)
	return hex.EncodeToString(s[:])
}

// ClientFileName is the name of the generated client module on disk.
const ClientFileName = clientFileName

// GlobalsFileName holds ambient declarations for the installed globals.
const GlobalsFileName = "mcpx-globals.d.ts"

// textScanSource is what the text-mode import scan reads: the script
// itself plus the generated launcher's content, because the launcher's
// phase snippets (and a custom launcher) are executable code that runs
// with the script -- a computed import in a phase must be seen by the
// scan exactly as one in the script is (Codex review, PR #2575).
// scriptPath names the launcher at scan time; an unreadable file
// degrades to the script alone rather than failing the run here.
func textScanSource(opts Options, scriptPath string) string {
	scan := opts.Source
	if b, err := os.ReadFile(scriptPath); err == nil {
		scan += "\n" + string(b)
	}
	return scan
}

// launcherInstallsCaptureGlobal reports whether the selected
// launcher actually installs the globals (installGlobals), which is
// what defines __mcpxFinal at run time. The built-in launcher always
// does. A custom template does only when it reaches the globals --
// through the @globals placeholder or by calling installGlobals
// itself; a template that references @import or @entry but never
// @globals leaves __mcpxFinal undefined, so the CODE-19 rewrite must
// not run for it (CODE-19 review, PR #9344).
func launcherInstallsCaptureGlobal(opts Options) bool {
	custom := strings.TrimSpace(opts.Launcher)
	if custom == "" {
		return true
	}
	if strings.Contains(custom, "installGlobals(") {
		return true
	}
	for _, p := range launcher.Used(launcher.Template{Text: custom}) {
		if p == launcher.Globals {
			return true
		}
	}
	return false
}

// LauncherNone given as the launcher means no shim at all: the script is
// handed to the runtime untouched. Nothing is installed, nothing is captured,
// nothing wraps the error. It is the escape hatch for a script that wants the
// runtime and none of the harness.
const LauncherNone = "none"

// writeLauncher emits a shim that imports the user's module and calls its
// entry point if it has one.
//
// The shim is written beside the script so its relative import resolves, and
// so the generated client next to the script is the one both files see.
func writeLauncher(workDir, scriptPath, export string, ph Phases, captureConsole bool, opts Options) (string, error) {
	if strings.TrimSpace(opts.Launcher) == LauncherNone {
		return "", nil
	}
	dir := filepath.Dir(scriptPath)
	base := filepath.Base(scriptPath)
	stem := "." + strings.TrimSuffix(base, filepath.Ext(base))

	argsJSON, _ := json.Marshal([]string{})
	_ = argsJSON

	consoleCall := "// console left alone"
	if captureConsole {
		consoleCall = "captureConsole();"
	}

	body := fmt.Sprintf(`// Generated by mcpx. Runs %s.
//
// The reference is what makes the ambient declarations load. Without it the
// globals file sits beside this one and is never read, so a type check
// reported "Cannot find name 'emit'" for every script that used one -- and
// so could not report the mistakes it exists to find.
/// <reference path="./`+GlobalsFileName+`" />
//
// The module is imported dynamically rather than with a static import, so that
// lines injected before it genuinely run first. A static import is hoisted and
// would evaluate the module ahead of anything else whatever the source order.
import {
  log, emit, installGlobals, captureConsole, releaseConsole,
} from %q;

const argv = (globalThis as any).Deno?.args ?? (globalThis as any).process?.argv?.slice(2) ?? [];
const wanted = %q;

/** What is about to run. Visible to every phase. */
const script = {
  path: %q,
  name: %q,
  args: argv as string[],
  export: wanted || "default",
};

/** How the run ended. Filled in before onSuccess, onError and suffix. */
const result: { value?: unknown; error?: unknown; ok: boolean; ms: number } = {
  ok: true,
  ms: 0,
};
void [log, emit, script, result, releaseConsole];

// phase: before
%s

installGlobals();
%s

// phase: prefix
%s

const __started = performance.now();
try {
  // Inside the try, because a script's top-level code runs here: outside it,
  // a snippet that threw -- which is how most snippets fail -- skipped
  // onError and suffix entirely, the two phases that exist for exactly that.
  const mod = await import(%q);
  const entry = wanted ? (mod as any)[wanted] : (mod as any).default;

  if (wanted && typeof entry !== "function") {
    const names = Object.keys(mod).filter((k) => typeof (mod as any)[k] === "function");
    throw new Error(
      "no exported function " + JSON.stringify(wanted) + " in %s" +
        (names.length ? "; found " + names.join(", ") : ""),
    );
  }

  if (typeof entry === "function") {
    // A default export is the program's main and receives argv as an array.
    // A named export is being called as a function, so arguments are spread:
    // --export f a b reads as f(a, b).
    const value = wanted ? await entry(...argv) : await entry(argv);
    result.value = value;
    if (value !== undefined) {
      console.log(typeof value === "string" ? value : JSON.stringify(value, null, 2));
    }
  }
  result.ms = performance.now() - __started;
  // phase: onSuccess
%s
} catch (err) {
  result.ok = false;
  result.error = err;
  result.ms = performance.now() - __started;
  // phase: onError. A hook, not a handler: the error is re-thrown below so the
  // exit status still reflects what happened.
%s
  throw err;
} finally {
  result.ms = result.ms || performance.now() - __started;
  // phase: suffix
%s
}
`, base, "./"+ClientFileName, export,
		scriptPath, strings.TrimSuffix(base, filepath.Ext(base)),
		indentLines(ph.Before, ""), consoleCall, indentLines(ph.Prefix, ""),
		"./"+base, base,
		indentLines(ph.OnSuccess, "  "), indentLines(ph.OnError, "  "),
		indentLines(ph.Suffix, "  "))

	if custom := strings.TrimSpace(opts.Launcher); custom != "" {
		var err error
		body, err = expandCustom(custom, opts, scriptPath, base, export, ph, captureConsole)
		if err != nil {
			return "", err
		}
	}

	// Named for what it contains, not for the script it runs.
	//
	// One name per script meant every concurrent run of that script wrote
	// the same file: six runs of one script with six different launchers all
	// executed the fourth. Placeholders make the same mistake quieter --
	// two runs of one script with different @values are two different
	// programs sharing a path.
	//
	// The hash also keeps the runtime's type-check cache: the same launcher
	// again is the same file, so it is not re-checked.
	sum := sha256.Sum256([]byte(body))
	launcher := filepath.Join(dir, stem+"."+hex.EncodeToString(sum[:])[:12]+".mcpx-entry.ts")
	if err := writeIfChanged(launcher, body); err != nil {
		return "", err
	}
	pruneEntries(dir, stem, launcher)
	return launcher, nil
}

// expandCustom fills a user-supplied launcher template.
//
// The fills are the same fragments the built-in template uses, so a custom
// launcher can be a rearrangement rather than a rewrite -- @globals and @entry
// carry their full meaning, and a template that only wants to add a guard
// around the call does not have to reproduce the import machinery.
func expandCustom(text string, opts Options, scriptPath, base, export string,
	ph Phases, captureConsole bool) (string, error) {

	name := opts.LauncherName
	if name == "" {
		name = "custom launcher"
	}
	consoleCall := "// console left alone"
	if captureConsole {
		consoleCall = "captureConsole();"
	}
	importLine := fmt.Sprintf("const mod = await import(%q);", "./"+base)
	// Braced, so that a template naming @entry twice produces two runs rather
	// than a redeclaration error. Allowing a repeat and then emitting code
	// that cannot compile would be a worse answer than refusing it outright.
	// The export is known here, so the selection is made in Go rather
	// than emitted as a ternary on a string literal: a constant condition
	// is TS2872/TS2873 under deno check, and run checks by default
	// (#1868 point 4), so the generated launcher must itself type check.
	pick, call := "(mod as any).default", "await entry(argv)"
	if export != "" {
		pick, call = "(mod as any)["+jsonString(export)+"]", "await entry(...argv)"
	}
	entryBlock := fmt.Sprintf(`{
  %s
  const entry = %s;
  if (typeof entry === "function") {
    const __v = %s;
    result.value = __v;
    if (__v !== undefined) {
      console.log(typeof __v === "string" ? __v : JSON.stringify(__v, null, 2));
    }
  }
}`, importLine, pick, call)

	fill := launcher.Fill{
		launcher.Header:    launcherHeader(scriptPath, base, export),
		launcher.Globals:   "installGlobals();",
		launcher.Console:   consoleCall,
		launcher.Import:    importLine,
		launcher.Entry:     entryBlock,
		launcher.Before:    indentLines(ph.Before, ""),
		launcher.Prefix:    indentLines(ph.Prefix, ""),
		launcher.OnSuccess: indentLines(ph.OnSuccess, ""),
		launcher.OnError:   indentLines(ph.OnError, ""),
		launcher.Suffix:    indentLines(ph.Suffix, ""),
	}
	defs, derr := launcher.LoadDefinitions(opts.PlaceholderFiles)
	if derr != nil {
		return "", derr
	}
	var berr error
	fill, berr = launcher.Bind(fill, defs)
	if berr != nil {
		return "", berr
	}
	// Caller-supplied values lose to the built-in fills. @entry naming
	// something other than the entry point would be a launcher that silently
	// runs the wrong thing, and no option is worth that.
	for k, v := range opts.Placeholders {
		p := launcher.Placeholder(strings.TrimPrefix(k, "@"))
		if _, taken := fill[p]; taken {
			continue
		}
		fill[p] = v
	}

	var allow []launcher.Placeholder
	for _, a := range opts.AllowRepeat {
		allow = append(allow, launcher.Placeholder(strings.TrimPrefix(a, "@")))
	}
	tpl := launcher.Template{Text: text, Name: name}

	// A launcher that never reaches the script is legal -- someone may be
	// testing a prefix in isolation -- but it is almost never meant, so it is
	// worth saying once rather than leaving them to wonder why nothing ran.
	if !referencesEntry(tpl) {
		fmt.Fprintf(os.Stderr,
			"mcpx: %s refers to neither @entry nor @import, so the script will not run\n", name)
	}
	out, err := launcher.Expand(tpl, fill, launcher.Options{AllowRepeat: allow, Defs: defs})
	if err != nil {
		return "", err
	}
	// The same ambient reference the built-in launcher carries: without
	// it a checked run (the default for run, #1868 point 4) reports
	// "Cannot find name 'log'" for every script that uses a global. A
	// triple-slash directive only counts at the top of the file, so it
	// goes first whatever the template puts there.
	return "/// <reference path=\"./" + GlobalsFileName + "\" />\n" + out, nil
}

func referencesEntry(t launcher.Template) bool {
	for _, p := range launcher.Used(t) {
		if p == launcher.Entry || p == launcher.Import {
			return true
		}
	}
	return false
}

func jsonString(v string) string {
	b, _ := json.Marshal(v)
	return string(b)
}

// launcherHeader is the preamble every launcher needs: the client import and
// the script and result objects each phase can read.
func launcherHeader(scriptPath, base, export string) string {
	return fmt.Sprintf(`import {
  log, emit, installGlobals, captureConsole, releaseConsole,
} from %q;

const argv = (globalThis as any).Deno?.args ?? (globalThis as any).process?.argv?.slice(2) ?? [];
const wanted = %s;

const script = { path: %q, name: %q, args: argv as string[], export: wanted || "default" };
const result: { value?: unknown; error?: unknown; ok: boolean; ms: number } = { ok: true, ms: 0 };
void [log, emit, script, result, releaseConsole, installGlobals, captureConsole];`,
		"./"+ClientFileName, jsonString(export), scriptPath,
		strings.TrimSuffix(base, filepath.Ext(base)))
}

// indentLines joins lines with an indent, or yields a comment when empty so
// the generated file never has a bare blank where code was expected.
func indentLines(lines []string, indent string) string {
	if len(lines) == 0 {
		return indent + "// (no lines configured)"
	}
	out := make([]string, len(lines))
	for i, l := range lines {
		out[i] = indent + l
	}
	return strings.Join(out, "\n")
}

// allowsRead reports whether the script may read files, which the generated
// client's file helpers check before trying rather than leaving the failure
// to the sandbox.
func allowsRead(kind string, perms []string) bool {
	switch kind {
	case KindDeno:
		for _, perm := range perms {
			if perm == "--allow-all" || strings.HasPrefix(perm, "--allow-read") {
				return true
			}
		}
		return false
	case KindNode:
		// Without --permission node enforces nothing.
		narrowed := false
		for _, perm := range perms {
			if perm == "--permission" || perm == "--experimental-permission" {
				narrowed = true
			}
			if strings.HasPrefix(perm, "--allow-fs-read") {
				return true
			}
		}
		return !narrowed
	}
	return true
}

// The three pruners below are adapters onto the one cache mechanism
// (#1908, internal/cache): each names a directory, the entry it must
// keep, a pattern for what counts as an entry, and its historical count
// bound — now a limit of the mechanism, alongside the shared byte/age
// bounds and lease pinning the count-only pruners never had.

// prunePrograms bounds how many generated programs a client directory keeps.
//
// Each is a cache entry for the type checker, worth keeping while it is
// still being run and worth nothing afterwards. The newest survive.
func prunePrograms(dir, keep string) {
	cache.Prune(dir, cache.Limits{
		MaxEntries:    defaults.ExecPrograms,
		LeaseStaleAge: defaults.CacheLeaseStaleAge,
	}, keep, func(name string) bool {
		return strings.HasPrefix(name, "script-") && strings.HasSuffix(name, ".ts")
	})
}

// pruneWorkDirs bounds how many client directories are kept.
//
// One per distinct catalogue, and a catalogue changes whenever a server is
// added or updates its schema, so without a bound this grows for as long as
// mcpx is used. The newest are kept, because they are the ones whose cache
// is worth having. Workdirs are the large kind, so the shared byte and age
// bounds apply as well as the count.
func pruneWorkDirs(root, keep string) {
	cache.Prune(root, cache.Limits{
		MaxBytes:      defaults.CacheMaxBytes,
		MaxAge:        defaults.CacheMaxAge,
		MaxEntries:    defaults.ExecWorkDirs,
		LeaseStaleAge: defaults.CacheLeaseStaleAge,
	}, keep, nil)
}

// pruneEntries bounds how many generated entry points one script leaves
// beside itself.
//
// They live next to the user's file so that a relative import of the client
// resolves, which means they are visible and must not accumulate. The newest
// survive, because those are the ones still being run.
func pruneEntries(dir, stem, keep string) {
	cache.Prune(dir, cache.Limits{
		MaxEntries:    defaults.ExecEntries,
		LeaseStaleAge: defaults.CacheLeaseStaleAge,
	}, keep, func(name string) bool {
		return strings.HasPrefix(name, stem+".") && strings.HasSuffix(name, ".mcpx-entry.ts")
	})
}
