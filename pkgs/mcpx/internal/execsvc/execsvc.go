// Package execsvc runs a script and reports what it produced.
//
// It exists because there were about to be two implementations of "run a
// script": the one `mcpx exec` has always had, and a second one inside the
// daemon for POST /v1/exec. Two would mean two sets of bugs and a script that
// behaves differently depending on who asked, which is precisely what the
// artifacts design is trying to avoid. So the invocation lives here and both
// callers go through it.
//
// The shape of the output is the other reason. `mcpx exec` writes to a
// terminal: stdout is the answer, stderr is diagnostics, and that is right
// for a person. A caller over HTTP wants one document, and a caller watching
// a long run wants frames as they happen. Those are three renderings of the
// same run, so the run produces frames and the caller decides what to do with
// them.
package execsvc

import (
	"context"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"
	"unicode/utf8"

	"github.com/developing-today/code/pkgs/mcpx/internal/artifacts"
	"github.com/developing-today/code/pkgs/mcpx/internal/codegen"
	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/deps"
	"github.com/developing-today/code/pkgs/mcpx/internal/logging"
	"github.com/developing-today/code/pkgs/mcpx/internal/model"
	"github.com/developing-today/code/pkgs/mcpx/internal/runner"
	"github.com/developing-today/code/pkgs/mcpx/internal/scriptresolve"
)

// Delivery says how artifact bodies reach the caller.
const (
	// DeliveryReference hands back an id and a URI. The caller fetches what
	// it wants, when it wants it, with Range support and parallelism for
	// free. This is the default because it is the only mode whose cost does
	// not scale with what the script happened to produce.
	DeliveryReference = "reference"
	// DeliveryInline base64s the body into the structured result, bounded by
	// artifacts.inlineMaxBytes. For a caller that cannot make a second
	// request.
	DeliveryInline = "inline"
	// DeliveryStream sends bodies as frames after the end frame, so a
	// consumer can read the result and disconnect before paying for them.
	DeliveryStream = "stream"
)

// Output modes.
const (
	// OutputText is what a terminal wants: stdout is the answer.
	OutputText = "text"
	// OutputStructured is one JSON document.
	OutputStructured = "structured"
	// OutputStream is frames as they happen.
	OutputStream = "stream"
)

// CapabilityArtifacts is what a caller declares to say it can receive
// artifacts at all.
//
// Declared rather than inferred, because remoteness cannot be read off the
// transport: a unix socket can be ssh-forwarded and loopback TCP can be a
// container with its own filesystem. Neither tells you whether the caller can
// see the daemon's disk.
const CapabilityArtifacts = "artifacts"

// ArtifactOptions are the caller's terms for receiving artifacts.
type ArtifactOptions struct {
	Delivery string `json:"delivery,omitempty"`
	// MaxBytes is the per-artifact ceiling the caller accepts for inline or
	// streamed delivery. Anything larger stays a reference.
	MaxBytes int64 `json:"maxBytes,omitempty"`
	// SharedFs is a directory the caller can read. Artifacts are copied there
	// from the store so the caller can read them directly without a later
	// transfer over the MCP connection.
	SharedFs string `json:"sharedFs,omitempty"`
	// Dir is where the CLI writes artifacts for the person who ran it. It is
	// SharedFs by another name for a local caller, kept separate because one
	// is "I can see your disk" and the other is "put them here for me".
	Dir string `json:"dir,omitempty"`
}

// TaskOptions ask for a handle now and the result later.
type TaskOptions struct {
	// TTL is milliseconds the result is kept, as MCP spells it.
	TTL int64 `json:"ttl,omitempty"`
}

// Options is the ExecOptions of the design, on the wire.
//
// Deliberately one flat struct that grows rather than a new endpoint per
// capability: the issue's step 7 is that exec gains options, because the
// caller declaring what it can receive is the thing that makes the script
// identical everywhere.
type Options struct {
	Runtime string `json:"runtime,omitempty"`
	// Language is the caller's explicit script-language selection for
	// this run (auto, typescript, javascript, python); empty takes the
	// service's detection (shebang, then extension), as before. It is
	// the /v1/exec spelling of script.language / --language (#1917).
	Language string `json:"language,omitempty"`
	// Interpreter is the script.interpreter command line for this run;
	// empty takes the service's configured one. A shebang in the source
	// or file beats it, as it beats every configuration surface.
	Interpreter string `json:"interpreter,omitempty"`
	// CwdPolicy is the caller's script.cwd policy for this run; empty
	// takes the service's configured one. The CLI resolves its own set
	// (flag aliases, env, config) and forwards the result, so a remote
	// run honours the caller's policy instead of silently substituting
	// the daemon's.
	CwdPolicy string `json:"cwdPolicy,omitempty"`
	// Devshell is the caller's script.devshell for this run; empty
	// takes the service's configured one.
	Devshell     string         `json:"devshell,omitempty"`
	Timeout      string         `json:"timeout,omitempty"`
	Permissions  string         `json:"permissions,omitempty"`
	Placeholders map[string]any `json:"placeholders,omitempty"`
	// BorrowSession marks Session as borrowed from a still-running
	// caller: this run may use the session's instances but must not
	// release them when it ends -- the caller owns their lifetime and
	// may use them again after this run returns (a nested file-backed
	// tool call inside an outer exec run, #1933 slice 2). A run that
	// owns its session leaves it false and releases as before.
	BorrowSession bool              `json:"borrowSession,omitempty"`
	Session       string            `json:"session,omitempty"`
	Cwd           string            `json:"cwd,omitempty"`
	Env           map[string]string `json:"env,omitempty"`
	Stdin         string            `json:"stdin,omitempty"`
	Output        string            `json:"output,omitempty"`
	Capabilities  []string          `json:"capabilities,omitempty"`
	Artifacts     *ArtifactOptions  `json:"artifacts,omitempty"`
	Task          *TaskOptions      `json:"task,omitempty"`
	// DryRun runs the script with every tool call intercepted
	// (#1927 rung: dry run): no call reaches a server, each returns a
	// schema-valid synthetic result, and the calls that would have
	// run are reported as call frames marked dryRun. The static
	// scanner cannot see dynamic calls; a dry run sees all of them,
	// at the cost of the results being fake.
	DryRun bool `json:"dryRun,omitempty"`

	// NS restricts the generated client to these namespaces, and Args are
	// handed to the script. Neither is in the design's list, and both are
	// here because `mcpx exec --ns` and `mcpx run script a b` already exist:
	// an option the CLI has and /v1 does not is a parity hole, which is the
	// one thing this repository checks for automatically.
	NS   []string `json:"ns,omitempty"`
	Args []string `json:"args,omitempty"`
	// Export calls a named export instead of the default one.
	Export string `json:"export,omitempty"`

	// What follows shapes the program the way the CLI's flags do locally.
	// Before #192 a remote `mcpx exec` parsed every one of these and sent
	// none, so the daemon ran a different program from the one asked for.
	// Phase lines and the launcher arrive as source: a path would name the
	// daemon's filesystem, and the caller meant theirs.

	// TypeCheck is off, syntax, types or strict; on remains an alias for types.
	// Empty takes the daemon's default.
	TypeCheck string `json:"typecheck,omitempty"`
	// TypeCheckOnError and TypeCheckOnUnsupported carry the caller's preflight policies.
	TypeCheckOnError       string `json:"checkOnError,omitempty"`
	TypeCheckOnUnsupported string `json:"checkOnUnsupported,omitempty"`
	// CheckJs false suppresses JavaScript checking; absent takes the default.
	CheckJs *bool `json:"checkJs,omitempty"`
	// TypeCheckDefaulted says TypeCheck is on only because the
	// caller's per-command default switched it on (#1868 point 4):
	// the Deno-only notice is suppressed for a defaulted check.
	TypeCheckDefaulted bool `json:"typecheckDefaulted,omitempty"`
	// Compile is off, auto or always; empty takes the daemon's setting.
	Compile string `json:"compile,omitempty"`
	// Imports is off, report or prepare; empty takes the daemon's default.
	Imports string `json:"imports,omitempty"`
	// ImportsOnDynamic is warn, fail or ignore; empty takes the daemon's.
	ImportsOnDynamic    string `json:"importsOnDynamic,omitempty"`
	ImportsOnMissing    string `json:"importsOnMissing,omitempty"`
	ImportsCrossProject string `json:"importsCrossProject,omitempty"`
	ImportsNetwork      string `json:"importsNetwork,omitempty"`
	// Launcher replaces the generated launcher with this template text;
	// "none" runs the script with no launcher at all.
	Launcher     string `json:"launcher,omitempty"`
	LauncherName string `json:"launcherName,omitempty"`
	// AllowRepeat names launcher placeholders permitted to resolve twice.
	AllowRepeat []string `json:"allowRepeat,omitempty"`
	// CaptureConsole false leaves console.* alone; absent takes the default.
	CaptureConsole *bool `json:"captureConsole,omitempty"`
	// Phases are lines run around the script, as runner.Phases.
	Phases *Phases `json:"phases,omitempty"`
	// Deps says where the script's packages come from (#1913). It travels as
	// data -- specifiers and the manifest's own text -- because a path would
	// name the caller's filesystem, which a daemon without shared storage
	// cannot read.
	Deps *DepsOptions `json:"deps,omitempty"`

	// Hooks are scripts run at the edges of this run, in declaration order
	// within a phase. They append to the daemon's config-declared hooks
	// rather than replacing them, the way ScriptConfig.Prefix layers.
	Hooks []Hook `json:"hooks,omitempty"`
}

// DepsOptions is a script's dependency set as it crosses the wire.
//
// Manifest and Lockfile carry the files' CONTENT rather than a path, for the
// same reason phase lines do: a remote daemon that receives a path can only
// read its own filesystem, and the caller meant theirs. The names are
// separate so the workdir gets a file the runtime recognises.
type DepsOptions struct {
	// Packages are explicit specifiers: name or name@version.
	Packages []string `json:"packages,omitempty"`
	// Manifest is the manifest's text, already comment-stripped when it came
	// from a package.jsonc.
	Manifest string `json:"manifest,omitempty"`
	// ManifestName is the filename to write it as: package.json by default.
	ManifestName string `json:"manifestName,omitempty"`
	// ManifestDir is the directory the selected manifest was read
	// from, on the caller's filesystem: the resolution base for
	// its local file:/link: artifacts, which npm resolves against
	// the manifest's directory rather than the script's. It is a
	// base for a runner sharing the caller's filesystem (local
	// execution) -- the only case local artifacts can be
	// transported at all; a remote daemon cannot open it and the
	// set's data fields remain the whole story there.
	ManifestDir string `json:"manifestDir,omitempty"`
	// PackageDirs records, per package name, the directory a relative
	// local specifier for that package resolves against when it differs
	// from ManifestDir -- a config-layer package's origin, carried so a
	// set combining a project manifest with config-only file: packages
	// resolves each artifact against its own layer's directory.
	PackageDirs map[string]string `json:"packageDirs,omitempty"`
	// Lockfile is the lockfile's content, honoured frozen and never
	// rewritten. It is bytes, not a string, because a lockfile may be binary
	// (bun.lockb): encoding/json carries []byte as base64, so the content
	// survives the wire byte-for-byte, where a string would replace invalid
	// UTF-8 with replacement characters and corrupt it.
	Lockfile []byte `json:"lockfile,omitempty"`
	// LockfileName is the filename to write it as, such as bun.lock.
	LockfileName string `json:"lockfileName,omitempty"`
	// Lockfiles carries EVERY lockfile found beside the manifest, not
	// just the first: which one governs depends on the runtime that
	// finally executes the script, and that is only known at the
	// runner. Lockfile above stays as the first entry for consumers
	// that predate the list.
	Lockfiles []DepsLockfile `json:"lockfiles,omitempty"`
	// NPMRC is the selected project's .npmrc content, transported
	// with the manifest and lockfiles so the isolated frozen
	// install runs under the project's own npm settings.
	NPMRC []byte `json:"npmrc,omitempty"`
	// Source is the resolved deps.source, carried so the daemon materialises
	// the same set the caller judged.
	Source string `json:"source,omitempty"`
	// AutoInstall is the resolved deps.autoInstall: off, fallback or always.
	AutoInstall string `json:"autoInstall,omitempty"`
}

// DepsLockfile is one lockfile's name and content on the wire.
type DepsLockfile struct {
	Name    string `json:"name"`
	Content []byte `json:"content,omitempty"`
}

// Phases is runner.Phases on the wire.
type Phases struct {
	Before    []string `json:"before,omitempty"`
	Prefix    []string `json:"prefix,omitempty"`
	OnSuccess []string `json:"onSuccess,omitempty"`
	OnError   []string `json:"onError,omitempty"`
	Suffix    []string `json:"suffix,omitempty"`
}

// WantsArtifacts reports whether the caller declared it can receive them.
func (o Options) WantsArtifacts() bool {
	for _, c := range o.Capabilities {
		if c == CapabilityArtifacts {
			return true
		}
	}
	// Naming a delivery mode or a directory is declaring the capability;
	// making somebody write both would be a trap with no upside.
	return o.Artifacts != nil
}

// Frame is one event in an exec stream.
//
// The order is fixed and stated in docs/exec.md: start, then log, emit and
// stdout interleaved as they happen, then artifact metadata, then result or
// error, then end. Bodies, when they are streamed at all, come strictly
// after end so that a consumer can read the answer and disconnect before
// paying for them.
type Frame struct {
	Type string `json:"type"`

	RunID   string          `json:"runId,omitempty"`
	Level   string          `json:"level,omitempty"`
	Message string          `json:"message,omitempty"`
	Attrs   map[string]any  `json:"attrs,omitempty"`
	Value   json.RawMessage `json:"value,omitempty"`
	Text    string          `json:"text,omitempty"`

	Artifact *Artifact `json:"artifact,omitempty"`

	// Call carries one tool call the script made, under FrameCall.
	Call *CallInfo `json:"call,omitempty"`

	// Hook carries what one hook did, under type "hook".
	Hook *HookFrame `json:"hook,omitempty"`

	// ID, Seq and Data carry a body chunk under delivery "stream".
	ID   string `json:"id,omitempty"`
	Seq  int    `json:"seq,omitempty"`
	Data string `json:"data,omitempty"`

	Error string `json:"error,omitempty"`

	ExitCode   *int  `json:"exitCode,omitempty"`
	DurationMs int64 `json:"durationMs,omitempty"`
}

// Frame types.
const (
	FrameStart        = "start"
	FrameLog          = "log"
	FrameEmit         = "emit"
	FrameCall         = "call"
	FrameStdout       = "stdout"
	FrameArtifact     = "artifact"
	FrameResult       = "result"
	FrameError        = "error"
	FrameEnd          = "end"
	FrameHook         = "hook"
	FrameArtifactData = "artifact.chunk"
	FrameArtifactEnd  = "artifact.end"
)

// CallInfo is one tool call a script made during a run, as a FrameCall
// frame carries it. The arguments travel as a hash, never in clear: an
// exec stream is a thing other people read, and a call's arguments are
// the script's business. DestructiveHint is nil when the tool's
// annotations declare nothing the daemon could read.
type CallInfo struct {
	Server          string `json:"server"`
	Tool            string `json:"tool"`
	ArgsHash        string `json:"argsHash"`
	DurationMs      int64  `json:"durationMs"`
	OK              bool   `json:"ok"`
	Error           string `json:"error,omitempty"`
	DestructiveHint *bool  `json:"destructiveHint,omitempty"`
	// DryRun marks a call that was intercepted by a dry run: it was
	// reported, never executed, and the script saw a synthetic
	// result.
	DryRun bool `json:"dryRun,omitempty"`
}

// ArgsHash is the stable fingerprint of a call's arguments: sha256 of
// their canonical JSON, hex-encoded. Two calls with the same arguments
// hash alike, which is what a reader comparing calls wants.
func ArgsHash(args any) string {
	b, err := json.Marshal(args)
	if err != nil {
		b = []byte(fmt.Sprintf("%#v", args))
	}
	sum := sha256.Sum256(b)
	return hex.EncodeToString(sum[:])
}

// CallRegistry is the run-scoped sink registry between the daemon's
// call path and the exec streams the daemon is running: a run registers
// its stream's sink under its run id, and a tool call made with that
// run id in its context (the x-mcpx-run header a generated client sends)
// is reported to the sink as a call frame. Calls for runs nobody here
// is executing are dropped, by design: there is no stream to join.
type CallRegistry struct {
	mu      sync.Mutex
	sinks   map[string]*callSink
	history map[string]*callHistory
	// dryRuns are the runs whose calls are intercepted rather than
	// executed (#1927 dry run). The daemon's call path consults
	// IsDryRun before dispatching; the exec service marks the run
	// for the length of the run.
	dryRuns map[string]bool
}

// callHistory is retained briefly so a CLI-side run can fetch calls made by
// its generated client in the daemon process. It contains CallInfo only: raw
// arguments are never retained.
type callHistory struct {
	started   time.Time
	updated   time.Time
	active    bool
	truncated bool
	calls     []CallInfo
}

var callHistoryTTL = defaults.ExecCallHistoryTTL

const (
	// callHistoryIdleTTL bounds a history that never completes: a local CLI
	// that exits before its snapshot leaves its entry active forever.
	callHistoryIdleTTL   = time.Hour
	callHistoryMaxRuns   = 1024
	callHistoryMaxPerRun = 1000
)

// callSink is one run's registered sink plus its delivery lifetime:
// closed stops new reports, and wg counts the reports in flight, so
// unregistering can drain them instead of racing them.
type callSink struct {
	sink   func(Frame)
	closed bool
	wg     sync.WaitGroup
}

// NewCallRegistry builds an empty registry.
func NewCallRegistry() *CallRegistry {
	return &CallRegistry{sinks: map[string]*callSink{}, history: map[string]*callHistory{}, dryRuns: map[string]bool{}}
}

// BeginHistory marks runID as actively collecting calls. The entry is bounded
// by a TTL and global run cap; an existing entry is replaced to avoid mixing
// two runs that accidentally reuse an id.
func (r *CallRegistry) BeginHistory(runID string) {
	r.beginHistory(runID)
}

func (r *CallRegistry) beginHistory(runID string) *callHistory {
	if runID == "" {
		return nil
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	r.pruneHistoryLocked(time.Now())
	if len(r.history) >= callHistoryMaxRuns {
		var oldestID string
		var oldest time.Time
		for id, h := range r.history {
			if oldestID == "" || h.started.Before(oldest) {
				oldestID, oldest = id, h.started
			}
		}
		delete(r.history, oldestID)
	}
	now := time.Now()
	h := &callHistory{started: now, updated: now, active: true, calls: []CallInfo{}}
	r.history[runID] = h
	return h
}

// History returns a copy of a collected run's calls and whether the run was
// registered. A missing entry is deliberately distinct from an empty history.
func (r *CallRegistry) History(runID string) ([]CallInfo, bool, bool) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.pruneHistoryLocked(time.Now())
	h, ok := r.history[runID]
	if !ok {
		return nil, false, false
	}
	if h.active {
		h.active = false
		h.updated = time.Now()
	}
	calls := make([]CallInfo, len(h.calls))
	copy(calls, h.calls)
	return calls, true, h.truncated
}

func (r *CallRegistry) pruneHistoryLocked(now time.Time) {
	for id, h := range r.history {
		idle := now.Sub(h.updated)
		if (!h.active && idle > callHistoryTTL) || idle > callHistoryIdleTTL {
			delete(r.history, id)
		}
	}
}

// RegisterDryRun marks runID as a dry run until the returned
// function is called: the daemon's call path intercepts its calls
// instead of executing them. The unregister is idempotent.
func (r *CallRegistry) RegisterDryRun(runID string) (unregister func()) {
	r.mu.Lock()
	r.dryRuns[runID] = true
	r.mu.Unlock()
	var once sync.Once
	return func() {
		once.Do(func() {
			r.mu.Lock()
			delete(r.dryRuns, runID)
			r.mu.Unlock()
		})
	}
}

// IsDryRun reports whether runID is currently marked as a dry run.
func (r *CallRegistry) IsDryRun(runID string) bool {
	r.mu.Lock()
	defer r.mu.Unlock()
	return r.dryRuns[runID]
}

// Register installs sink for runID and returns the function that
// removes it. Registering the same run twice replaces the first sink.
//
// The returned unregister is idempotent and draining: it closes the
// sink to new reports, then waits for any report already being
// delivered to finish. A run's stream can therefore be closed before
// its terminal frames with a guarantee that no call frame lands
// after them — or after the stream's handler has returned.
func (r *CallRegistry) Register(runID string, sink func(Frame)) (unregister func()) {
	hist := r.beginHistory(runID)
	entry := &callSink{sink: sink}
	r.mu.Lock()
	r.sinks[runID] = entry
	r.mu.Unlock()
	var once sync.Once
	return func() {
		once.Do(func() {
			r.mu.Lock()
			if r.sinks[runID] == entry {
				delete(r.sinks, runID)
			}
			entry.closed = true
			r.mu.Unlock()
			entry.wg.Wait()
			// The run is over: start its history's expiry, unless a
			// later run reusing the id has replaced it.
			r.mu.Lock()
			if hist != nil && r.history[runID] == hist && hist.active {
				hist.active = false
				hist.updated = time.Now()
			}
			r.mu.Unlock()
		})
	}
}

// ReportCall builds a call frame and delivers it to the sink registered
// for runID. It reports whether a sink was there to receive it.
func (r *CallRegistry) ReportCall(runID, server, tool string, args any, dur time.Duration, callErr error, destructive *bool) bool {
	r.mu.Lock()
	entry, ok := r.sinks[runID]
	if ok && !entry.closed {
		// Counted under mu: unregister closes the entry under the
		// same lock before it waits, so an Add can never race its
		// Wait once the entry is closed.
		entry.wg.Add(1)
	} else {
		entry = nil
	}
	hist := r.history[runID]
	r.mu.Unlock()
	if entry == nil && hist == nil {
		return false
	}
	if entry != nil {
		defer entry.wg.Done()
	}
	info := &CallInfo{
		Server: server, Tool: tool, ArgsHash: ArgsHash(args),
		DurationMs: dur.Milliseconds(), OK: callErr == nil,
		DestructiveHint: destructive, DryRun: r.IsDryRun(runID),
	}
	if callErr != nil {
		info.Error = callErr.Error()
	}
	r.mu.Lock()
	// Only the history that admitted this report gets it: a run that
	// reuses the id in the meantime starts clean.
	if h := hist; h != nil && r.history[runID] == h {
		if len(h.calls) < callHistoryMaxPerRun {
			h.calls = append(h.calls, *info)
		} else {
			h.truncated = true
		}
		h.updated = time.Now()
	}
	r.mu.Unlock()
	if entry == nil {
		// A CLI-local run has registered history without owning a daemon-side
		// exec stream. Its call is collected for the outcome hook, but there
		// is no frame sink to report delivery to.
		return false
	}
	entry.sink(Frame{Type: FrameCall, RunID: runID, Call: info})
	return true
}

// Artifact is one artifact as a caller receives it: always the metadata,
// plus whatever the declared delivery adds.
type Artifact struct {
	artifacts.Meta
	// Data is the base64 body under inline delivery.
	Data string `json:"data,omitempty"`
	// Path is where it was placed under sharedFs or --artifacts-dir.
	Path string `json:"path,omitempty"`
}

// LogRecord is one of the script's structured records, in the result.
type LogRecord struct {
	Time    string         `json:"ts"`
	Level   string         `json:"level"`
	Message string         `json:"msg"`
	Attrs   map[string]any `json:"attrs,omitempty"`
}

// Result is the structured answer.
type Result struct {
	RunID  string `json:"runId"`
	Result any    `json:"result,omitempty"`
	// ResultPresent records that the run produced a result even
	// when its value is null (CODE-19): a snippet whose final
	// expression is `null` answered deliberately, which the value
	// alone cannot distinguish from a run with no result at all.
	ResultPresent bool              `json:"resultPresent,omitempty"`
	Emits         []json.RawMessage `json:"emits"`
	Logs          []LogRecord       `json:"logs"`
	Stdout        string            `json:"stdout"`
	// StdoutTruncated is set when Stdout was capped at
	// Limits.StdoutLimit (exec.maxOutputBytes, CODE-16); the end of
	// Stdout itself carries the marker naming the dropped byte count.
	StdoutTruncated bool       `json:"stdoutTruncated,omitempty"`
	Artifacts       []Artifact `json:"artifacts"`
	ExitCode        int        `json:"exitCode"`
	DurationMs      int64      `json:"durationMs"`
	Runtime         string     `json:"runtime,omitempty"`
	TimedOut        bool       `json:"timedOut,omitempty"`
	Error           string     `json:"error,omitempty"`
	// ErrorKind is the typed failure kind (CODE-30): one of the
	// Failure* values below, set exactly when Error is. It lets a
	// caller branch -- retry a timeout, fix the code on an execution
	// failure, repair the environment on a not-started failure --
	// without parsing the message.
	ErrorKind string `json:"errorKind,omitempty"`
	// Notice carries the runner's one-line statement of what a
	// dispatched (non-JavaScript) run does not have: no generated
	// client, no enforced permission profiles.
	Notice string `json:"notice,omitempty"`
	// DryRun records that the run was a dry run (#1927): every tool
	// call was intercepted and answered synthetically, so nothing
	// the script "did" happened.
	DryRun bool `json:"dryRun,omitempty"`
	// Hooks retains every hook frame the run produced, in run order.
	// The frames are also streamed to the sink as they happen, but a
	// caller that asked for the structured result (the /v1/exec
	// default, with a nil sink) had nowhere for them to land: a
	// prompt hook's advice — its entire output — was generated and
	// then discarded (Codex review, PR #9021). Retaining them here
	// changes neither the script's result nor its error.
	Hooks []HookFrame `json:"hooks,omitempty"`
}

// Typed failure kinds (CODE-30), the values Result.ErrorKind takes.
const (
	// FailureTimeout: the run exceeded its time bound.
	FailureTimeout = "timeout"
	// FailureNotStarted: the script never started -- a missing
	// runtime, an unreadable launcher, a type error found before
	// execution.
	FailureNotStarted = "not_started"
	// FailureExecution: the script started and failed -- it threw,
	// exited non-zero, or the runner reported the failure.
	FailureExecution = "execution"
)

// failureKind classifies a finished run's failure from the signals
// the runner already reports, in the order that separates them: a
// timeout is its own kind even though it also leaves an error
// string, and a failure with no run behind it never started.
func failureKind(res *Result, started bool) string {
	if res.Error == "" {
		return ""
	}
	if res.TimedOut {
		return FailureTimeout
	}
	if !started {
		return FailureNotStarted
	}
	return FailureExecution
}

// Source supplies the generated client the script is run against.
//
// An interface because the two callers reach it differently: the daemon
// generates it from the registry it already holds, and the CLI asks the
// daemon for it over the socket. Neither detail belongs here.
type Source interface {
	// ClientModule is the generated TypeScript client.
	ClientModule(ctx context.Context, ns []string) (string, error)
	// Globals is the ambient declaration file. Editor convenience; an error
	// is not fatal.
	Globals(ctx context.Context, ns []string) (string, error)
	// Namespaces are the names to bind as bare identifiers in a snippet.
	Namespaces(ctx context.Context, ns []string) ([]string, error)
	// ClientModuleFor is ClientModule and Globals for one named script
	// language (#1917 Phase 2): the module the runner installs beside a
	// script of that language and the ambient declarations written with it.
	// The default target keeps its own two methods, unchanged.
	ClientModuleFor(ctx context.Context, language string, ns []string) (module, globals string, err error)
}

// Limits are the resolved settings one service runs under.
type Limits struct {
	Timeout     time.Duration
	Runtime     string
	Compile     string
	Permissions string
	// Interpreter is the configured script.interpreter command line.
	Interpreter string
	// CwdPolicy is the configured script.cwd policy.
	CwdPolicy string
	// Devshell is the configured script.devshell.
	Devshell string
	// Language is the configured script.language default, resolved by
	// whoever built this service (the daemon's execSettings, the CLI's
	// resolved set). A request's own Options.Language overrides it for
	// that run -- an explicit "auto" included, which firstNonEmpty
	// keeps ahead of this default and NormalizeLanguage then reads as
	// "no selection". Empty means detection decides, as before
	// (Codex review, PR #7818).
	Language string
	// Setup holds declared runtimes, the auto order and user profiles.
	Setup runner.Setup
	// SetupErr is why Setup could not be read; every run reports it.
	SetupErr               error
	CaptureConsole         bool
	Typecheck              string
	TypeCheckOnError       string
	TypeCheckOnUnsupported string
	CheckJs                bool
	Imports                string
	ImportsOnDynamic       string
	ImportsOnMissing       string
	ImportsCrossProject    string
	ImportsNetwork         string
	Delivery               string
	InlineMaxBytes         int64
	ChunkBytes             int64
	InterceptImages        bool
	// StdoutLimit caps the stdout a Result returns (bytes); <= 0 is no cap.
	StdoutLimit int64
	// ResultBudget is script.resultBudget (#21058): an emitted or final
	// value whose JSON is larger than this many bytes is spilled to an
	// artifact and replaced by a SpilledResult envelope; <= 0 is off.
	ResultBudget int64
}

// DefaultLimits are the built-in values, before any configuration.
func DefaultLimits() Limits {
	return Limits{
		Timeout:         defaults.ExecTimeout,
		Runtime:         "auto",
		Compile:         "off",
		Permissions:     defaults.Permissions,
		CaptureConsole:  defaults.CaptureConsole,
		Delivery:        defaults.ExecDelivery,
		InlineMaxBytes:  defaults.ArtifactInlineMaxBytes,
		ChunkBytes:      defaults.ArtifactChunkBytes,
		InterceptImages: defaults.ArtifactInterceptImages,
		StdoutLimit:     int64(defaults.ExecStdoutLimit),
	}
}

// Service runs scripts.
type Service struct {
	// Src generates the client module.
	Src Source
	// Store is the artifact outbox. Nil disables artifacts entirely, which
	// is what a daemon whose state directory is unusable falls back to.
	Store *artifacts.Store
	// Endpoint and Socket are how the script reaches the daemon. Socket is
	// empty when the script will not be on the daemon's machine.
	Endpoint string
	Socket   string
	// Local reports whether the script's filesystem is the daemon's. It
	// decides whether artifact({path}) can be registered by link rather than
	// by transfer, and it is a fact only the caller knows.
	Local bool
	// BearerToken is the daemon's resolved transport.bearerToken (#1975).
	// scriptEnv hands it to the script as MCPX_TRANSPORT_BEARER_TOKEN so
	// the generated client can authenticate its calls back to the daemon
	// when the token was configured by file or flag rather than exported
	// in the daemon's own environment. Empty means auth is off.
	BearerToken string
	// Limits are the resolved settings.
	Limits Limits
	// ConfigDir is the directory holding the configuration in force,
	// for the script.cwd "config" policy on runs through this service.
	ConfigDir string
	// WorkDir holds the generated client between runs, so the runtime's
	// module cache stays warm. Empty means a temporary directory per run.
	WorkDir string
	// WorkRoot keeps one working directory per distinct client, so two
	// configurations cannot overwrite each other's generated code.
	WorkRoot string
	// Release frees the pooled instances a finished run created.
	Release func(ctx context.Context, session string) error
	// Hooks run at the edges of every run this service performs. They are the
	// config-declared list; a caller's Options.Hooks append to them.
	Hooks []Hook
	// ModelProvider is the configured model layer (internal/model) a
	// prompt hook asks for advice. Nil means no provider is configured:
	// a prompt hook then reports its advice as unavailable in its frame
	// and the run continues deterministically (prompt_hooks.go).
	ModelProvider model.Provider
	// ModelProviderErr, when set, is why a configured provider could not
	// be built; a prompt hook's unavailable message names it, so a
	// misconfigured provider is distinguishable from none configured.
	ModelProviderErr error
	// ModelMaxTokens is the resolved token cap a prompt hook's
	// generation runs under: the per-call ask (prompt.maxTokens)
	// capped by the global budget (model.budget), resolved by whoever
	// built this service (execsvc.ModelTokenCap) because the policy
	// lives on their side of the boundary. Zero means no cap was
	// resolved, and the provider's own limit applies — which must
	// never be how a CONFIGURED budget ends up (Codex review,
	// PR #9021): the daemon and the CLI both resolve it whenever
	// they resolve the provider.
	ModelMaxTokens int
	// ModelDefault is the configured default model (model.default) a
	// prompt hook's generation uses when the hook names no model of
	// its own. The OpenAI provider and the profile router already
	// fall back to their configured default, but the sampling and
	// plugin providers forward the request as given, so an empty
	// hook model reached them empty and the configured default was
	// lost (Codex review, PR #9021). Whoever resolves the provider
	// (daemon policy, CLI settings) stamps it here, the same way
	// ModelMaxTokens is stamped.
	ModelDefault string
	// PromptModel is the prompt.model override (#1925): the model or
	// profile a prompt hook that names no model asks for, ahead of
	// ModelDefault. Stamped the same way ModelDefault is.
	PromptModel string
	// PromptAsk is the elicitation broker an ask prompt hook's
	// question is raised through (#15809): it returns true only when
	// the question was answered with approval. Nil means no broker
	// is configured, and an ask question then goes unanswered —
	// which refuses the run, fail-closed, the
	// elicit.confirmDestructive precedent (unanswered refuses).
	PromptAsk func(ctx context.Context, question string) (bool, error)
	// Logs, when set, receives every record the script produced, for the
	// durable log.
	Logs func(logging.Record)
	// Calls, when set, is the registry this service's runs register
	// their streams in, so the daemon's call path can report the calls
	// a script makes as call frames on its own stream. The daemon
	// shares one registry between the services it builds and its call
	// handlers.
	Calls *CallRegistry
	// CallHistory bridges a CLI-local run to the daemon that executes its
	// generated client's tool calls. Begin is called before the script starts;
	// Snapshot is called before outcome hooks. A failed snapshot is exposed to
	// hooks as an unavailable @calls value rather than an empty call list.
	CallHistory CallHistory

	// Scripts resolves a Request's File when it names a script rather than
	// a path (#2168). The zero value resolves against the process working
	// directory, the MCPX_PATHS_SCRIPTS environment variable and the
	// built-in search path. The daemon sets Configured from its own
	// resolved paths.scripts setting — the same setting the CLI reads,
	// not a daemon-specific one.
	Scripts scriptresolve.Resolver
}

// CallHistory is the cross-process half of call collection for local CLI runs.
type CallHistory interface {
	Begin(context.Context, string) error
	Snapshot(context.Context, string) ([]CallInfo, error)
}

// Request is one execution.
type Request struct {
	// Source is inline TypeScript; File is a path. Exactly one.
	Source string
	File   string
	// SourceName is the name of the file Source was rendered from, when
	// the caller rendered a declared file itself. Language evidence
	// only (see runner.Options.SourceName); never an execution target.
	SourceName string
	Opts       Options
	// RunID, when set, is used instead of a fresh one: the daemon registers
	// a script's run for question correlation before the script starts.
	RunID string
	// CallSettings, when set, is the caller's call-settings header JSON
	// (X-Mcpx-Settings) for the request that asked for this run. It is
	// handed to the script as MCPX_SETTINGS so the generated client's
	// own calls carry it back to the daemon -- a per-call value the
	// caller set for the run (e.g. a shorter pool.callTimeout, #1864
	// item 4) governs the calls the run makes, not just the run's own
	// request.
	CallSettings string
}

// Sink receives frames in order. Returning an error stops the run, which is
// how a disconnected HTTP client kills the script it was watching.
type Sink func(Frame) error

// resolveExecTimeout applies the per-request timeout override rule
// (#2398): a caller may lower the operator's bound, never remove or
// raise it. A non-positive override is refused outright — the runner
// treats 0 as "no limit", so accepting one would silently delete the
// operator's exec.timeout. A positive override above the operator
// limit clamps to it (the ClampedBy principle, #1864). An operator
// limit of 0 is the operator's own no-limit choice: a positive
// override then applies unclamped, and no override leaves the run
// unbounded, exactly as the operator configured.
func resolveExecTimeout(limit time.Duration, requested string) (time.Duration, error) {
	if requested == "" {
		return limit, nil
	}
	d, err := time.ParseDuration(requested)
	if err != nil {
		return 0, fmt.Errorf("exec: timeout %q: %w", requested, err)
	}
	if d <= 0 {
		return 0, fmt.Errorf("exec: timeout %q: must be positive", requested)
	}
	if limit > 0 && d > limit {
		return limit, nil
	}
	return d, nil
}

// Run executes the script, building the runner options itself.
//
// This is the /v1 and MCP entry point: everything the caller can ask for
// arrives as Options and nothing is inherited from a terminal that is not
// there.
// resolveFile applies the one script-resolution rule to a request's File
// (#2168): a bare name is searched on the script search path exactly as the
// CLI searches it, and a miss names every directory searched. A path-shaped
// file passes through unchanged. The search is rooted at the caller's
// working directory when the request names one (Options.Cwd), and at this
// process's working directory otherwise — for the daemon, that is the
// project it was started for.
func (s *Service) resolveFile(req Request) (string, error) {
	r := s.Scripts
	if req.Opts.Cwd != "" {
		r.Dir = req.Opts.Cwd
	}
	return r.Resolve(req.File)
}

func (s *Service) Run(ctx context.Context, req Request, sink Sink) (*Result, error) {
	return s.RunWithOutputWriters(ctx, req, sink, nil, nil)
}

// RunWithOutputWriters executes the same request as Run while mirroring the
// runner's raw stdout and stderr to local writers. The daemon's legacy recipe
// result still exposes those streams separately; they are not added to the
// /v1/exec response schema.
func (s *Service) RunWithOutputWriters(
	ctx context.Context,
	req Request,
	sink Sink,
	stdout io.Writer,
	stderr io.Writer,
) (*Result, error) {
	if req.Source == "" && req.File == "" {
		return nil, errors.New("exec: need source or a file")
	}
	if req.Source == "" && req.File != "" {
		// Resolve here, before anything is built: /v1/exec's file field
		// used to pass straight into runner.Options.File unresolved, so
		// the same name that `mcpx run report` found was a missing raw
		// path on the daemon (#2168). Resolving the file (rather than
		// reading its text) is also what makes Options.Export work on
		// this path: the runner's launcher imports the resolved file
		// and calls the named export there, as it does locally.
		resolved, err := s.resolveFile(req)
		if err != nil {
			return nil, err
		}
		req.File = resolved
	}
	if s.Limits.SetupErr != nil {
		return nil, s.Limits.SetupErr
	}
	opts := req.Opts

	timeout, err := resolveExecTimeout(s.Limits.Timeout, opts.Timeout)
	if err != nil {
		return nil, err
	}

	clientSrc, err := s.Src.ClientModule(ctx, opts.NS)
	if err != nil {
		return nil, err
	}
	globals, _ := s.Src.Globals(ctx, opts.NS)
	// A run in another language gets that language's client instead
	// (#1917 Phase 2). The language rule is the runner's, so a request the
	// runner will treat as Python is exactly the request that fetches the
	// Python client.
	clients := map[string]runner.Client{}
	effectiveLanguage := firstNonEmpty(opts.Language, s.Limits.Language)
	clientLanguage := runner.ClientScriptLanguage(firstNonEmpty(req.File, req.SourceName), req.Source, effectiveLanguage)
	if clientLanguage == codegen.Roc.Name {
		if module, rocGlobals, cerr := s.Src.ClientModuleFor(ctx, codegen.Roc.Name, opts.NS); cerr == nil {
			clients[codegen.Roc.Name] = runner.Client{Module: module, Globals: rocGlobals}
		}
	}
	if clientLanguage == codegen.Python.Name {
		if module, pyGlobals, cerr := s.Src.ClientModuleFor(ctx, codegen.Python.Name, opts.NS); cerr == nil {
			clients[codegen.Python.Name] = runner.Client{Module: module, Globals: pyGlobals}
		}
	}

	capture := s.Limits.CaptureConsole
	if opts.CaptureConsole != nil {
		capture = *opts.CaptureConsole
	}
	checkJs := s.Limits.CheckJs
	if opts.CheckJs != nil {
		checkJs = *opts.CheckJs
	}
	ropts := runner.Options{
		Source:                 req.Source,
		File:                   req.File,
		SourceName:             req.SourceName,
		ClientSource:           clientSrc,
		GlobalsSource:          globals,
		Clients:                clients,
		WorkDir:                s.WorkDir,
		WorkRoot:               s.WorkRoot,
		Runtime:                firstNonEmpty(opts.Runtime, s.Limits.Runtime),
		Language:               effectiveLanguage,
		Interpreter:            firstNonEmpty(opts.Interpreter, s.Limits.Interpreter),
		CwdPolicy:              firstNonEmpty(opts.CwdPolicy, s.Limits.CwdPolicy),
		Devshell:               firstNonEmpty(opts.Devshell, s.Limits.Devshell),
		ConfigDir:              s.ConfigDir,
		Setup:                  s.Limits.Setup,
		Timeout:                timeout,
		Permissions:            firstNonEmpty(opts.Permissions, s.Limits.Permissions),
		CaptureConsole:         capture,
		TypeCheck:              firstNonEmpty(opts.TypeCheck, s.Limits.Typecheck),
		Compile:                firstNonEmpty(opts.Compile, s.Limits.Compile),
		TypeCheckOnError:       firstNonEmpty(opts.TypeCheckOnError, s.Limits.TypeCheckOnError),
		TypeCheckOnUnsupported: firstNonEmpty(opts.TypeCheckOnUnsupported, s.Limits.TypeCheckOnUnsupported),
		CheckJs:                checkJs,
		TypeCheckDefaulted:     opts.TypeCheck != "" && opts.TypeCheckDefaulted,
		Imports:                firstNonEmpty(opts.Imports, s.Limits.Imports),
		ImportsOnDynamic:       firstNonEmpty(opts.ImportsOnDynamic, s.Limits.ImportsOnDynamic),
		ImportsOnMissing:       firstNonEmpty(opts.ImportsOnMissing, s.Limits.ImportsOnMissing),
		ImportsCrossProject:    firstNonEmpty(opts.ImportsCrossProject, s.Limits.ImportsCrossProject),
		ImportsNetwork:         firstNonEmpty(opts.ImportsNetwork, s.Limits.ImportsNetwork),
		Launcher:               opts.Launcher,
		LauncherName:           opts.LauncherName,
		AllowRepeat:            opts.AllowRepeat,
		Export:                 opts.Export,
		Args:                   opts.Args,
		Dir:                    opts.Cwd,
		// Explicitly not the daemon's standard input. A script run on
		// somebody else's behalf reading the daemon's stdin would be reading
		// whatever started the daemon.
		Stdin:  strings.NewReader(opts.Stdin),
		Stdout: stdout,
		Stderr: stderr,
	}
	if req.RunID != "" || req.CallSettings != "" {
		ropts.Env = map[string]string{}
		if req.RunID != "" {
			ropts.Env["MCPX_RUN"] = req.RunID
		}
		if req.CallSettings != "" {
			ropts.Env["MCPX_SETTINGS"] = req.CallSettings
		}
	}
	if ph := opts.Phases; ph != nil {
		ropts.Phases = runner.Phases{Before: ph.Before, Prefix: ph.Prefix,
			OnSuccess: ph.OnSuccess, OnError: ph.OnError, Suffix: ph.Suffix}
	}
	if len(opts.Placeholders) > 0 {
		ropts.Placeholders = stringify(opts.Placeholders)
	}
	if req.Source != "" {
		prelude, perr := s.prelude(ctx, opts.NS, capture)
		if perr != nil {
			return nil, perr
		}
		ropts.Prelude = prelude
	}
	return s.RunWith(ctx, ropts, opts, sink)
}

// RunWith executes a script whose runner options the caller assembled.
//
// The CLI assembles its own, because `mcpx run` genuinely has more knobs than
// /v1/exec does -- launcher templates, phases, --keep, a typecheck mode -- and
// flattening all of that into the wire Options would make the wire type a
// mirror of one command's flag list. What must not be duplicated is the part
// after the process starts: which frames are produced, how artifacts are
// reconciled, when media is intercepted and how delivery is applied. That is
// all here, and it is the same code for both callers.
//
// Hooks the caller already set are chained rather than replaced, so the CLI
// keeps rendering logs to a terminal while the service collects the same
// records for the result.
func (s *Service) RunWith(ctx context.Context, ropts runner.Options, opts Options, sink Sink) (*Result, error) {
	// The wire dependency set becomes the runner's in RunWith, the one
	// boundary every caller (CLI, /v1, MCP) crosses, so no path can
	// accept deps and then drop them (#1913). This conversion is NOT
	// part of sink defaulting: callers that supply a sink (the
	// streaming CLI path, the daemon's execStream handler) were
	// silently losing their dependency sets when it was nested inside
	// `if sink == nil` (Codex review, PR #2589).
	// A /v1 or MCP caller can send explicit pins beside a manifest text
	// without the CLI's Resolve ever seeing the pair, so the conflict
	// rule is enforced again at this boundary — the one every caller
	// crosses — rather than trusting each surface to check (CodeRabbit
	// review, PR #2589). A contradicting pin is reported, never
	// silently resolved in the manifest's favour.
	if opts.Deps != nil && opts.Deps.Manifest != "" && len(opts.Deps.Packages) > 0 {
		var man struct {
			Dependencies         map[string]any `json:"dependencies"`
			DevDependencies      map[string]any `json:"devDependencies"`
			OptionalDependencies map[string]any `json:"optionalDependencies"`
		}
		if err := json.Unmarshal([]byte(opts.Deps.Manifest), &man); err != nil {
			return nil, fmt.Errorf("deps: parse transported manifest: %w", err)
		}
		want := map[string]string{}
		// Match deps.Load: production overrides development, and optional
		// requirements override both.
		for _, sec := range []map[string]any{man.DevDependencies, man.Dependencies, man.OptionalDependencies} {
			for name, v := range sec {
				if s, ok := v.(string); ok {
					want[name] = s
				}
			}
		}
		if conflicts := deps.Conflicts(opts.Deps.Packages, want); len(conflicts) > 0 {
			var parts []string
			for _, c := range conflicts {
				parts = append(parts, fmt.Sprintf("%s: explicit %s contradicts manifest %s",
					c.Name, c.Explicit, c.Manifest))
			}
			return nil, fmt.Errorf("deps: %s", strings.Join(parts, "; "))
		}
	}
	if opts.Deps != nil && ropts.Deps == nil {
		ropts.Deps = &runner.Deps{
			Packages:     opts.Deps.Packages,
			Manifest:     opts.Deps.Manifest,
			ManifestName: opts.Deps.ManifestName,
			ManifestDir:  opts.Deps.ManifestDir,
			PackageDirs:  opts.Deps.PackageDirs,
			Lockfile:     opts.Deps.Lockfile,
			LockfileName: opts.Deps.LockfileName,
			NPMRC:        opts.Deps.NPMRC,
			Source:       opts.Deps.Source,
			AutoInstall:  opts.Deps.AutoInstall,
		}
		for _, l := range opts.Deps.Lockfiles {
			ropts.Deps.Lockfiles = append(ropts.Deps.Lockfiles,
				runner.Lockfile{Name: l.Name, Content: l.Content})
		}
	}
	if sink == nil {
		sink = func(Frame) error { return nil }
	}
	if ropts.Env == nil {
		ropts.Env = map[string]string{}
	}
	runID := ropts.Env["MCPX_RUN"]
	if runID == "" {
		runID = NewRunID()
	}
	session := firstNonEmpty(opts.Session, ropts.Env["MCPX_SESSION"], "exec-"+runID)
	for k, v := range s.scriptEnv(runID, session, opts) {
		if _, taken := ropts.Env[k]; !taken {
			ropts.Env[k] = v
		}
	}

	res := &Result{RunID: runID, Emits: []json.RawMessage{}, Logs: []LogRecord{},
		Artifacts: []Artifact{}}

	if err := sink(Frame{Type: FrameStart, RunID: runID}); err != nil {
		return nil, err
	}

	// An error from the sink means the consumer has gone. It is recorded
	// rather than acted on immediately so that the run is torn down through
	// one path -- cancelling the context -- rather than by unwinding from
	// wherever the write happened to fail.
	runCtx, cancel := context.WithCancel(ctx)
	defer cancel()
	var callHistoryErr string
	if s.CallHistory != nil {
		if err := s.CallHistory.Begin(runCtx, runID); err != nil {
			callHistoryErr = err.Error()
		}
	}
	//
	// Serialised: the runner calls the stdout writer and the stderr record
	// hooks from separate goroutines, and an HTTP sink writing two frames at
	// once interleaves them on the wire (#270).
	var sinkErr error
	var sinkMu sync.Mutex
	emitFrame := func(f Frame) {
		sinkMu.Lock()
		defer sinkMu.Unlock()
		if sinkErr != nil {
			return
		}
		if err := sink(f); err != nil {
			sinkErr = err
			cancel()
		}
	}

	// The run's stream is registered for the calls the script is about
	// to make: the daemon's call path finds it by run id and reports
	// each call as a call frame, interleaved with the run's own output
	// exactly where it happened.
	unregisterCalls := func() {}
	unregisterDryRun := func() {}
	// Call frames are also retained for this run, so an outcome hook's
	// context can name the calls the script made (@calls for a prompt
	// hook, the calls field of a script hook's stdin context). Only the
	// hashed-arguments CallInfo is kept, never the arguments.
	var callsMu sync.Mutex
	var runCalls []CallInfo
	snapshotCalls := func() ([]CallInfo, string) {
		if s.CallHistory != nil && s.Calls == nil {
			callsMu.Lock()
			historyErr := callHistoryErr
			callsMu.Unlock()
			if historyErr != "" {
				return nil, historyErr
			}
			calls, err := s.CallHistory.Snapshot(runCtx, runID)
			if err != nil {
				return nil, err.Error()
			}
			return calls, ""
		}
		callsMu.Lock()
		defer callsMu.Unlock()
		return append([]CallInfo(nil), runCalls...), ""
	}
	if s.Calls != nil {
		unregisterCalls = s.Calls.Register(runID, func(f Frame) {
			if f.Call != nil {
				callsMu.Lock()
				runCalls = append(runCalls, *f.Call)
				callsMu.Unlock()
			}
			emitFrame(f)
		})
		if opts.DryRun {
			// Marked for the whole run: the daemon's call path
			// checks the registry before dispatching a call that
			// carries this run id, and answers it synthetically.
			unregisterDryRun = s.Calls.RegisterDryRun(runID)
			res.DryRun = true
		}
	}
	defer unregisterDryRun()
	// Safety net only: the explicit close below, before the terminal
	// frames, is the one that orders call frames ahead of them.
	defer unregisterCalls()

	var stdout strings.Builder
	priorStdout := ropts.Stdout
	ropts.Stdout = writerFunc(func(p []byte) (int, error) {
		stdout.Write(p)
		emitFrame(Frame{Type: FrameStdout, Text: string(p)})
		if priorStdout != nil {
			return priorStdout.Write(p)
		}
		return len(p), nil
	})

	// Hooks are resolved, and refused, before anything runs: a caller that
	// named a phase mcpx does not have should hear it now rather than after
	// paying for the script.
	hooks := s.hooksFor(opts.Hooks)
	if err := validateHooks(hooks, "hooks"); err != nil {
		return nil, err
	}
	hookCtx := hookContext{RunID: runID, Point: HookPointScript, Artifacts: []Artifact{}}
	var stderr *tailBuffer
	if ropts.Log == nil {
		// Records arrive on the script's stderr behind a sentinel; without a
		// writer the runner forwards stderr verbatim and they are never
		// parsed. Discarding the rendering is right for a caller that wants
		// the records as data.
		ropts.Log = logging.NewWriter(io.Discard, logging.FormatText, slog.LevelDebug)
		// Keep an error tail even when an internal caller also asks for the
		// raw stream. A script that exits non-zero is not an error to the
		// runner, so discarding stderr would leave its caller without the
		// reason; mirroring preserves both the legacy stream and this
		// service's bounded diagnostic.
		stderr = &tailBuffer{limit: defaults.ExecStderrLimit}
		if ropts.Stderr == nil {
			ropts.Stderr = stderr
		} else {
			ropts.Stderr = io.MultiWriter(ropts.Stderr, stderr)
		}
	}

	priorLogs := ropts.CollectLogs
	ropts.CollectLogs = func(r logging.Record) {
		rec := LogRecord{
			Time:    r.Time.Format(time.RFC3339Nano),
			Level:   logging.LevelName(r.Level),
			Message: r.Msg,
			Attrs:   r.Attrs,
		}
		res.Logs = append(res.Logs, rec)
		if s.Logs != nil {
			s.Logs(r)
		}
		emitFrame(Frame{Type: FrameLog, Level: rec.Level, Message: rec.Message, Attrs: rec.Attrs})
		if priorLogs != nil {
			priorLogs(r)
		}
	}
	var finalValue json.RawMessage
	var finalCaptured bool
	priorFinal := ropts.OnFinal
	ropts.OnFinal = func(v logging.Streamed) {
		finalValue, finalCaptured = v.Value, true
		if priorFinal != nil {
			priorFinal(v)
		}
	}
	// script.resultBudget (#21058): an emitted or final value over the
	// budget is stored as an artifact and replaced by its envelope, so
	// both the frame and the Result carry the small form.
	spill := func(v json.RawMessage, name string) json.RawMessage {
		out, meta, err := spillResult(s.Store, s.Limits.ResultBudget, v, name, runID, session)
		if err != nil {
			rec := LogRecord{Time: time.Now().Format(time.RFC3339Nano), Level: "warn", Message: err.Error()}
			res.Logs = append(res.Logs, rec)
			emitFrame(Frame{Type: FrameLog, Level: rec.Level, Message: rec.Message})
		}
		if meta != nil {
			art := Artifact{Meta: *meta}
			res.Artifacts = append(res.Artifacts, art)
			frameArt := art
			emitFrame(Frame{Type: FrameArtifact, Artifact: &frameArt})
		}
		return out
	}
	priorResult := ropts.OnResult
	ropts.OnResult = func(v logging.Streamed) {
		v.Value = spill(v.Value, fmt.Sprintf("emit-%d.json", len(res.Emits)+1))
		res.Emits = append(res.Emits, v.Value)
		emitFrame(Frame{Type: FrameEmit, Value: v.Value})
		if priorResult != nil {
			priorResult(v)
		}
	}
	// `before` hooks run once the run's own writers are in place, so a hook
	// that logs or emits reaches the same stream the script would.
	var beforeRefusal string
	if before := phaseHooks(hooks, HookBefore); len(before) > 0 {
		hookCtx.Phase = HookBefore
		for _, run := range s.runHooks(runCtx, HookBefore, before, hookCtx, ropts, res, emitFrame) {
			if run.Refusal != "" && beforeRefusal == "" {
				beforeRefusal = run.Refusal
			}
		}
	}
	// A before hook is a snippet too, and the runner rewrote its
	// final expression like any other: its capture must not become
	// the main script's answer (CODE-19). The main run starts from
	// a clean capture.
	finalValue, finalCaptured = nil, false
	priorArtifact := ropts.OnArtifact
	ropts.OnArtifact = func(a logging.Artifacted) {
		// Re-read from the store so the frame carries what the daemon
		// recorded rather than what the script said, which is the difference
		// between a fact and a claim.
		art := s.lookup(a.ID, a.Name)
		res.Artifacts = append(res.Artifacts, art)
		frameArt := art
		emitFrame(Frame{Type: FrameArtifact, Artifact: &frameArt})
		if priorArtifact != nil {
			priorArtifact(a)
		}
	}

	// The runner's non-fatal preflight diagnostics -- a check warning
	// under checkOnError=warn, an import noted rather than fatal -- are
	// written to Stderr, and this service captures Stderr in the tail
	// buffer it only surfaces on a non-zero exit. On a successful run
	// the diagnostic would vanish, leaving the `warn` policy
	// indistinguishable from `run` for a remote caller. Route each one
	// through the result and the frame stream as well, so /v1 exec and
	// MCP callers receive it either way (Codex review, PR #6111).
	ropts.OnWarning = func(msg string) {
		rec := LogRecord{
			Time:    time.Now().Format(time.RFC3339Nano),
			Level:   logging.LevelName(slog.LevelWarn),
			Message: msg,
			Attrs:   map[string]any{"stage": "preflight"},
		}
		res.Logs = append(res.Logs, rec)
		emitFrame(Frame{Type: FrameLog, Level: rec.Level, Message: rec.Message, Attrs: rec.Attrs})
	}

	// Session release happens after every hook has run, not here: the
	// daemon wires Release to stopping the session's caller-private
	// instances, and an onSuccess/onError/suffix hook may still need the
	// servers the script used -- or start ones that this release must also
	// stop. One closure, called on every exit path below.
	release := func() {
		if s.Release != nil && session != "" && !opts.BorrowSession {
			relCtx, relCancel := context.WithTimeout(context.WithoutCancel(ctx), defaults.ShutdownGrace)
			_ = s.Release(relCtx, session)
			relCancel()
		}
	}
	if beforeRefusal != "" {
		// An ask prompt hook refused this run (#15809): the script
		// never starts, so there is no result frame and no calls —
		// the refusal reason is the run's error. Suffix hooks still
		// run, as on the never-started path below.
		res.Error = beforeRefusal
		res.ErrorKind = FailureNotStarted
		res.ExitCode = 1
		emitFrame(Frame{Type: FrameError, Error: beforeRefusal})
		if hs := phaseHooks(hooks, HookSuffix); len(hs) > 0 {
			hookCtx.Phase = HookSuffix
			hookCtx.Error = res.Error
			hookCtx.Diagnostic = hookDiagnostic(res.Error)
			hookCtx.ExitCode = res.ExitCode
			s.runHooks(runCtx, HookSuffix, hs, hookCtx, ropts, res, emitFrame)
		}
		release()
		code := res.ExitCode
		emitFrame(Frame{Type: FrameEnd, ExitCode: &code})
		return res, errors.New(beforeRefusal)
	}
	rres, rerr := runner.Run(runCtx, ropts)
	// Close call-frame delivery before the terminal frames below:
	// unregistering drains a report already in flight (a tool request
	// finishing just as the script exits or times out) so its call
	// frame lands here, in order, and drops any report that comes
	// later — nothing may be written to the stream after end.
	unregisterCalls()
	unregisterDryRun()
	if sinkErr != nil {
		// The consumer left. Nothing more can be delivered, and the script
		// has already been killed by the cancelled context.
		release()
		return res, sinkErr
	}
	if rres == nil {
		// The script never started: a missing runtime, an unreadable
		// launcher, a type error found before execution. The result carries
		// it for a caller reading one document, and the error is returned as
		// well for a caller that expects a failed command to fail.
		msg := "the script did not start"
		if rerr != nil {
			msg = rerr.Error()
		}
		res.Error = msg
		res.ErrorKind = FailureNotStarted
		if errors.Is(rerr, context.DeadlineExceeded) {
			// The run's bound expired before the script started -- a
			// dependency install or a directory-lock wait in runner
			// preflight: a timeout, not a startup failure, so a caller
			// deciding whether to retry sees the true kind (Codex
			// review, PR #9205). The runner preserves the deadline
			// signal on those preflight errors for exactly this check.
			res.ErrorKind = FailureTimeout
			res.TimedOut = true
		}
		res.ExitCode = 1
		emitFrame(Frame{Type: FrameError, Error: msg})
		// Suffix is documented as running on both paths: a `before` hook
		// that allocated something is owed its cleanup even when the main
		// script never started (a type error, an unreadable launcher).
		if hs := phaseHooks(hooks, HookSuffix); len(hs) > 0 {
			hookCtx.Phase = HookSuffix
			hookCtx.Error = res.Error
			hookCtx.Diagnostic = hookDiagnostic(res.Error)
			hookCtx.ExitCode = res.ExitCode
			s.runHooks(runCtx, HookSuffix, hs, hookCtx, ropts, res, emitFrame)
		}
		release()
		code := res.ExitCode
		emitFrame(Frame{Type: FrameEnd, ExitCode: &code})
		if rerr == nil {
			rerr = errors.New(msg)
		}
		return res, rerr
	}
	res.Stdout = stdout.String()
	res.ExitCode = rres.ExitCode
	res.DurationMs = rres.Duration.Milliseconds()
	res.Runtime = rres.Runtime
	res.TimedOut = rres.TimedOut
	res.Notice = rres.Notice
	if rerr != nil {
		res.Error = rerr.Error()
	}
	// A non-zero exit is not an error to the runner, so if nothing above
	// explained it, the script's own message is the explanation.
	if res.Error == "" && res.ExitCode != 0 && stderr != nil {
		if msg := strings.TrimSpace(stripANSI(stderr.String())); msg != "" {
			// Recorded, not emitted: an onError hook below may replace
			// this error with a result, and a consumer must never see
			// an error frame for an outcome that was replaced. The one
			// error frame is emitted after the hooks, with the final
			// error text.
			res.Error = msg
		}
	}

	if res.Error == "" && res.ExitCode != 0 {
		// A script that exits nonzero without writing anything -- the
		// plain `process.exit(1)` -- has still failed: without an error
		// here it would be classified onSuccess and its onError hooks
		// would never run. The exit status itself is the context.
		res.Error = fmt.Sprintf("script exited with code %d", res.ExitCode)
	}

	// A script whose stdout is JSON almost always means it as its answer, so
	// it is offered parsed as well as raw. The same rule `mcpx --json run`
	// has always followed, kept identical so the two agree. The parsed
	// value is remembered so the truncation below can tell a
	// stdout-derived Result from a hook replacement.
	var stdoutParsed any
	haveStdoutParsed := false
	if trimmed := strings.TrimSpace(res.Stdout); trimmed != "" {
		var parsed any
		if json.Unmarshal([]byte(trimmed), &parsed) == nil {
			res.Result = parsed
			res.ResultPresent = true
			stdoutParsed, haveStdoutParsed = parsed, true
		}
	}

	// A snippet's final top-level expression is its result
	// (CODE-19): the runner rewrote it to report through the record
	// channel, and what it reported outranks the stdout parse --
	// the expression is the deliberate answer, stdout is what the
	// script printed along the way. The outcome hooks below still
	// see (and may replace) this result.
	if finalCaptured {
		finalValue = spill(finalValue, "result.json")
		var v any
		if err := json.Unmarshal(finalValue, &v); err == nil {
			res.Result = v
			res.ResultPresent = true
			stdoutParsed, haveStdoutParsed = nil, false
		}
	}

	// `onSuccess` and `onError` finish before the result or error frame, so
	// the answer a consumer reads is the final one (0001 rule 1). Advice a
	// hook gives on the failing path is attached to the error it saw.
	hookCtx.Result, hookCtx.Error = res.Result, res.Error
	hookCtx.Diagnostic = hookDiagnostic(res.Error)
	hookCtx.ExitCode, hookCtx.DurationMs = res.ExitCode, res.DurationMs
	hookCtx.Artifacts = res.Artifacts
	hookCtx.Calls, hookCtx.CallsError = snapshotCalls()
	phase := HookOnSuccess
	if res.Error != "" {
		phase = HookOnError
	}
	if hs := phaseHooks(hooks, phase); len(hs) > 0 {
		hookCtx.Phase = phase
		for _, run := range s.runHooks(runCtx, phase, hs, hookCtx, ropts, res, emitFrame) {
			if phase == HookOnError && !run.Failed && run.Out.Advise != "" && res.Error != "" {
				res.Error = strings.TrimSpace(res.Error + "\n" + run.Out.Advise)
			}
		}
	}

	// Anything the script -- or a post-execution hook -- registered that
	// did not reach the stderr channel (a crash after the upload, a runtime
	// that buffered the last line) is still in the index. Reconciled only
	// now, after the outcome hooks, so artifacts a hook produced are in
	// the result and delivered like the script's own.
	s.reconcile(res, runID)

	if s.Limits.InterceptImages && opts.WantsArtifacts() {
		s.interceptMedia(res, runID, session)
	}

	if err := s.deliver(res, opts); err != nil {
		res.Error = strings.TrimSpace(res.Error + "\n" + err.Error())
		hookCtx.Error = res.Error
	}

	// The kind is classified last, from the final outcome: an onError
	// hook may have replaced the error with a result (then there is
	// no kind), and the delivery step may have added its own failure
	// to the text.
	res.ErrorKind = failureKind(res, true)

	if res.Error != "" {
		emitFrame(Frame{Type: FrameError, Error: res.Error})
	} else if res.Result != nil || res.ResultPresent {
		b, merr := json.Marshal(res.Result)
		if merr == nil {
			emitFrame(Frame{Type: FrameResult, Value: b})
		}
	}

	// `suffix` runs either way, after the outcome and before the end frame.
	// It cannot change the outcome; an `apply` from one is reported as
	// dropped rather than honoured.
	if hs := phaseHooks(hooks, HookSuffix); len(hs) > 0 {
		hookCtx.Phase = HookSuffix
		hookCtx.Result, hookCtx.Error = res.Result, res.Error
		hookCtx.Calls, hookCtx.CallsError = snapshotCalls()
		s.runHooks(runCtx, HookSuffix, hs, hookCtx, ropts, res, emitFrame)
	}

	release()

	code := res.ExitCode
	emitFrame(Frame{Type: FrameEnd, ExitCode: &code, DurationMs: res.DurationMs})

	// Bodies last, and only when asked for. This is the whole point of the
	// ordering: a consumer that has read the result may disconnect here and
	// pay nothing for artifacts it does not want.
	if deliveryOf(opts, s.Limits) == DeliveryStream {
		s.streamBodies(res, opts, emitFrame)
	}

	// CODE-16 (#1937): the Result boundary is where returned stdout is
	// capped, so every surface that returns a run -- CLI, /v1, MCP --
	// sees the same capped stdout. Internal consumers above (the JSON
	// answer parse, hooks) worked on the full text; only what is
	// handed back is bounded. Full output is unchanged wherever a
	// full record already exists.
	if capped, truncated := truncateStdout(res.Stdout, s.Limits.StdoutLimit); truncated {
		res.Stdout = capped
		res.StdoutTruncated = true
		// A Result that is still the stdout parse must not survive
		// as a side channel around the cap: renderers (renderExec)
		// treat a Result that no longer matches stdout as a hook
		// replacement and re-present it in full. A hook replacement
		// -- a value that differs from the stdout parse -- is the
		// hook's own answer and is preserved.
		if haveStdoutParsed && res.Result != nil {
			if rb, err := json.Marshal(res.Result); err == nil {
				if pb, err := json.Marshal(stdoutParsed); err == nil && string(rb) == string(pb) {
					res.Result = nil
					// Presence described the discarded result; it
					// must not survive it, or consumers would
					// present the discard as a deliberate null
					// (CODE-19 review, PR #9344).
					res.ResultPresent = false
				}
			}
		}
	}
	return res, sinkErr
}

// scriptEnv is everything the script and the generated client read out of the
// environment.
func (s *Service) scriptEnv(runID, session string, opts Options) map[string]string {
	env := map[string]string{
		"MCPX_SESSION":  session,
		"MCPX_ENDPOINT": s.Endpoint,
		"MCPX_SOCKET":   s.Socket,
		"MCPX_RUN":      runID,
		// The script does not ask where it is running; artifact() does, and
		// only to choose between handing over a path and handing over bytes.
		// Both produce the same artifact.
		"MCPX_ARTIFACTS_LOCAL": boolEnv(s.Local),
		"MCPX_SESSION_ID":      session,
		"MCPX_PID":             strconv.Itoa(os.Getpid()),
		// PM-12 (#1942): whether this run's session is ephemeral -- it
		// has exactly one user and its session-scoped instances may be
		// released the moment the run ends. The CLI path sets this in
		// its runner env (which wins over this map in RunWith); the
		// /v1/exec path never set it anywhere, so the generated client
		// never sent x-mcpx-ephemeral, ReleaseCaller never saw an
		// ephemeral caller, and browsers waited for idle reaping.
		// The rule is the CLI's: ephemeral unless the caller NAMED a
		// session -- a named session may be shared with a sibling run
		// and must outlive this one. A session execsvc minted for this
		// run (exec-<runID>, or one the CLI minted) is not named here.
		"MCPX_EPHEMERAL": boolEnv(opts.Session == ""),
	}
	if s.BearerToken != "" {
		env["MCPX_TRANSPORT_BEARER_TOKEN"] = s.BearerToken
	}
	if opts.Cwd != "" {
		env["MCPX_CWD"] = opts.Cwd
	}
	for k, v := range opts.Env {
		env[k] = v
	}
	return env
}

func (s *Service) prelude(ctx context.Context, ns []string, capture bool) (string, error) {
	names, err := s.Src.Namespaces(ctx, ns)
	if err != nil {
		return "", err
	}
	return Prelude(names, capture), nil
}

// Prelude imports the client and binds every namespace as a bare identifier.
//
// Exported because the CLI builds the same thing for its local path, and two
// preludes would mean a snippet that compiles in one place and not the other.
func Prelude(names []string, captureConsole bool) string {
	var b strings.Builder
	b.WriteString("// --- mcpx prelude (generated) ---\n")
	fmt.Fprintf(&b, "import tools, { call, readResource, artifact, log, emit, ToolError, "+
		"installGlobals, captureConsole } from %q;\n", "./"+runner.ClientFileName)
	b.WriteString("installGlobals();\n")
	if captureConsole {
		b.WriteString("captureConsole();\n")
	}
	if len(names) > 0 {
		fmt.Fprintf(&b, "const { %s } = tools;\n", strings.Join(names, ", "))
	}
	b.WriteString("void [tools, call, readResource, artifact, log, emit, ToolError")
	for _, n := range names {
		b.WriteString(", " + n)
	}
	b.WriteString("];\n// --- end prelude ---\n\n")
	return b.String()
}

// lookup reads back what the store recorded for an artifact the script
// announced.
func (s *Service) lookup(id, name string) Artifact {
	if s.Store != nil && id != "" {
		if m, err := s.Store.Get(id); err == nil {
			return Artifact{Meta: m}
		}
	}
	// The store lost it, or there is no store. A name and an id is still
	// more useful than silence: it says what the script thought it made.
	return Artifact{Meta: artifacts.Meta{ID: id, Name: name, URI: artifacts.URI(id)}}
}

// reconcile adds anything in the index for this run that the stream missed.
func (s *Service) reconcile(res *Result, runID string) {
	if s.Store == nil {
		return
	}
	known := map[string]bool{}
	for _, a := range res.Artifacts {
		known[a.ID] = true
	}
	list, err := s.Store.List(artifacts.Filter{Run: runID, Limit: defaults.ArtifactListLimit})
	if err != nil {
		return
	}
	// Oldest first, so the result lists them in the order the script made
	// them rather than in the index's newest-first order.
	for i := len(list) - 1; i >= 0; i-- {
		if !known[list[i].ID] {
			res.Artifacts = append(res.Artifacts, Artifact{Meta: list[i]})
		}
	}
}

// deliver applies the caller's terms to every artifact in the result.
func (s *Service) deliver(res *Result, opts Options) error {
	if len(res.Artifacts) == 0 || s.Store == nil {
		return nil
	}
	if !opts.WantsArtifacts() {
		// The caller never said it could receive them. The metadata stays --
		// it is small, and knowing a file exists is the difference between
		// fetching it later and never knowing it was there.
		return nil
	}
	mode := deliveryOf(opts, s.Limits)
	dir := ""
	if opts.Artifacts != nil {
		dir = firstNonEmpty(opts.Artifacts.Dir, opts.Artifacts.SharedFs)
	}
	var errs []string
	for i := range res.Artifacts {
		a := &res.Artifacts[i]
		if dir != "" {
			// A shared filesystem lets the caller read the destination directly.
			// Export still copies bytes from the store into that directory; this
			// avoids a later transfer, not filesystem I/O.
			p, err := s.Store.Export(a.Meta, dir)
			if err != nil {
				errs = append(errs, fmt.Sprintf("%s: %v", a.Name, err))
				continue
			}
			a.Path = p
			continue
		}
		if mode == DeliveryInline && s.withinInline(a.Meta, opts) {
			b, _, err := s.Store.Bytes(a.ID)
			if err != nil {
				errs = append(errs, fmt.Sprintf("%s: %v", a.Name, err))
				continue
			}
			a.Data = base64.StdEncoding.EncodeToString(b)
		}
	}
	if len(errs) > 0 {
		return errors.New("artifact delivery: " + strings.Join(errs, "; "))
	}
	return nil
}

// withinInline reports whether an artifact is small enough to be base64'd
// into the result, honouring both the caller's ceiling and the store's.
func (s *Service) withinInline(m artifacts.Meta, opts Options) bool {
	limit := s.Limits.InlineMaxBytes
	if opts.Artifacts != nil && opts.Artifacts.MaxBytes > 0 && opts.Artifacts.MaxBytes < limit {
		limit = opts.Artifacts.MaxBytes
	}
	return limit <= 0 || m.Size <= limit
}

// streamBodies sends artifact bodies after the end frame.
func (s *Service) streamBodies(res *Result, opts Options, emit func(Frame)) {
	if s.Store == nil {
		return
	}
	chunk := s.Limits.ChunkBytes
	if chunk <= 0 {
		chunk = defaults.ArtifactChunkBytes
	}
	for _, a := range res.Artifacts {
		if a.Path != "" {
			continue // already on a disk the caller can read
		}
		if opts.Artifacts != nil && opts.Artifacts.MaxBytes > 0 && a.Size > opts.Artifacts.MaxBytes {
			continue // larger than the caller agreed to receive
		}
		f, _, err := s.Store.OpenBody(a.ID)
		if err != nil {
			emit(Frame{Type: FrameError, ID: a.ID, Error: err.Error()})
			continue
		}
		buf := make([]byte, chunk)
		seq := 0
		for {
			n, rerr := f.Read(buf)
			if n > 0 {
				emit(Frame{Type: FrameArtifactData, ID: a.ID, Seq: seq,
					Data: base64.StdEncoding.EncodeToString(buf[:n])})
				seq++
			}
			if rerr != nil {
				break
			}
		}
		_ = f.Close()
		emit(Frame{Type: FrameArtifactEnd, ID: a.ID})
	}
}

func deliveryOf(opts Options, lim Limits) string {
	if opts.Artifacts != nil && opts.Artifacts.Delivery != "" {
		return opts.Artifacts.Delivery
	}
	if lim.Delivery != "" {
		return lim.Delivery
	}
	return DeliveryReference
}

// NewRunID identifies one execution, for the artifact index and the frames.
func NewRunID() string {
	return strings.TrimPrefix(artifacts.NewID(), "art-")[:16]
}

func firstNonEmpty(v ...string) string {
	for _, s := range v {
		if s != "" {
			return s
		}
	}
	return ""
}

func boolEnv(b bool) string {
	if b {
		return "1"
	}
	return "0"
}

// stringify renders caller-supplied placeholder values as the strings a
// launcher template substitutes.
//
// A string is used verbatim; anything else is JSON. A caller passing an
// object means it to appear as an object literal in the generated program,
// and JSON is a subset of what a TypeScript source position accepts.
func stringify(in map[string]any) map[string]string {
	out := make(map[string]string, len(in))
	for k, v := range in {
		if s, ok := v.(string); ok {
			out[k] = s
			continue
		}
		b, err := json.Marshal(v)
		if err != nil {
			continue
		}
		out[k] = string(b)
	}
	return out
}

type writerFunc func([]byte) (int, error)

func (f writerFunc) Write(p []byte) (int, error) { return f(p) }

// ArtifactsDirFor is where the CLI writes artifacts when asked for a
// directory relative to a working directory.
func ArtifactsDirFor(cwd, dir string) string {
	if dir == "" || filepath.IsAbs(dir) {
		return dir
	}
	return filepath.Join(cwd, dir)
}

// tailBuffer keeps the last limit bytes written to it.
//
// The tail rather than the head: a stack trace ends with the line that
// matters, and a script that floods stderr floods it from the start.
// truncateStdout caps s at limit bytes, keeping the head and ending
// with a marker that names the dropped byte count, so truncation is
// visible, never silent. The returned string is at most limit bytes
// for EVERY positive limit, including one smaller than the marker
// itself (then the marker prefix alone fills the budget). A limit
// <= 0, or a string that already fits, is returned unchanged with
// truncated=false. The cut backs off to a UTF-8 rune boundary so it
// never splits a multi-byte rune.
func truncateStdout(s string, limit int64) (string, bool) {
	if limit <= 0 || int64(len(s)) <= limit {
		return s, false
	}
	marker := func(kept int) string {
		return fmt.Sprintf("\n[mcpx: stdout truncated -- kept %d of %d bytes, dropped %d bytes; raise exec.maxOutputBytes to see more]", kept, len(s), len(s)-kept)
	}
	// The limit is a hard bound: when it cannot hold even the marker
	// (kept = 0 is the shortest form), the marker's own prefix is the
	// most informative thing that fits.
	if int(limit) <= len(marker(0)) {
		return marker(0)[:int(limit)], true
	}
	kept := int(limit) - len(marker(int(limit)))
	// The marker's own length depends on kept's digit count; settle
	// it. Each step is O(1): runeBoundary inspects only the last few
	// bytes (see below), never the whole prefix.
	for i := 0; i < 8; i++ {
		kept = runeBoundary(s, kept)
		want := int(limit) - len(marker(kept))
		if want == kept {
			break
		}
		kept = want
	}
	kept = runeBoundary(s, kept)
	for kept > 0 && kept+len(marker(kept)) > int(limit) {
		kept = runeBoundary(s, kept-1)
	}
	return s[:kept] + marker(kept), true
}

// runeBoundary returns kept, reduced by at most a few bytes so the
// cut does not split a multi-byte rune at the end of s[:kept]. It
// decodes only the last rune: an invalid byte EARLIER in s must not
// drag the cut back over the whole prefix (validating the shrinking
// prefix per dropped byte is quadratic on the arbitrary non-UTF-8
// bytes a subprocess can emit).
func runeBoundary(s string, kept int) int {
	for i := 0; i < utf8.UTFMax && kept > 0; i++ {
		if s[kept-1] < utf8.RuneSelf {
			break // ASCII: the cut is already on a boundary
		}
		if _, size := utf8.DecodeLastRuneInString(s[:kept]); size > 1 {
			break // the last rune is complete (or a real U+FFFD)
		}
		kept-- // split rune or stray byte: retreat one byte
	}
	return kept
}

type tailBuffer struct {
	limit int
	buf   []byte
}

func (t *tailBuffer) Write(p []byte) (int, error) {
	n := len(p)
	if t.limit > 0 && len(p) > t.limit {
		p = p[len(p)-t.limit:]
	}
	t.buf = append(t.buf, p...)
	if t.limit > 0 && len(t.buf) > t.limit {
		t.buf = t.buf[len(t.buf)-t.limit:]
	}
	return n, nil
}

func (t *tailBuffer) String() string {
	if t == nil {
		return ""
	}
	return string(t.buf)
}

// ansi matches the escape sequences a runtime colours its errors with.
//
// Deno writes them whenever it thinks it has a terminal, and this reaches a
// caller as JSON, where they are noise an agent has to read past.
var ansi = regexp.MustCompile(`\x1b\[[0-9;]*[a-zA-Z]`)

func stripANSI(s string) string { return ansi.ReplaceAllString(s, "") }
