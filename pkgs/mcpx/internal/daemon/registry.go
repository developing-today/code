package daemon

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"net/http"
	"os"
	"path/filepath"
	"reflect"
	"sort"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/catalog"
	"github.com/developing-today/code/pkgs/mcpx/internal/codegen"
	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/diagnose"
	"github.com/developing-today/code/pkgs/mcpx/internal/elicit"
	"github.com/developing-today/code/pkgs/mcpx/internal/events"
	"github.com/developing-today/code/pkgs/mcpx/internal/logstore"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpserver"
	"github.com/developing-today/code/pkgs/mcpx/internal/nearmiss"
	"github.com/developing-today/code/pkgs/mcpx/internal/policy"
	"github.com/developing-today/code/pkgs/mcpx/internal/pool"
	"github.com/developing-today/code/pkgs/mcpx/internal/secrets"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

// Registry holds one pool per configured server plus the schema cache.
//
// Discovery (`ls`, `types`, `search`) is answered entirely from the cache, so
// it never blocks on a child process and never pays a tools/list round trip.
// Child processes start on first actual tool call.
type Registry struct {
	// Events receives what the registry notices. Nil is permitted, so a
	// registry built for a test does not need a bus.
	Events *events.Bus
	// broker holds questions servers ask back.
	broker *elicit.Broker

	cfg   *config.Config
	paths Paths
	hash  string

	// reloadMu serializes configuration swaps with asynchronous cleanup from
	// earlier swaps. A cleanup must not remove sessions created by a later
	// reload that re-adds the same server name.
	reloadMu sync.Mutex
	// pendingSessionCleanup protects persisted records until the removed
	// pool has drained and can terminate them with its last live config.
	// Access is serialized by reloadMu.
	pendingSessionCleanup map[string]int
	mu                    sync.RWMutex
	// pools may be shared between names; views never are. A view carries the
	// per-name presentation -- namespace, tool subset, prelude, profiles --
	// that must not follow the shared process.
	pools map[string]*pool.Pool
	views map[string]*config.Resolved
	order []string

	vectorIdx     *catalog.VectorIndex
	embedder      catalog.Embedder
	feedbackStore *logstore.FeedbackStore

	// deadRuleWarned records argument rules (#1986) already warned
	// about as matching no known tool, keyed server + rule key, so a
	// dead rule warns once per registry lifetime instead of on every
	// catalog observation.
	deadRuleWarned sync.Map
	// deadRulePending records servers whose catalog changed
	// (list_changed) since the last dead-rule check. The check itself
	// is deferred to the next genuine catalog observation, so the
	// notification handler never acquires a pool instance just for
	// this diagnostic (see noteDeadRuleRecheck).
	deadRulePending sync.Map

	sessMu sync.Mutex
	leases map[string]*leaseState

	// asks correlates a question a server asked back to the call that
	// provoked it. Built up front rather than on first use: a question can
	// arrive from any pool at any time, and a table created lazily would be
	// read by that goroutine while another wrote it.
	asks *askTable

	testTools []ToolInfo

	logf     func(string, ...any)
	degraded sync.Map

	// consumer is the policy for questions mcpx raises about its own
	// behaviour, and history is what it knows about schemas that changed.
	// Both are set by the daemon once settings have been resolved; the zero
	// values mean "ask nothing, remember nothing", which is what a registry
	// built for a test should do.
	consumer ConsumerPolicy
	history  *diagnose.History
	// set is the daemon's resolved configuration, so the registry reads a
	// knob at the moment it needs it rather than from a copy taken at
	// startup. That is what makes daemon.leaseTTL changeable at runtime.
	set *settings.Set

	// hooks is what InstallHooks attached, kept so that a pool created by a
	// later reload gets the same wiring. Without it, a server added at
	// runtime would be the one server whose events nobody hears.
	hooks *pool.Hooks

	// secrets holds the values given at runtime and board the requests that
	// wait for them. Both are memory only; see internal/secrets.
	secrets *secrets.Store
	board   *secrets.Board
	// writeLedger persists post-dispatch calls whose outcome could not be
	// established, so a restart cannot make a retry silently unsafe.
	writeLedger *WriteLedger

	// scriptRun executes a file-backed tool view (#1933 slice 2). It is
	// installed by the daemon, which owns the exec service; a registry
	// built directly by a test may leave it nil.
	scriptRun func(ctx context.Context, tool string, view config.ToolView, values map[string]any, session string) (json.RawMessage, error)
}

// leaseState remembers which pool keys a caller created, so releasing a
// caller can stop exactly those instances.
type leaseState struct {
	lastSeen time.Time
	// owned maps server name to the scope key that caller resolved to, for
	// keys this caller alone can be using.
	owned map[string]string
	// owner is the per-user daemon key whose call created this lease, ""
	// for the daemon owner. Only that key, or the daemon owner, may release
	// or kill the lease (#21056). It is fixed at creation: a later call from
	// another key under the same handle joins the lease but does not take it.
	owner string
}

// cacheFile is the persisted schema cache.
type cacheFile struct {
	Version    string                  `json:"version"`
	ConfigHash string                  `json:"configHash"`
	SavedAt    time.Time               `json:"savedAt"`
	Servers    map[string]*cachedEntry `json:"servers"`
}

type cachedEntry struct {
	Tools     []mcpclient.Tool     `json:"tools"`
	Resources []mcpclient.Resource `json:"resources"`
	// Prompts are cached like the rest. Without them a restarted daemon
	// loaded this file, counted itself warm, and served no prompts at all:
	// `mcpx prompts` said "No prompts" for a server that publishes them,
	// and prompts/get and completion/complete failed against it.
	Prompts      []mcpclient.Prompt `json:"prompts"`
	Instructions string             `json:"instructions,omitempty"`
	FetchedAt    time.Time          `json:"fetchedAt"`
	// Deadline and Scope are the catalogue's freshness and visibility
	// as fetched (#1603). Deadline is absolute — a TTL would let a
	// restart extend freshness — and Scope is the cacheScope wire
	// value ("private" or "public"; empty means public). SaveCache
	// never writes a private entry and loadCache never seeds one; the
	// fields exist so a public entry round-trips its deadline/scope.
	Deadline time.Time `json:"deadline,omitempty"`
	Scope    string    `json:"scope,omitempty"`
}

// cacheVersion identifies the shape of the cached types. It used to be a
// hand-bumped integer: adding a field to a cached entry parses cleanly
// against an old file and leaves the field empty, which presented as the
// destructive-call policy silently never firing — the annotations were
// there upstream and absent from the cache nobody had reason to
// invalidate. The version is now derived from the cached types themselves
// (cacheShapeVersion), so a file written by a differently-shaped build
// fails the version check in loadCache and is ignored — invalidated, never
// silently served with empty fields.
var cacheVersion = cacheShapeVersion()

// cacheShapeVersion hashes the JSON shape of cachedEntry and every struct
// type reachable from it: type names, field JSON names and field types.
// Adding, removing, renaming or retyping a field anywhere in that graph
// changes the version.
func cacheShapeVersion() string {
	var b strings.Builder
	seen := map[reflect.Type]bool{}
	var walk func(t reflect.Type)
	walk = func(t reflect.Type) {
		for t.Kind() == reflect.Pointer || t.Kind() == reflect.Slice ||
			t.Kind() == reflect.Array || t.Kind() == reflect.Map {
			if t.Kind() == reflect.Map {
				walk(t.Key())
			}
			t = t.Elem()
		}
		if t.Kind() != reflect.Struct || seen[t] {
			return
		}
		seen[t] = true
		fmt.Fprintf(&b, "struct %s.%s\n", t.PkgPath(), t.Name())
		for i := 0; i < t.NumField(); i++ {
			f := t.Field(i)
			fmt.Fprintf(&b, "  %s %s %s\n", f.Tag.Get("json"), f.Name, f.Type.String())
			walk(f.Type)
		}
	}
	walk(reflect.TypeOf(cachedEntry{}))
	sum := sha256.Sum256([]byte(b.String()))
	return "shape-" + hex.EncodeToString(sum[:])[:16]
}

// NewRegistry builds pools from config and seeds them from the disk cache.
func NewRegistry(cfg *config.Config, paths Paths, logf func(string, ...any)) (*Registry, error) {
	if logf == nil {
		logf = func(string, ...any) {}
	}
	servers, err := cfg.ResolveAll()
	if err != nil {
		return nil, err
	}
	raw, _ := json.Marshal(cfg.MCPServers)
	writeLedger, err := OpenWriteLedger(paths.State, cfg.Sources...)
	if err != nil {
		return nil, err
	}

	r := &Registry{
		cfg:         cfg,
		paths:       paths,
		hash:        HashConfig(raw),
		pools:       make(map[string]*pool.Pool, len(servers)),
		views:       make(map[string]*config.Resolved, len(servers)),
		leases:      map[string]*leaseState{},
		asks:        newAskTable(),
		logf:        logf,
		secrets:     secrets.NewStore(),
		board:       secrets.NewBoard(defaults.SecretRequestRetention),
		writeLedger: writeLedger,
	}
	r.loadSessions()
	if paths.State != "" {
		dbPath := filepath.Join(paths.State, "embeddings.db")
		if vIdx, err := catalog.NewVectorIndex(dbPath); err == nil {
			r.vectorIdx = vIdx
		}
		fbPath := filepath.Join(paths.State, "feedback.db")
		if fb, err := logstore.NewFeedbackStore(fbPath); err == nil {
			r.feedbackStore = fb
		}
	}
	r.embedder = &catalog.SubwordEmbedder{}
	seen := map[string]string{}
	// Servers whose process definition and leasing are identical share one
	// pool. That is what makes an alias cheap: a second view over the same
	// command is the same running child, not a rival copy of it.
	byPoolID := map[string]*pool.Pool{}
	for _, s := range servers {
		if prev, dup := seen[s.Namespace]; dup {
			return nil, fmt.Errorf("servers %q and %q both map to namespace %q; set mcpx.namespace on one of them",
				prev, s.Name, s.Namespace)
		}
		seen[s.Namespace] = s.Name
		r.bindSecrets(s)

		id := s.ProcessID()
		if s.ScriptOnly() {
			// A script-only namespace has no process to share: the
			// pool exists to hand out one running child, and there
			// is none. Two such namespaces with otherwise-default
			// settings hash to the same ProcessID, which used to
			// give them one pool -- and the write ledger blocks by
			// pool, so an unknown outcome in one namespace blocked
			// writes in the other (Codex P2 on PR #8317). Their
			// declared scripts are the substance, not a view over
			// a shared process, so each gets its own pool.
			id += "\x00script:" + s.Namespace
		}
		p, shared := byPoolID[id]
		if !shared {
			p = pool.New(s)
			p.StateDir = paths.State
			byPoolID[id] = p
		}
		r.pools[s.Name] = p
		r.views[s.Name] = s
		r.order = append(r.order, s.Name)
	}
	sort.Strings(r.order)
	r.loadCache()
	if err := r.validateViews(); err != nil {
		return nil, err
	}
	r.warnDeadArgumentRules()
	return r, nil
}

// supervisorStateDir returns the state directory supervisor sockets live under:
// the registry's configured paths.State when set, falling back to
// mcpclient.StateDir() so paths.state overrides propagate to supervised
// transports, takeover orphan termination, and startup reaping.
func (r *Registry) supervisorStateDir() string {
	if r.paths.State != "" {
		return r.paths.State
	}
	return mcpclient.StateDir()
}

// warnDeadArgumentRules logs each argument rule (#1986) that matches
// no tool in its server's cached catalog: a dead rule constrains
// nothing and is usually a tool name that moved. Called at load (from
// NewRegistry, over the disk-seeded cache), after Warm, and on catalog
// changes; a server whose catalog is not loaded yet warns nothing, and
// each rule warns once per registry lifetime unless it comes back to
// life in between.
func (r *Registry) warnDeadArgumentRules() {
	names := r.Names()
	for _, name := range names {
		// This runs at load and after Warm -- both genuine catalog
		// observations -- so any pending post-list_changed re-check
		// for the server is discharged here.
		r.deadRulePending.Delete(name)
		r.warnDeadArgumentRulesFor(name)
	}
}

func (r *Registry) warnDeadArgumentRulesFor(name string) {
	view, ok := r.View(name)
	if !ok || view.ArgumentRules.Empty() {
		return
	}
	p, ok := r.Pool(name)
	if !ok {
		return
	}
	tools, _, at := p.CachedSchemas()
	if at.IsZero() || len(tools) == 0 {
		// A zero timestamp means the cache was invalidated by a
		// list_changed and not yet re-read: the tool list still
		// served here is the PREVIOUS catalog, and warning against
		// it could condemn a rule the changed catalog keeps alive
		// (or clear one it orphaned). Wait for a real observation.
		return
	}
	known := make([]string, 0, len(tools))
	for _, t := range tools {
		known = append(known, t.Name)
	}
	dead := map[string]bool{}
	for _, rule := range view.ArgumentRules.DeadRules(known) {
		dead[rule.Key] = true
		k := name + "\x00" + rule.Key
		if _, loaded := r.deadRuleWarned.LoadOrStore(k, true); !loaded {
			r.logf("argument rule %q for server %q (%s) matches no known tool; it constrains nothing -- check the tool name",
				rule.Key, name, rule.Origin)
		}
	}
	for _, rule := range view.ArgumentRules.Rules() {
		if !dead[rule.Key] {
			r.deadRuleWarned.Delete(name + "\x00" + rule.Key)
		}
	}
}

// noteDeadRuleRecheck records that a server's catalog changed
// (tools/list_changed, #1986), so its argument rules need a fresh
// dead-rule check -- later, at the next genuine catalog observation.
//
// The check must NOT run here. Reading the changed catalog means
// RefreshSchemas, which borrows the pool's separate schema key: for
// a session-scoped server at max 1, acquiring that throwaway
// instance evicts and closes the caller's live session process,
// destroying its state between consecutive calls -- all for a
// diagnostic, and even for servers with no argument rules at all.
// The notification handler therefore only takes a note. The check
// runs in recheckDeadArgumentRules once real work (a guarded call,
// Warm) has refreshed the catalog for its own reasons, and
// warnDeadArgumentRulesFor refuses to judge from the stale
// pre-change list in the meantime.
func (r *Registry) noteDeadRuleRecheck(name string) {
	view, ok := r.View(name)
	if !ok || view.ArgumentRules.Empty() {
		return
	}
	r.deadRulePending.Store(name, true)
}

// recheckDeadArgumentRules discharges a pending post-list_changed
// dead-rule check for one server, if a fresh catalog has actually
// been observed since the change. Call it after a RefreshSchemas
// that other work already paid for; it acquires nothing itself.
func (r *Registry) recheckDeadArgumentRules(name string) {
	if _, pending := r.deadRulePending.Load(name); !pending {
		return
	}
	p, ok := r.Pool(name)
	if !ok {
		return
	}
	if _, _, at := p.CachedSchemas(); at.IsZero() {
		return // still no fresh catalog; keep the note for the next one
	}
	r.deadRulePending.Delete(name)
	r.warnDeadArgumentRulesFor(name)
}

// ConfigHash fingerprints the server definitions.
func (r *Registry) ConfigHash() string { return r.hash }

// Names returns server names in stable order.
func (r *Registry) Names() []string {
	r.mu.RLock()
	defer r.mu.RUnlock()
	return append([]string(nil), r.order...)
}

// View returns the per-name presentation for a server.
func (r *Registry) View(name string) (*config.Resolved, bool) {
	r.mu.RLock()
	defer r.mu.RUnlock()
	v, ok := r.views[name]
	if ok {
		return v, true
	}
	for _, cand := range r.views {
		if cand.Namespace == name {
			return cand, true
		}
	}
	return nil, false
}

// visibleTools applies a view's allow and deny lists to the shared cache.
func visibleTools(view *config.Resolved, all []mcpclient.Tool) []mcpclient.Tool {
	if view != nil && len(view.ToolViews) > 0 {
		return viewTools(view, all)
	}
	if view == nil || (view.Tools.Empty() && view.ExcludeTools.Empty()) {
		return all
	}
	out := make([]mcpclient.Tool, 0, len(all))
	for _, t := range all {
		if view.VisibleTool(t.Name) {
			out = append(out, t)
		}
	}
	return out
}

// virtualCatalogue assembles the catalogue a virtual namespace's
// listing is built from (#1933 slice 3): the visible tools of every
// server the namespace mounts from, each renamed to its qualified
// "server.tool" form, so viewTools finds a mount by exactly the
// From its author wrote. Mount sources are visited in view-name
// order and each contributes once; a source whose cache is empty
// contributes nothing yet -- the mount appears when its catalogue
// does, and load-time validation defers the same way.
// declaredToolNames is the set of names a view presents its
// tools under: renames applied and static include/exclude lists
// honored, but transient precondition gates (a secret not yet
// supplied, a required server not running) NOT applied -- those
// block calls, they do not unname tools. Mount validation judges
// existence against this set, so a mount may name a tool an alias
// renamed, and a presently gated tool is blocked rather than
// unknown.
func declaredToolNames(view *config.Resolved, all []mcpclient.Tool) map[string]bool {
	if view == nil {
		return nil
	}
	cp := *view
	cp.Preconditions = nil
	// Secret gates (the view's own RequiresSecrets and per-tool
	// RequiresSecret preconditions) are transient too: on the
	// copy, every secret reads as supplied, so a tool whose only
	// obstacle is a secret not yet provided still counts as
	// declared. (RequiresServer gates need an activity callback
	// the presentation path never passes, so they never hid a
	// tool here in the first place.)
	cp.Runtime = func(string) (string, bool) { return "declared", true }
	names := map[string]bool{}
	for _, t := range visibleTools(&cp, all) {
		names[t.Name] = true
	}
	return names
}

// catalogueKey is the internal key under which a tool view's
// target sits in an assembled catalogue. For an ordinary view it
// is the From name itself. For a mount (#1933 slice 3) it is the
// resolved (MountServer, MountTool) pair, separated by a NUL --
// a byte neither a configured server name nor an upstream tool
// name carries in practice -- because the plain concatenation
// "server.tool" is ambiguous exactly when it matters most: with
// servers "a" and "a.b", a's tool "b.c" and a.b's tool "c" would
// share a key and overwrite each other.
func catalogueKey(tv config.ToolView) string {
	if tv.MountServer != "" {
		return tv.MountServer + "\x00" + tv.MountTool
	}
	return tv.From
}

func virtualCatalogue(view *config.Resolved, views map[string]*config.Resolved, pools map[string]*pool.Pool) []mcpclient.Tool {
	names := make([]string, 0, len(view.ToolViews))
	for vn := range view.ToolViews {
		names = append(names, vn)
	}
	sort.Strings(names)
	seen := map[string]bool{}
	var out []mcpclient.Tool
	for _, vn := range names {
		tv := view.ToolViews[vn]
		if tv.MountServer == "" || seen[tv.MountServer] {
			continue
		}
		seen[tv.MountServer] = true
		tp, ok := pools[tv.MountServer]
		if !ok || tp == nil {
			continue
		}
		tall, _, _ := tp.CachedSchemas()
		for _, t := range visibleTools(views[tv.MountServer], tall) {
			// The advertised schema is the one the call will be
			// judged against: bake the home server's own
			// effective schema for the tool (its view's pins
			// removed, its argument rules applied -- the rules
			// the delegated call enforces) into the assembled
			// catalogue; the mounting view's own presentation
			// (its pins, its renames) applies on top, in
			// viewTools, exactly as for an alias.
			t.InputSchema = effectiveViewSchema(views[tv.MountServer], t.Name, t.InputSchema)
			t.Name = tv.MountServer + "\x00" + t.Name
			out = append(out, t)
		}
	}
	return out
}

// viewCatalogue is the catalogue a view's listings are built from:
// the view's own pool cache, or -- for a virtual namespace, which
// has no catalogue of its own -- the assembled mounts.
func (r *Registry) viewCatalogue(name string, view *config.Resolved, own []mcpclient.Tool) []mcpclient.Tool {
	if view == nil || !view.Virtual() {
		return own
	}
	return virtualCatalogue(view, r.views, r.pools)
}

// viewTools materialises a view's declared tool views (#1933 slice 1):
// exactly the named target tools, under their view names, with any
// description override and the pinned properties hidden from the
// exposed inputSchema. Sorted by view name: tools/list order is
// deterministic or prompt caches miss.
// ruleToolName returns the identity argument rules (#1986) know a
// listed tool by. A declared tool view (#1933) is advertised under its
// alias, but rules are written against -- and enforced on -- the
// target's real name: resolveAndGuard maps the alias to its From
// before applyWritePolicy evaluates them. Schema generation must look
// rules up by that same real name, or a rule keyed by the target would
// be enforced without being advertised, and one keyed by an alias
// advertised without ever being enforced.
func ruleToolName(view *config.Resolved, name string) string {
	if view != nil {
		if tv, ok := view.ToolViews[name]; ok && tv.From != "" {
			return tv.From
		}
	}
	return name
}

// effectiveViewSchema is the inputSchema a surface should advertise
// for a listed tool: the argument rules for the tool's real name
// (ruleToolName), projected for the view when the tool is reached
// through a declared tool view — the view's pins satisfy rule
// requirements on pinned properties, so those requirements are not
// advertised to a caller who cannot set them (#1933, Codex P2 on
// PR #2976).
func effectiveViewSchema(view *config.Resolved, name string, schema json.RawMessage) json.RawMessage {
	if view == nil {
		return schema
	}
	if tv, ok := view.ToolViews[name]; ok && len(tv.Pin) > 0 {
		return view.ArgumentRules.EffectiveSchemaPinnedWithHidden(ruleToolName(view, name), schema, tv.Pin, tv.Hide)
	}
	return view.ArgumentRules.EffectiveSchema(ruleToolName(view, name), schema)
}

func viewTools(view *config.Resolved, all []mcpclient.Tool) []mcpclient.Tool {
	byName := make(map[string]mcpclient.Tool, len(all))
	for _, t := range all {
		byName[t.Name] = t
	}
	names := make([]string, 0, len(view.ToolViews))
	for name := range view.ToolViews {
		names = append(names, name)
	}
	sort.Strings(names)
	out := make([]mcpclient.Tool, 0, len(names))
	for _, name := range names {
		if !view.VisibleTool(name) {
			continue
		}
		tv := view.ToolViews[name]
		var t mcpclient.Tool
		if tv.Command != "" || tv.File != "" {
			t = scriptViewTool(name, tv)
		} else {
			up, ok := byName[catalogueKey(tv)]
			if !ok {
				continue // load-time validation names this; listing must not invent it
			}
			t = up
		}
		t.Name = name
		if tv.Description != "" {
			t.Description = tv.Description
		}
		if len(tv.Hide) > 0 {
			t.InputSchema = hideSchemaPropsPinned(t.InputSchema, tv.Hide, tv.Pin)
		}
		out = append(out, t)
	}
	return out
}

// hideSchemaProps returns the inputSchema with the named properties
// removed from its properties and required lists. A schema that does
// not parse is returned unchanged: hiding is presentation, and a
// malformed schema is the server's own problem, already visible.
func hideSchemaProps(schema json.RawMessage, hide []string) json.RawMessage {
	return hideSchemaPropsPinned(schema, hide, nil)
}

// hideSchemaPropsPinned is hideSchemaProps with the view's pinned
// values: applicator branches whose truth the pins decide (a oneOf
// discriminator on a pinned property) are evaluated against them
// before projection, since projecting a decided branch's assertions
// away changes how many branches a caller matches (Codex P2 on
// PR #2976).
func hideSchemaPropsPinned(schema json.RawMessage, hide []string, pinVals map[string]any) json.RawMessage {
	if len(schema) == 0 {
		return schema
	}
	var m map[string]any
	// UseNumber: decoding into float64 would silently rewrite large
	// integers elsewhere in the schema (an enum bound of
	// 9007199254740993 would come back 9007199254740992) when the
	// hidden-property edit re-marshals it.
	dec := json.NewDecoder(strings.NewReader(string(schema)))
	dec.UseNumber()
	if err := dec.Decode(&m); err != nil {
		return schema
	}
	unique := make(map[string]bool, len(hide))
	for _, name := range hide {
		unique[name] = true
	}
	projector := schemaProjector{root: m, resRoot: m, hide: hide, hiddenCount: len(unique), refs: map[string]string{}, pinVals: pinVals}
	collectSchemaRefUses(m, "", "", &projector.docRefs)
	projector.hidePropsAtPath(m, "")
	out, err := json.Marshal(m)
	if err != nil {
		return schema
	}
	return out
}

func schemaUsesDraft07Dependencies(root map[string]any) bool {
	dialect, _ := root["$schema"].(string)
	return strings.Contains(dialect, "draft-07") || strings.Contains(dialect, "draft-06") || strings.Contains(dialect, "draft-04") || strings.Contains(dialect, "draft-03")
}

// hidePropsAtScope removes the hidden properties from one schema
// object's properties and required lists, and recurses into its
// same-instance applicators (allOf, anyOf, oneOf) and the targets of
// its local references, which constrain the same instance: a member's
// or referenced schema's requirement on a hidden property would
// otherwise survive the root projection, and against
// additionalProperties:false with the property's declaration deleted
// it advertises a schema no caller can satisfy, even though calls
// succeed because pins merge before forwarding (Codex P2 on
// PR #2976). The disjunctive applicators are projected the same way:
// the merged instance always carries the hidden pins, so a branch's
// hidden-property requirement is always satisfied at enforcement and
// projecting it out states the caller's real choice. Dependencies
// triggered by a hidden property likewise always fire once the pin
// merges, so they are promoted to unconditional constraints at the
// scope instead of staying conditional on a property the caller can
// no longer supply (Codex P2 on PR #2976).
//
// A subschema declaring its own $id is a separate schema resource:
// fragment references inside it resolve against that resource's own
// definitions, and projected copies are stored in that resource's
// $defs, never the outer document's (Codex P2 on PR #2976). A hidden
// property another schema in the same resource still references --
// for example a sibling property whose schema is
// {"$ref": "#/properties/tailnet"} -- keeps its schema: the
// declaration moves into the resource's $defs and every reference to
// it is rewritten before the caller-facing declaration is deleted
// (Codex P2 on PR #2976).
type schemaProjector struct {
	root        map[string]any
	resRoot     map[string]any
	resPath     string
	path        string
	hide        []string
	hiddenCount int
	refs        map[string]string
	docRefs     []schemaRefUse
	pinVals     map[string]any
}

// schemaRefUse records one local $ref together with the JSON Pointer
// of the schema resource it sits in ("" for the document root),
// collected before projection starts so a declaration can tell
// whether anything still references it while the traversal mutates
// the document.
type schemaRefUse struct {
	resPath string
	ref     string
}

func escapePointerSegment(s string) string {
	s = strings.ReplaceAll(s, "~", "~0")
	return strings.ReplaceAll(s, "/", "~1")
}

// literalSchemaValueKey reports whether a schema keyword's value is
// instance data rather than a schema: a "$ref" key inside a const or
// enum payload is literal data, never a reference, and the reference
// walkers must not treat it as one (Codex P2 on PR #2976).
func literalSchemaValueKey(k string) bool {
	switch k {
	case "const", "enum", "default", "examples", "example":
		return true
	}
	return false
}

func collectSchemaRefUses(v any, path, resPath string, out *[]schemaRefUse) {
	collectSchemaRefUsesAt(v, path, resPath, false, out)
}

// collectSchemaRefUsesAt adds nameMap: inside a name map
// (properties, $defs, ...) every key is a name and every value a
// schema, so the literal-payload skip does not apply to its entries
// -- an argument named "const" still has a schema worth walking.
func collectSchemaRefUsesAt(v any, path, resPath string, nameMap bool, out *[]schemaRefUse) {
	switch v := v.(type) {
	case map[string]any:
		if !nameMap {
			if path != "" {
				if id, ok := v["$id"].(string); ok && id != "" {
					resPath = path
				}
			}
			if ref, ok := v["$ref"].(string); ok && strings.HasPrefix(ref, "#") {
				*out = append(*out, schemaRefUse{resPath: resPath, ref: ref})
			}
		}
		for k, val := range v {
			if !nameMap && literalSchemaValueKey(k) {
				continue
			}
			collectSchemaRefUsesAt(val, path+"/"+escapePointerSegment(k), resPath, !nameMap && schemaNameMapKey(k), out)
		}
	case []any:
		for i, val := range v {
			collectSchemaRefUsesAt(val, path+"/"+strconv.Itoa(i), resPath, false, out)
		}
	}
}

// schemaNameMapKey reports whether a schema keyword's value is a
// map of NAME -> schema: keys in such a map are property or
// definition names, never keywords.
func schemaNameMapKey(k string) bool {
	switch k {
	case "properties", "patternProperties", "$defs", "definitions", "dependentSchemas":
		return true
	}
	return false
}

// refUsed reports whether any local reference inside the projector's
// current resource points at or below the given JSON Pointer.
func (p *schemaProjector) refUsed(pointer string) bool {
	for _, u := range p.docRefs {
		if u.resPath != p.resPath {
			continue
		}
		if u.ref == "#"+pointer || strings.HasPrefix(u.ref, "#"+pointer+"/") {
			return true
		}
	}
	return false
}

// rewriteResourceRefs rewrites every local reference in the current
// resource that points at or below oldPointer so it points at or
// below newPointer instead. Nested resources are not entered: their
// fragments resolve against themselves.
func (p *schemaProjector) rewriteResourceRefs(oldPointer, newPointer string) {
	rewriteSchemaRefs(p.resRoot, true, "#"+oldPointer, "#"+newPointer)
}

func rewriteSchemaRefs(v any, isResourceRoot bool, oldRef, newRef string) {
	rewriteSchemaRefsAt(v, isResourceRoot, false, oldRef, newRef)
}

// rewriteSchemaRefsAt adds nameMap: see collectSchemaRefUsesAt.
func rewriteSchemaRefsAt(v any, isResourceRoot, nameMap bool, oldRef, newRef string) {
	switch v := v.(type) {
	case map[string]any:
		if !nameMap {
			if !isResourceRoot {
				if id, ok := v["$id"].(string); ok && id != "" {
					return
				}
			}
			if ref, ok := v["$ref"].(string); ok {
				if ref == oldRef {
					v["$ref"] = newRef
				} else if strings.HasPrefix(ref, oldRef+"/") {
					v["$ref"] = newRef + ref[len(oldRef):]
				}
			}
		}
		for k, val := range v {
			if !nameMap && literalSchemaValueKey(k) {
				continue
			}
			rewriteSchemaRefsAt(val, false, !nameMap && schemaNameMapKey(k), oldRef, newRef)
		}
	case []any:
		for _, val := range v {
			rewriteSchemaRefsAt(val, false, false, oldRef, newRef)
		}
	}
}

func (p *schemaProjector) hidePropsAtPath(m map[string]any, path string) {
	saved := p.path
	p.path = path
	p.hidePropsAtScope(m)
	p.path = saved
}

func (p *schemaProjector) hidden(name string) bool {
	for _, h := range p.hide {
		if h == name {
			return true
		}
	}
	return false
}

// preserveReferenced moves a hidden property's schema into the
// current resource's $defs and rewrites every reference to it there,
// reporting whether anything in the resource referenced the
// declaration at all. Unreferenced declarations need no preservation:
// the caller simply deletes them.
func (p *schemaProjector) preserveReferenced(props map[string]any, name string) bool {
	pointer := p.path + "/properties/" + escapePointerSegment(name)
	// References inside a resource are written relative to that
	// resource, so matching and rewriting use the pointer relative
	// to the resource root, not the document-absolute one (Codex P2
	// on PR #2976).
	rel := pointer
	if p.resPath != "" && strings.HasPrefix(pointer, p.resPath+"/") {
		rel = pointer[len(p.resPath):]
	}
	if !p.refUsed(rel) {
		return false
	}
	defs, ok := p.resRoot["$defs"].(map[string]any)
	if !ok && p.resRoot["$defs"] != nil {
		return false
	}
	if !ok {
		defs = map[string]any{}
		p.resRoot["$defs"] = defs
	}
	defName := "_mcpx_hidden_" + name
	for i := 1; ; i++ {
		if _, exists := defs[defName]; !exists {
			break
		}
		defName = fmt.Sprintf("_mcpx_hidden_%s_%d", name, i)
	}
	defs[defName] = cloneSchemaValue(props[name])
	p.rewriteResourceRefs(rel, "/$defs/"+escapePointerSegment(defName))
	return true
}

// branchVerdict evaluates one same-instance applicator branch
// against the pinned values alone, using the config projector's
// verdict machinery with references resolved against the current
// resource and the document's dialect preserved.
func (p *schemaProjector) branchVerdict(sub any) (bool, bool) {
	verdictRoot := make(map[string]any, len(p.resRoot)+1)
	for k, v := range p.resRoot {
		verdictRoot[k] = v
	}
	if dialect, ok := p.root["$schema"]; ok {
		verdictRoot["$schema"] = dialect
	}
	return config.PinnedBranchVerdict(sub, p.pinVals, verdictRoot)
}

// branchConjunctVerdict evaluates one applicator branch's
// pinned-only conjuncts against the pinned values, for branches
// whose full verdict the caller-dependent remainder leaves
// undecided.
func (p *schemaProjector) branchConjunctVerdict(sub any) (bool, bool) {
	verdictRoot := make(map[string]any, len(p.resRoot)+1)
	for k, v := range p.resRoot {
		verdictRoot[k] = v
	}
	if dialect, ok := p.root["$schema"]; ok {
		verdictRoot["$schema"] = dialect
	}
	return config.PinnedConjunctVerdict(sub, p.pinVals, verdictRoot)
}

// relPointer renders a document-absolute JSON Pointer relative to
// the projector's current schema resource: references inside a
// resource are written against the resource root.
func (p *schemaProjector) relPointer(pointer string) string {
	if p.resPath != "" && strings.HasPrefix(pointer, p.resPath+"/") {
		return pointer[len(p.resPath):]
	}
	return pointer
}

// preserveDroppedBranch keeps an applicator branch the pins
// decided (and the projection therefore discards) when another
// schema in the same resource still references into it: the
// branch moves into the resource's $defs and every reference to
// it is rewritten there, so discarding the branch cannot strand
// a reference (Codex P2 on PR #2976).
func (p *schemaProjector) preserveDroppedBranch(key string, i int, sub any) {
	rel := p.relPointer(p.path + "/" + key + "/" + strconv.Itoa(i))
	if !p.refUsed(rel) {
		return
	}
	defs, ok := p.resRoot["$defs"].(map[string]any)
	if !ok && p.resRoot["$defs"] != nil {
		return
	}
	if !ok {
		defs = map[string]any{}
		p.resRoot["$defs"] = defs
	}
	base := "_mcpx_branch_" + key + "_" + strconv.Itoa(i)
	defName := base
	for n := 1; ; n++ {
		if _, exists := defs[defName]; !exists {
			break
		}
		defName = fmt.Sprintf("%s_%d", base, n)
	}
	defs[defName] = cloneSchemaValue(sub)
	p.rewriteResourceRefs(rel, "/$defs/"+escapePointerSegment(defName))
}

func (p *schemaProjector) hidePropsAtScope(m map[string]any) {
	savedResRoot, savedResPath := p.resRoot, p.resPath
	if id, ok := m["$id"].(string); ok && id != "" {
		p.resRoot = m
		p.resPath = p.path
	}
	defer func() { p.resRoot, p.resPath = savedResRoot, savedResPath }()
	var promotedSubs []any
	if negated, hasNot := m["not"]; hasNot && len(p.pinVals) > 0 {
		if valid, decided := p.branchVerdict(negated); decided {
			if valid {
				// The inner schema always matches after pins merge,
				// so its negation rejects every caller instance.
				m["not"] = map[string]any{}
			} else {
				// The inner schema never matches after pins merge;
				// its negation imposes no caller constraint.
				delete(m, "not")
			}
		} else if valid, decided := p.branchConjunctVerdict(negated); decided && !valid {
			// A pinned-only conjunct already makes the inner schema
			// impossible, even though other parts depend on the caller.
			delete(m, "not")
		} else if sm, ok := negated.(map[string]any); ok {
			// Preserve the caller-dependent remainder, but project its
			// hidden-pin contribution before the outer negation is applied.
			p.hidePropsAtPath(sm, p.path+"/not")
		}
	}
	if condition, hasIf := m["if"]; len(p.pinVals) > 0 && hasIf {
		valid, decided := p.branchVerdict(condition)
		if !decided {
			// A condition may also inspect caller properties, but a
			// pinned-only conjunct can still make it impossible. Fold
			// that false verdict before name projection removes the pin
			// assertion and changes the selected branch (Codex P2 on
			// PR #2976).
			if conjunctValid, conjunctDecided := p.branchConjunctVerdict(condition); conjunctDecided && !conjunctValid {
				valid, decided = false, true
			}
		}
		if decided {
			// The pin fixes the conditional before enforcement.
			// Replace the predicate with its fixed verdict so
			// references into the selected then/else schema keep
			// their original locations.
			m["if"] = valid
			selected := "else"
			if valid {
				selected = "then"
			}
			if sm, ok := m[selected].(map[string]any); ok {
				p.hidePropsAtPath(sm, p.path+"/"+selected)
			}
		} else {
			// Mixed conditions still need their fixed pin
			// contribution projected, and these schemas share the
			// enclosing instance scope.
			for _, key := range []string{"if", "then", "else"} {
				if sm, ok := m[key].(map[string]any); ok {
					p.hidePropsAtPath(sm, p.path+"/"+key)
				}
			}
		}
	}

	if props, ok := m["properties"].(map[string]any); ok {
		for _, h := range p.hide {
			if _, present := props[h]; present {
				p.preserveReferenced(props, h)
				delete(props, h)
			}
		}
	}
	if p.hiddenCount > 0 {
		adjustPropertyCounts(m, p.hiddenCount)
	}
	if req, ok := m["required"].([]any); ok {
		kept := req[:0]
		for _, r := range req {
			name, _ := r.(string)
			if !p.hidden(name) {
				kept = append(kept, r)
			}
		}
		if len(kept) == 0 {
			delete(m, "required")
		} else {
			m["required"] = kept
		}
	}
	var promoted []string
	if deps, ok := m["dependentRequired"].(map[string]any); ok {
		keptDeps := map[string]any{}
		triggers := make([]string, 0, len(deps))
		for prop := range deps {
			triggers = append(triggers, prop)
		}
		sort.Strings(triggers)
		for _, prop := range triggers {
			names, ok := deps[prop].([]any)
			if !ok {
				if !p.hidden(prop) {
					keptDeps[prop] = deps[prop]
				}
				continue
			}
			kept := make([]any, 0, len(names))
			for _, n := range names {
				if name, isStr := n.(string); isStr && p.hidden(name) {
					continue
				}
				kept = append(kept, n)
			}
			if p.hidden(prop) {
				// The pin always supplies the trigger, so its
				// remaining dependencies promote to unconditional
				// requirements at this scope.
				for _, n := range kept {
					if name, isStr := n.(string); isStr {
						promoted = append(promoted, name)
					}
				}
				continue
			}
			if len(kept) > 0 {
				keptDeps[prop] = kept
			}
		}
		if len(keptDeps) > 0 {
			m["dependentRequired"] = keptDeps
		} else {
			delete(m, "dependentRequired")
		}
	}
	if subs, ok := m["dependentSchemas"].(map[string]any); ok {
		keptSubs := map[string]any{}
		triggers := make([]string, 0, len(subs))
		for prop := range subs {
			triggers = append(triggers, prop)
		}
		sort.Strings(triggers)
		for _, prop := range triggers {
			sub := subs[prop]
			if sm, isMap := sub.(map[string]any); isMap {
				p.hidePropsAtPath(sm, p.path+"/dependentSchemas/"+escapePointerSegment(prop))
				if p.hidden(prop) {
					if len(sm) > 0 {
						promotedSubs = append(promotedSubs, sm)
					}
					continue
				}
				keptSubs[prop] = sub
				continue
			}
			if p.hidden(prop) {
				// A boolean dependent schema the pin always
				// triggers applies unconditionally: true
				// constrains nothing, false rejects everything.
				if b, isBool := sub.(bool); isBool && !b {
					promotedSubs = append(promotedSubs, sub)
				}
				continue
			}
			keptSubs[prop] = sub
		}
		if len(keptSubs) > 0 {
			m["dependentSchemas"] = keptSubs
		} else {
			delete(m, "dependentSchemas")
		}
	}
	if schemaUsesDraft07Dependencies(p.root) {
		if deps, ok := m["dependencies"].(map[string]any); ok {
			keptDeps := map[string]any{}
			triggers := make([]string, 0, len(deps))
			for prop := range deps {
				triggers = append(triggers, prop)
			}
			sort.Strings(triggers)
			for _, prop := range triggers {
				dep := deps[prop]
				switch d := dep.(type) {
				case []any:
					kept := make([]any, 0, len(d))
					for _, name := range d {
						if s, ok := name.(string); ok && p.hidden(s) {
							continue
						}
						kept = append(kept, name)
					}
					if p.hidden(prop) {
						for _, name := range kept {
							if s, ok := name.(string); ok {
								promoted = append(promoted, s)
							}
						}
					} else if len(kept) > 0 {
						keptDeps[prop] = kept
					}
				case map[string]any:
					p.hidePropsAtPath(d, p.path+"/dependencies/"+escapePointerSegment(prop))
					if p.hidden(prop) {
						if len(d) > 0 {
							promotedSubs = append(promotedSubs, d)
						}
					} else {
						keptDeps[prop] = dep
					}
				case bool:
					if p.hidden(prop) {
						if !d {
							promotedSubs = append(promotedSubs, d)
						}
					} else {
						keptDeps[prop] = dep
					}
				default:
					keptDeps[prop] = dep
				}
			}
			if len(keptDeps) > 0 {
				m["dependencies"] = keptDeps
			} else {
				delete(m, "dependencies")
			}
		}
	}
	if len(promoted) > 0 {
		req, _ := m["required"].([]any)
		seen := map[string]bool{}
		for _, n := range req {
			if name, ok := n.(string); ok {
				seen[name] = true
			}
		}
		for _, name := range promoted {
			if !seen[name] {
				seen[name] = true
				req = append(req, name)
			}
		}
		m["required"] = req
	}
	unsatisfiable := false
	for _, key := range []string{"allOf", "anyOf", "oneOf"} {
		subs, ok := m[key].([]any)
		if !ok {
			continue
		}
		kept := make([]any, 0, len(subs))
		keptIndices := make([]int, 0, len(subs))
		decidedValid := 0
		var remaps [][2]string
		for i, sub := range subs {
			if len(p.pinVals) > 0 {
				valid, decided := p.branchVerdict(sub)
				if !decided {
					// The branch may still be
					// settled against the caller
					// by its pinned-only conjuncts:
					// a branch whose pinned
					// discriminator assertion
					// fails can never match the
					// merged instance, even though
					// the branch also examines
					// caller properties the full
					// verdict must decline (Codex
					// P2 on PR #2976).
					if cv, cd := p.branchConjunctVerdict(sub); cd && !cv {
						valid, decided = false, true
					}
				}
				if decided {
					if valid {
						decidedValid++
					} else if key == "allOf" {
						unsatisfiable = true
					}
					p.preserveDroppedBranch(key, i, sub)
					continue
				}
			}
			if sm, ok := sub.(map[string]any); ok {
				p.hidePropsAtPath(sm, p.path+"/"+key+"/"+strconv.Itoa(i))
			}
			if len(kept) != i {
				remaps = append(remaps, [2]string{
					p.relPointer(p.path + "/" + key + "/" + strconv.Itoa(i)),
					p.relPointer(p.path + "/" + key + "/" + strconv.Itoa(len(kept))),
				})
			}
			kept = append(kept, sub)
			keptIndices = append(keptIndices, i)
		}
		switch key {
		case "allOf":
			if len(kept) > 0 {
				m[key] = kept
			} else {
				delete(m, key)
			}
		case "anyOf":
			if decidedValid > 0 {
				// One branch always matches once the pins
				// merge: the disjunction constrains nothing.
				// Preserve projected alternatives referenced from
				// elsewhere in this resource before dropping the choice.
				for i, sub := range kept {
					p.preserveDroppedBranch(key, keptIndices[i], sub)
				}
				delete(m, key)
			} else if len(kept) == 0 {
				unsatisfiable = true
				delete(m, key)
			} else {
				m[key] = kept
			}
		case "oneOf":
			if decidedValid > 1 {
				unsatisfiable = true
				delete(m, key)
			} else if decidedValid == 1 {
				// The decided branch is the one match, so the
				// caller must match none of the rest.
				delete(m, key)
				if len(kept) > 0 {
					promotedSubs = append(promotedSubs, map[string]any{
						"not": map[string]any{"anyOf": kept},
					})
				}
			} else if len(kept) == 0 {
				unsatisfiable = true
				delete(m, key)
			} else {
				m[key] = kept
			}
		}
		for _, rm := range remaps {
			p.rewriteResourceRefs(rm[0], rm[1])
		}
	}
	if unsatisfiable {
		m["not"] = map[string]any{}
	}
	if len(promotedSubs) > 0 {
		if subs, ok := m["allOf"].([]any); ok {
			m["allOf"] = append(subs, promotedSubs...)
		} else if _, exists := m["allOf"]; !exists {
			m["allOf"] = promotedSubs
		} else {
			m["allOf"] = append([]any{m["allOf"]}, promotedSubs...)
		}
	}
	if ref, ok := m["$ref"].(string); ok && strings.HasPrefix(ref, "#") {
		resKey := p.resPath + "|" + ref
		if projected, ok := p.refs[resKey]; ok {
			m["$ref"] = projected
			return
		}
		if target, ok := resolveSchemaPointer(p.resRoot, ref); ok {
			if tm, ok := target.(map[string]any); ok {
				defs, ok := p.resRoot["$defs"].(map[string]any)
				if !ok && p.resRoot["$defs"] != nil {
					return
				}
				if !ok {
					defs = map[string]any{}
					p.resRoot["$defs"] = defs
				}
				name := "_mcpx_projection"
				for i := 1; ; i++ {
					if _, exists := defs[name]; !exists {
						break
					}
					name = fmt.Sprintf("_mcpx_projection_%d", i)
				}
				projected := "#/$defs/" + name
				p.refs[resKey] = projected // register before recursion, including cycles
				clone := cloneSchemaValue(tm).(map[string]any)
				defs[name] = clone
				m["$ref"] = projected
				p.hidePropsAtPath(clone, p.resPath+"/$defs/"+escapePointerSegment(name))
			}
		}
	}
}

// adjustPropertyCounts projects minProperties/maxProperties at one
// same-instance scope. The pins supply those properties on every call,
// even when declared in a different conjunct -- they merge before
// forwarding -- so the merged instance always carries hiddenCount more
// properties than the caller supplied. Counting constraints left
// unadjusted count caller arguments instead: minProperties:1 over a
// sole pinned property advertises a schema no caller can satisfy
// even though {} succeeds once the pin merges (Codex P2 on
// PR #2976). A min that reaches zero is no constraint and is
// dropped; a max below zero makes the schema unsatisfiable because
// the pins alone exceed the upstream maximum.
func adjustPropertyCounts(m map[string]any, hiddenCount int) {
	for _, key := range []string{"minProperties", "maxProperties"} {
		num, ok := m[key].(json.Number)
		if !ok {
			continue
		}
		n, err := num.Int64()
		if err != nil {
			continue
		}
		n -= int64(hiddenCount)
		if key == "minProperties" && n <= 0 {
			delete(m, key)
			continue
		}
		if n < 0 {
			// No caller input can satisfy this constraint after the pins
			// merge. An empty schema matches every instance, so its
			// negation rejects every instance without disturbing allOf.
			m["not"] = map[string]any{}
			n = 0
		}
		m[key] = json.Number(strconv.FormatInt(n, 10))
	}
}

func cloneSchemaValue(v any) any {
	switch v := v.(type) {
	case map[string]any:
		out := make(map[string]any, len(v))
		for k, value := range v {
			out[k] = cloneSchemaValue(value)
		}
		return out
	case []any:
		out := make([]any, len(v))
		for i, value := range v {
			out[i] = cloneSchemaValue(value)
		}
		return out
	default:
		return v
	}
}

// schemaProps is the property name set of a tool's inputSchema.
// Declarations are collected through same-instance composition
// (allOf/anyOf/oneOf, if/then/else) and local references before a
// name counts as undeclared: a target that declares an argument
// inside allOf accepts that argument exactly as if it were declared
// at the root, and generated clients already support such schemas --
// treating the pin as unknown would reject a valid view at load
// (Codex P2 on PR #2976).
func schemaProps(schema json.RawMessage) map[string]bool {
	out := map[string]bool{}
	var m map[string]any
	if err := json.Unmarshal(schema, &m); err != nil {
		return out
	}
	collectSchemaProps(m, m, out, map[string]bool{})
	return out
}

func collectSchemaProps(m, root map[string]any, out map[string]bool, resolving map[string]bool) {
	if props, ok := m["properties"].(map[string]any); ok {
		for name := range props {
			out[name] = true
		}
	}
	for _, k := range []string{"allOf", "anyOf", "oneOf"} {
		if subs, ok := m[k].([]any); ok {
			for _, sub := range subs {
				if sm, ok := sub.(map[string]any); ok {
					collectSchemaProps(sm, root, out, resolving)
				}
			}
		}
	}
	for _, k := range []string{"if", "then", "else"} {
		if sub, ok := m[k].(map[string]any); ok {
			collectSchemaProps(sub, root, out, resolving)
		}
	}
	if ref, ok := m["$ref"].(string); ok && strings.HasPrefix(ref, "#") && !resolving[ref] {
		if target, ok := resolveSchemaPointer(root, ref); ok {
			if tm, ok := target.(map[string]any); ok {
				resolving[ref] = true
				collectSchemaProps(tm, root, out, resolving)
				delete(resolving, ref)
			}
		}
	}
}

// resolveSchemaPointer resolves a local JSON Pointer reference ("#"
// or "#/a/b") against the document root.
func resolveSchemaPointer(root map[string]any, ref string) (any, bool) {
	if ref == "#" {
		return root, true
	}
	if !strings.HasPrefix(ref, "#/") {
		return nil, false
	}
	var cur any = root
	for _, seg := range strings.Split(ref[2:], "/") {
		seg = strings.ReplaceAll(strings.ReplaceAll(seg, "~1", "/"), "~0", "~")
		m, ok := cur.(map[string]any)
		if !ok {
			return nil, false
		}
		cur, ok = m[seg]
		if !ok {
			return nil, false
		}
	}
	return cur, true
}

// validateViews checks declared tool views against the target tools
// the cache knows (#1933 slice 1): an unknown from target, or a pin
// of an argument the target's schema does not declare, is a load
// error naming the view -- never a silent no-op. A server whose
// schemas are not cached yet cannot be checked and is skipped; the
// listing path invents nothing for a missing target either way. An
// expired cache is skipped for the same reason: its contents are
// stale, so treating them as authoritative would let an old
// catalogue veto a reload that uses a tool or argument the upstream
// added after the cache was fetched, until an operator refreshed
// the server by hand (Codex P2 on PR #2976). Validation defers
// until the catalogue is refreshed.
func validateViews(order []string, views map[string]*config.Resolved, pools map[string]*pool.Pool) error {
	for _, name := range order {
		view := views[name]
		if len(view.ToolViews) == 0 {
			continue
		}
		p, ok := pools[name]
		if !ok || p == nil {
			continue
		}
		all, _, _ := p.CachedSchemas()
		deferred := map[string]bool{}
		if view.Virtual() {
			// A virtual namespace validates its mounts against the
			// assembled catalogue, per source: a mount is checked
			// only when its own source's catalogue is cached and
			// unexpired. One uncached source must not make its
			// mounts read as unknown merely because another
			// source filled the assembly, and a stale source must
			// not reject tools it has since gained; when every
			// source defers, the whole view defers exactly as an
			// uncached server's does.
			for _, tv := range view.ToolViews {
				if tv.MountServer == "" || deferred[tv.MountServer] {
					continue
				}
				sp, ok := pools[tv.MountServer]
				if !ok || sp == nil {
					deferred[tv.MountServer] = true
					continue
				}
				if _, _, sat := sp.CachedSchemas(); sat.IsZero() || sp.SchemaExpired() {
					deferred[tv.MountServer] = true
				}
			}
			// Existence is judged against each source's
			// declared presentation, not the assembled
			// catalogue: the names the source's own view
			// presents its tools under (renames applied --
			// a mount may name an alias's renamed tool),
			// with transient precondition gates (a required
			// secret not yet supplied, a required server not
			// running) not applied. A gated tool contributes
			// nothing to the assembly, but its mount is not
			// unknown -- it is blocked until the gate lifts,
			// and failing registry creation would outlast
			// the gate (Codex P2 on PR #8632).
			for vn, tv := range view.ToolViews {
				if tv.MountServer == "" || deferred[tv.MountServer] {
					continue
				}
				stools, _, _ := pools[tv.MountServer].CachedSchemas()
				if !declaredToolNames(views[tv.MountServer], stools)[tv.MountTool] {
					return fmt.Errorf("server %q: toolView %q: unknown target tool %q", name, vn, tv.From)
				}
			}
			all = virtualCatalogue(view, views, pools)
			if len(all) == 0 {
				continue
			}
		} else if len(all) == 0 || p.SchemaExpired() {
			continue
		}
		byName := make(map[string]mcpclient.Tool, len(all))
		for _, t := range all {
			byName[t.Name] = t
		}
		viewNames := make([]string, 0, len(view.ToolViews))
		for vn := range view.ToolViews {
			viewNames = append(viewNames, vn)
		}
		sort.Strings(viewNames)
		for _, vn := range viewNames {
			tv := view.ToolViews[vn]
			if tv.Command != "" || tv.File != "" {
				continue // a script-backed view has no target to check (#1933 slice 2)
			}
			if tv.MountServer != "" && deferred[tv.MountServer] {
				continue // this mount's source has no fresh catalogue; it defers
			}
			t, ok := byName[catalogueKey(tv)]
			if !ok {
				if tv.MountServer != "" {
					continue // judged against the source's raw catalogue above
				}
				return fmt.Errorf("server %q: toolView %q: unknown target tool %q", name, vn, tv.From)
			}
			props := schemaProps(t.InputSchema)
			pins := make([]string, 0, len(tv.Pin))
			for k := range tv.Pin {
				pins = append(pins, k)
			}
			sort.Strings(pins)
			for _, k := range pins {
				if !props[k] {
					return fmt.Errorf("server %q: toolView %q: pin %q is not an argument of %q", name, vn, k, tv.From)
				}
			}
		}
	}
	return nil
}

func (r *Registry) validateViews() error {
	return validateViews(r.order, r.views, r.pools)
}

// mergePinnedArgs returns the call arguments with a view's pinned
// values merged over them (#1933 slice 1): a pinned argument wins
// over whatever the caller supplied, because pinning is the view
// author's decision, not a default. Args that are not a JSON object
// cannot carry named arguments and pass through unless there is
// nothing to pin.
func mergePinnedArgs(args any, pin map[string]any) any {
	if len(pin) == 0 {
		return args
	}
	merged := map[string]any{}
	switch a := args.(type) {
	case nil:
	case map[string]any:
		for k, v := range a {
			merged[k] = v
		}
	case json.RawMessage:
		if len(a) > 0 {
			_ = json.Unmarshal(a, &merged)
		}
	default:
		b, err := json.Marshal(a)
		if err != nil {
			return args
		}
		if err := json.Unmarshal(b, &merged); err != nil {
			return args
		}
	}
	for k, v := range pin {
		merged[k] = v
	}
	return merged
}

// Pool looks a server up by name or namespace.
func (r *Registry) Pool(nameOrNS string) (*pool.Pool, bool) {
	r.mu.RLock()
	defer r.mu.RUnlock()
	if p, ok := r.pools[nameOrNS]; ok {
		return p, true
	}
	// The namespace is the view's, not the pool's: a pool outlives a reload
	// that renames its namespace, and keeps the view it was first built with.
	for _, name := range r.order {
		if r.views[name].Namespace == nameOrNS {
			return r.pools[name], true
		}
	}
	return nil, false
}

// KnownServer reports whether nameOrNS names a configured server --
// by its configured name, by a live pool under that name, or by the
// namespace of a configured server. It is a map read only, like
// CanonicalName: no lease, no upstream. Callers that must not act on
// names the registry does not know (the completion rate limiter,
// #6978) check this first, so a request naming nothing real is
// refused by the pool lookup without side effects.
func (r *Registry) KnownServer(nameOrNS string) bool {
	r.mu.RLock()
	defer r.mu.RUnlock()
	if _, ok := r.pools[nameOrNS]; ok {
		return true
	}
	if _, ok := r.views[nameOrNS]; ok {
		return true
	}
	for _, name := range r.order {
		if r.views[name].Namespace == nameOrNS {
			return true
		}
	}
	return false
}

// CanonicalName resolves a name-or-namespace the way Pool does and
// returns the configured server name, or the input unchanged when it
// names nothing. It is a map read only -- no lease, no upstream -- so
// callers that must key by server identity before touching the pool
// (the completion rate limiter, #2387) can share one spelling per
// server instead of one budget per spelling.
func (r *Registry) CanonicalName(nameOrNS string) string {
	r.mu.RLock()
	defer r.mu.RUnlock()
	if _, ok := r.pools[nameOrNS]; ok {
		return nameOrNS
	}
	for _, name := range r.order {
		if r.views[name].Namespace == nameOrNS {
			return name
		}
	}
	return nameOrNS
}

func (r *Registry) loadCache() {
	b, err := os.ReadFile(r.paths.SchemaCachePath(r.hash))
	if err != nil {
		return
	}
	var cf cacheFile
	if err := json.Unmarshal(b, &cf); err != nil || cf.Version != cacheVersion || cf.ConfigHash != r.hash {
		return
	}
	for name, e := range cf.Servers {
		// #1603: a private entry is never seeded, even from a foreign
		// or hand-written file — SaveCache does not write them, so one
		// present on disk did not come from this daemon's own save.
		if e.Scope == "private" {
			continue
		}
		if p, ok := r.pools[name]; ok {
			p.SetSchemas(e.Tools, e.Resources, e.Prompts, e.Instructions, e.FetchedAt, e.Deadline, false)
		}
	}
	r.logf("loaded schema cache for %d servers", len(cf.Servers))
}

// SaveCache persists every cached schema.
func (r *Registry) SaveCache() error {
	cf := cacheFile{Version: cacheVersion, ConfigHash: r.hash, SavedAt: time.Now(), Servers: map[string]*cachedEntry{}}
	r.mu.RLock()
	for name, p := range r.pools {
		tools, res, prompts, at, deadline, private := p.CachedAll()
		if at.IsZero() {
			continue
		}
		// #1603: a private catalogue never touches disk — it was
		// fetched under one caller's authority and must not be served
		// to every caller of a restarted daemon.
		if private {
			continue
		}
		cf.Servers[name] = &cachedEntry{
			Tools: tools, Resources: res, Prompts: prompts,
			Instructions: p.Instructions(), FetchedAt: at,
			Deadline: deadline, Scope: "public",
		}
	}
	r.mu.RUnlock()

	// Persist an empty cache too. If every current catalogue is private
	// (or otherwise ineligible), leaving an older file in place would let
	// loadCache resurrect a superseded public catalogue after restart.
	b, err := json.Marshal(cf)
	if err != nil {
		return err
	}
	path := r.paths.SchemaCachePath(r.hash)
	tmp := path + ".tmp"
	if err := os.WriteFile(tmp, b, defaults.PrivateMode); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}

// Warm fetches schemas for every server that has none cached, in parallel, and
// persists the result. A server that fails to start does not block the others.
func (r *Registry) Warm(ctx context.Context, force bool) map[string]error {
	r.mu.RLock()
	pools := make([]*pool.Pool, 0, len(r.pools))
	for _, p := range r.pools {
		pools = append(pools, p)
	}
	r.mu.RUnlock()

	errs := map[string]error{}
	var mu sync.Mutex
	var wg sync.WaitGroup
	for _, p := range pools {
		// A script-only server has no process to list: its tools are
		// declared views, and warming it would record a failure for a
		// server that was never meant to start (#1933 slice 2).
		if cfg := p.Config(); cfg != nil && cfg.ScriptOnly() {
			// Its catalog is locally declared, so it is initialized
			// by definition: seed the timestamp, or Namespaces
			// reports it uncached forever and every CLI invocation
			// pays for a global refresh that re-lists every other
			// server too (Codex P2 on PR #8317). A virtual
			// namespace is the exception: its catalogue is
			// assembled from its mount sources, so seeding it
			// would report a cold namespace as cached while its
			// sources are still loading (Codex P2 on PR #8632);
			// Namespaces derives its readiness from the sources.
			if !cfg.Virtual() {
				if tools, res, at := p.CachedSchemas(); at.IsZero() {
					p.SetSchemas(tools, res, p.CachedPrompts(), p.Instructions(), time.Now(), time.Time{}, false)
				}
			}
			continue
		}
		_, _, at := p.CachedSchemas()
		if !force && !at.IsZero() {
			continue
		}
		// A server waiting for a secret would fail to start, and the failure
		// would be recorded as its error. It is started once it has its
		// secrets, by the first call or refresh that finds it ready.
		if blocker, _ := r.blocked(p.Config()); blocker != nil {
			continue
		}
		// A caller-scoped server (its definition references
		// ${mcpx.root}/${mcpx.cwd}) cannot start from this background
		// pass, which has no caller: defer it to the first
		// caller-backed refresh rather than recording a guaranteed
		// rootless-start failure as its error (PR #5135).
		if p.CallerScoped() {
			continue
		}
		wg.Add(1)
		go func(p *pool.Pool) {
			defer wg.Done()
			start := time.Now()
			_, _, err := p.RefreshSchemas(ctx)
			mu.Lock()
			if err != nil {
				errs[p.Name()] = err
				r.logf("warm %s failed after %s: %v", p.Name(), time.Since(start).Truncate(time.Millisecond), err)
			} else {
				r.logf("warm %s ok in %s", p.Name(), time.Since(start).Truncate(time.Millisecond))
			}
			mu.Unlock()
		}(p)
	}
	wg.Wait()
	if err := r.SaveCache(); err != nil {
		r.logf("save cache: %v", err)
	}
	// Schemas have just been read, which is the only moment mcpx can tell
	// that one of them changed. Recording it here is what lets a diagnostic
	// say when.
	r.ObserveCatalog()
	r.warnDeadArgumentRules()
	return errs
}

// NamespaceInfo is one row of `mcpx ls`.
type NamespaceInfo struct {
	Namespace   string `json:"namespace"`
	Server      string `json:"server"`
	Tools       int    `json:"tools"`
	Resources   int    `json:"resources"`
	Description string `json:"description,omitempty"`
	// Tags are the server's search vocabulary (#1923), surfaced so
	// `mcpx ls` readers can see what a namespace answers to.
	Tags            []string `json:"tags,omitempty"`
	Live            int      `json:"live"`
	Sharing         string   `json:"sharing"`
	Scope           string   `json:"scope"`
	Error           string   `json:"error,omitempty"`
	Cached          bool     `json:"cached"`
	RequiresSecrets []string `json:"requiresSecrets,omitempty"`
}

// Namespaces lists every configured namespace using only cached data,
// restricted to the requested profile.
func (r *Registry) Namespaces(prof config.Profile) []NamespaceInfo {
	r.mu.RLock()
	defer r.mu.RUnlock()
	out := make([]NamespaceInfo, 0, len(r.order))
	for _, name := range r.order {
		p := r.pools[name]
		view := r.views[name]
		if !prof.Includes(view) {
			continue
		}
		allTools, res, at := p.CachedSchemas()
		tools := visibleTools(view, r.viewCatalogue(name, view, allTools))
		st := p.Status()
		cached := !at.IsZero() || view.ScriptOnly()
		if view.Virtual() {
			// A virtual namespace has no catalogue of its own:
			// it is cached exactly when every mount source is,
			// so a cold source never lets a partial assembly
			// present as authoritative.
			cached = r.virtualCached(view)
		}
		out = append(out, NamespaceInfo{
			Namespace:       view.Namespace,
			Server:          name,
			Tools:           len(tools),
			Resources:       len(res),
			Description:     view.Description,
			Tags:            view.Tags,
			Live:            st.Live,
			Sharing:         st.Sharing,
			Scope:           st.Scope,
			Error:           st.LastError,
			Cached:          cached,
			RequiresSecrets: view.RequiresSecrets,
		})
	}
	return out
}

// TermScore is one term's contribution to a search hit's Score: the field
// it matched and the points that field's tier awards (#1923, --explain).
type TermScore struct {
	Term   string `json:"term"`
	Field  string `json:"field"`
	Points int    `json:"points"`
}

// ToolInfo describes one tool for search results.
type ToolInfo struct {
	Namespace string `json:"namespace"`
	Server    string `json:"server"`
	Tool      string `json:"tool"`
	Function  string `json:"function"`
	// Call is the form a script uses, tools.<namespace>.<tool>(args), and
	// Native is the name a projected tool takes as a native tool,
	// <namespace>_<tool>. Both are spelled with the function name, so the two
	// are the same identifier at either end.
	Call        string          `json:"call"`
	Native      string          `json:"native"`
	Description string          `json:"description,omitempty"`
	InputSchema json.RawMessage `json:"inputSchema,omitempty"`
	// Execution is the upstream's tool.execution, verbatim.
	Execution json.RawMessage `json:"execution,omitempty"`
	Score     int             `json:"score,omitempty"`
	// Tags are the tool's search vocabulary (#1923): the server's tags
	// inherited, plus any per-tool tags from config. Searchable through
	// rank's tag tier and the exact --tag filter.
	Tags []string `json:"tags,omitempty"`
	// Explain, when a search asked for it (--explain), is the per-term
	// breakdown behind Score: which field each term matched, for how
	// much. Absent unless requested, so default search output is
	// byte-identical to before.
	Explain []TermScore `json:"explain,omitempty"`
	// What the upstream published beyond the above, carried so a
	// pass-through listing is the upstream's own (#207).
	Title        string          `json:"title,omitempty"`
	OutputSchema json.RawMessage `json:"outputSchema,omitempty"`
	Annotations  json.RawMessage `json:"annotations,omitempty"`
	Icons        json.RawMessage `json:"icons,omitempty"`
	Meta         json.RawMessage `json:"_meta,omitempty"`
}

// toolTags is a tool's effective tag list: the server's tags, inherited by
// every tool, plus the tool's own from config's toolTags (#1923).
func toolTags(view *config.Resolved, tool string) []string {
	if view == nil {
		return nil
	}
	own := view.ToolTags[tool]
	if len(view.Tags) == 0 {
		return own
	}
	if len(own) == 0 {
		return view.Tags
	}
	out := append([]string{}, view.Tags...)
	return append(out, own...)
}

// Tools returns every cached tool, optionally restricted to namespaces.
func (r *Registry) Tools(namespaces []string) []ToolInfo {
	r.mu.RLock()
	defer r.mu.RUnlock()
	if len(r.testTools) > 0 {
		return append([]ToolInfo(nil), r.testTools...)
	}

	want := map[string]bool{}
	for _, n := range namespaces {
		want[n] = true
	}

	var out []ToolInfo
	for _, name := range r.order {
		p := r.pools[name]
		view := r.views[name]
		if len(want) > 0 && !want[view.Namespace] && !want[name] {
			continue
		}
		all, _, _ := p.CachedSchemas()
		for _, t := range visibleTools(view, r.viewCatalogue(name, view, all)) {
			fn := codegen.ToolFuncName(t.Name)
			out = append(out, ToolInfo{
				Namespace:    view.Namespace,
				Server:       name,
				Tool:         t.Name,
				Tags:         toolTags(view, t.Name),
				Function:     view.Namespace + "." + fn,
				Call:         "tools." + view.Namespace + "." + fn + "(args)",
				Native:       view.Namespace + "_" + fn,
				Description:  t.Description,
				InputSchema:  effectiveViewSchema(view, t.Name, t.InputSchema),
				Execution:    t.Execution,
				Title:        t.Title,
				OutputSchema: t.OutputSchema,
				Annotations:  t.Annotations,
				Icons:        t.Icons,
				Meta:         t.Meta,
			})
		}
	}
	return out
}

// NamespacesFor is Namespaces narrowed to the caller's ceiling: a
// keyed caller sees only the namespaces its ceiling permits at least
// one tool in, with the tool count narrowed to the permitted tools, so
// a denied namespace is absent from the listing rather than merely
// uncallable. Anonymous callers get the unfiltered listing; a keyed
// caller whose ceiling cannot be resolved gets the resolution error.
func (r *Registry) NamespacesFor(ctx context.Context, prof config.Profile) ([]NamespaceInfo, error) {
	if err := r.refreshExpiredCatalogues(ctx); err != nil {
		return nil, err
	}
	infos := r.Namespaces(prof)
	ceiling, keyed, err := r.ceilingFor(ctx)
	if err != nil || !keyed || ceiling.allowsAll() {
		return infos, err
	}
	counts := make(map[string]int)
	for _, t := range r.Tools(nil) {
		if ceiling.allowsTool(t.Namespace, t.Tool) {
			counts[t.Namespace]++
		}
	}
	out := make([]NamespaceInfo, 0, len(infos))
	for _, info := range infos {
		n, ok := counts[info.Namespace]
		if !ok {
			continue
		}
		info.Tools = n
		out = append(out, info)
	}
	return out, nil
}

// ToolsFor is Tools narrowed to the caller's ceiling: a keyed caller
// sees only the tools its ceiling permits. Anonymous callers get the
// unfiltered listing; a keyed caller whose ceiling cannot be resolved
// gets the resolution error.
func (r *Registry) ToolsFor(ctx context.Context, namespaces []string) ([]ToolInfo, error) {
	if err := r.refreshExpiredCatalogues(ctx); err != nil {
		return nil, err
	}
	return r.filterToolsForCeiling(ctx, r.Tools(namespaces))
}

// refreshExpiredCatalogues ensures normal listing paths do not keep serving a
// modern catalogue after its upstream freshness deadline. The pool retains
// its existing stale-on-refetch-error behavior and retries on the next read.
func (r *Registry) refreshExpiredCatalogues(ctx context.Context) error {
	r.mu.RLock()
	pools := make([]*pool.Pool, 0, len(r.order))
	for _, name := range r.order {
		if p := r.pools[name]; p != nil && p.SchemaExpired() {
			pools = append(pools, p)
		}
	}
	r.mu.RUnlock()
	for _, p := range pools {
		if _, _, err := p.Schemas(ctx); err != nil {
			return err
		}
	}
	return nil
}

// filterToolsForCeiling drops every tool the context's ceiling does not
// permit. It is the listing half of authorizeToolCall: what a keyed
// caller cannot call, it cannot discover either.
func (r *Registry) filterToolsForCeiling(ctx context.Context, tools []ToolInfo) ([]ToolInfo, error) {
	ceiling, keyed, err := r.ceilingFor(ctx)
	if err != nil || !keyed || ceiling.allowsAll() {
		return tools, err
	}
	out := make([]ToolInfo, 0, len(tools))
	for _, t := range tools {
		if ceiling.allowsTool(t.Namespace, t.Tool) {
			out = append(out, t)
		}
	}
	return out, nil
}

// Search ranks tools against a free-text query. Exact and prefix matches on
// the tool name outrank description hits, which is enough to let an agent find
// the right tool without loading every schema.
func (r *Registry) Search(query string, limit int) []ToolInfo {
	return r.SearchSemantic(query, limit, false)
}

// SearchSemantic ranks tools against a query, optionally using local dense vector embeddings.
func (r *Registry) SearchSemantic(query string, limit int, semantic bool) []ToolInfo {
	return r.SearchSemanticOpts(query, limit, semantic, "", false)
}

// SearchSemanticOpts is SearchSemantic with the #1923 slice-1 options: tag
// restricts to tools carrying that tag (exact, case-insensitive — the
// --tag filter), and explain attaches each hit's per-term breakdown. The
// breakdown describes the keyword ranker, so explain forces the keyword
// path even when semantic was requested.
func (r *Registry) SearchSemanticOpts(query string, limit int, semantic bool, tag string, explain bool) []ToolInfo {
	if explain {
		semantic = false
	}
	terms := strings.Fields(strings.ToLower(query))
	all := r.Tools(nil)
	if tag != "" {
		filtered := all[:0]
		for _, t := range all {
			for _, tg := range t.Tags {
				if strings.EqualFold(tg, tag) {
					filtered = append(filtered, t)
					break
				}
			}
		}
		all = filtered
	}
	if len(all) == 0 {
		return nil
	}
	if len(terms) == 0 {
		if limit > 0 && len(all) > limit {
			all = all[:limit]
		}
		return all
	}

	if !semantic {
		scored := rankOpts(all, terms, true, explain)
		if len(scored) == 0 {
			scored = rankOpts(all, terms, false, explain)
		}
		sort.SliceStable(scored, func(i, j int) bool {
			if scored[i].Score != scored[j].Score {
				return scored[i].Score > scored[j].Score
			}
			return scored[i].Function < scored[j].Function
		})
		if limit > 0 && len(scored) > limit {
			scored = scored[:limit]
		}
		return scored
	}

	embedder, vIdx, gen := r.embedderSnapshot()
	ctx, cancel := context.WithTimeout(context.Background(), defaults.EmbeddingsSearchTimeout)
	defer cancel()

	queryVec, err := embedder.Embed(ctx, query)
	if err != nil || len(queryVec) == 0 {
		queryVec = catalog.Embed(query)
	}
	if len(queryVec) != catalog.VectorDim {
		// The configured embedder's dimension does not match the index
		// dimension: CosineSimilarity would silently score every stored
		// vector 0. Log the mismatch and fall back to the local embedder.
		log.Printf("mcpx: semantic search: embedder returned a %d-dimensional query vector, index dimension is %d; falling back to local embedder", len(queryVec), catalog.VectorDim)
		queryVec = catalog.Embed(query)
	}

	keywordScores := make(map[string]int)
	for _, t := range rank(all, terms, false) {
		keywordScores[t.Function] = t.Score
	}

	scored := make([]ToolInfo, 0, len(all))
	for _, t := range all {
		var tVec catalog.Vector
		if vIdx != nil {
			tVec, _ = vIdx.GetIfCurrent(t.Function, gen)
		}
		if len(tVec) == 0 {
			var err error
			tVec, err = embedder.Embed(ctx, t.Namespace+" "+t.Tool+" "+t.Description)
			if err != nil || len(tVec) == 0 {
				tVec = catalog.Embed(t.Namespace + " " + t.Tool + " " + t.Description)
			}
			if len(tVec) != 0 && len(tVec) != catalog.VectorDim {
				// Dimension mismatch: do not cache or score this vector
				// silently; fall back to the local embedder.
				log.Printf("mcpx: semantic search: embedder returned a %d-dimensional vector for %s, index dimension is %d; falling back to local embedder", len(tVec), t.Function, catalog.VectorDim)
				tVec = catalog.Embed(t.Namespace + " " + t.Tool + " " + t.Description)
			}
			if vIdx != nil && len(tVec) > 0 {
				if !vIdx.PutIfCurrent(t.Function, tVec, gen) {
					log.Printf("mcpx: semantic search: cache vector for %s skipped: embedding generation changed", t.Function)
				}
			}
		}
		sim := queryVec.CosineSimilarity(tVec)
		kwScore := keywordScores[t.Function]
		// Combined hybrid score: 60% semantic cosine, 40% keyword
		combined := float32(kwScore)*0.4 + (sim*100.0)*0.6
		if fb := r.FeedbackStore(); fb != nil {
			// Feedback recorded by the call path is keyed by the server
			// identity, while ranking asks by this view's function name;
			// pass the server identity as an alias so both spellings of
			// the same tool share one feedback history.
			alias := ""
			if t.Server != "" {
				alias = t.Server + "." + t.Tool
			}
			execMult, retrMult := fb.ToolFeedbackAdjustment(t.Function, alias)
			combined = combined * retrMult * (0.5 + 0.5*execMult)
		}
		if combined > 15.0 || kwScore > 0 {
			tCopy := t
			tCopy.Score = int(combined)
			tCopy.InputSchema = nil
			scored = append(scored, tCopy)
		}
	}
	sort.SliceStable(scored, func(i, j int) bool {
		if scored[i].Score != scored[j].Score {
			return scored[i].Score > scored[j].Score
		}
		return scored[i].Function < scored[j].Function
	})
	if limit > 0 && len(scored) > limit {
		scored = scored[:limit]
	}
	return scored
}

// rank scores tools against terms. When requireAll is set a tool must match
// every term; otherwise one match is enough.
func rank(all []ToolInfo, terms []string, requireAll bool) []ToolInfo {
	return rankOpts(all, terms, requireAll, false)
}

// rankOpts is rank, optionally recording each hit's per-term breakdown.
func rankOpts(all []ToolInfo, terms []string, requireAll bool, explain bool) []ToolInfo {
	scored := make([]ToolInfo, 0, len(all))
	for _, t := range all {
		score, matchedAll, breakdown := scoreTool(t, terms)
		if (requireAll && !matchedAll) || score == 0 {
			continue
		}
		t.Score = score
		if explain {
			t.Explain = breakdown
		}
		t.InputSchema = nil // keep search output small
		scored = append(scored, t)
	}
	return scored
}

// scoreTool sums termScore over the query terms and reports whether every
// term matched something. The tiers, highest first: exact name 100, name
// prefix 60, tag 50, name substring 40, a split/stemmed name word 40,
// function substring 30, namespace 20, description 10, and — only when a
// term matched no exact tier — a typo of a name word or the namespace 5
// (#1923 slice 2).
func scoreTool(t ToolInfo, terms []string) (int, bool, []TermScore) {
	name := strings.ToLower(t.Tool)
	fn := strings.ToLower(t.Function)
	desc := strings.ToLower(t.Description)
	ns := strings.ToLower(t.Namespace)
	words := splitToolWords(t.Tool)

	score, matchedAll := 0, true
	var breakdown []TermScore
	for _, term := range terms {
		field, points := termScore(term, name, fn, desc, ns, words, t.Tags)
		if points == 0 {
			matchedAll = false
		}
		score += points
		breakdown = append(breakdown, TermScore{Term: term, Field: field, Points: points})
	}
	return score, matchedAll, breakdown
}

func termScore(term, name, fn, desc, ns string, words []string, tags []string) (string, int) {
	switch {
	case name == term:
		return "name", 100
	case strings.HasPrefix(name, term):
		return "name-prefix", 60
	case tagMatch(tags, term):
		return "tag", 50
	case strings.Contains(name, term):
		return "name", 40
	case wordMatch(words, term):
		return "name-word", 40
	case strings.Contains(fn, term):
		return "function", 30
	case strings.Contains(ns, term):
		return "namespace", 20
	case strings.Contains(desc, term):
		return "description", 10
	case typoMatch(term, ns, words):
		return "name-typo", 5
	}
	return "", 0
}

// typoMatch is the #1923 slice-2 typo tier: the term is a near miss of a
// tool-name word or of the namespace, measured by the shared nearmiss
// matcher (Damerau-Levenshtein, so a transposition costs one edit). The
// reach is the docs/proposals.md distance of at most 2, scaled by name
// length in the nearmiss spirit: a name shorter than five characters
// allows only one edit, because at that length two edits is a different
// word, not a typo ("disk" is not a misspelling of "dir"). It runs only
// after every exact tier above has missed, against names only (never
// descriptions or tags), and scores below all of them, so an exact
// query's results and ordering are unchanged. A term shorter than three
// characters is never a typo candidate.
func typoMatch(term, ns string, words []string) bool {
	if len(term) < 3 {
		return false
	}
	if ns != "" && nearmiss.Distance(term, ns) <= typoReach(ns) {
		return true
	}
	for _, w := range words {
		if nearmiss.Distance(term, w) <= typoReach(w) {
			return true
		}
	}
	return false
}

// typoReach is how far a name of this length may drift and still count
// as a typo of the term: two edits for names of five or more characters,
// one below that.
func typoReach(name string) int {
	if len(name) >= 5 {
		return 2
	}
	return 1
}

// tagMatch: a term matches a tag when it equals the tag, equals the tag
// stemmed, or equals one of the tag's own words stemmed — tags are phrases
// as often as single words ("screen capture").
func tagMatch(tags []string, term string) bool {
	st := stemWord(term)
	for _, tag := range tags {
		tag = strings.ToLower(tag)
		if tag == term || stemWord(tag) == st {
			return true
		}
		for _, w := range splitToolWords(tag) {
			if stemWord(w) == st {
				return true
			}
		}
	}
	return false
}

// wordMatch: the stemmed term equals a stemmed name word, or prefixes one
// — "screenshots" finds take_screenshot, "screen" finds it too.
func wordMatch(words []string, term string) bool {
	st := stemWord(term)
	for _, w := range words {
		if stemWord(w) == st || strings.HasPrefix(w, term) {
			return true
		}
	}
	return false
}

// splitToolWords splits a tool name on '_' / '-' and camelCase boundaries:
// take_screenshot and takeScreenshot both give [take screenshot].
func splitToolWords(name string) []string {
	var out []string
	var cur []rune
	flush := func() {
		if len(cur) > 0 {
			out = append(out, strings.ToLower(string(cur)))
			cur = cur[:0]
		}
	}
	var prev rune
	for _, r := range name {
		switch {
		case r == '_' || r == '-' || r == ' ':
			flush()
		case r >= 'A' && r <= 'Z' && len(cur) > 0 && prev >= 'a' && prev <= 'z':
			flush()
			cur = append(cur, r)
		default:
			cur = append(cur, r)
		}
		prev = r
	}
	flush()
	return out
}

// stemWord is a light hand-written English suffix stemmer (#1923): fold
// -ing / -ed / -es / -s so plurals and verb forms meet their base word.
// Deliberately crude — search vocabulary, not linguistics — and applied
// to both sides of a comparison, so an over-stemmed pair still meets.
func stemWord(w string) string {
	switch {
	case len(w) > 5 && strings.HasSuffix(w, "ing"):
		return w[:len(w)-3]
	case len(w) > 4 && strings.HasSuffix(w, "ed"):
		return w[:len(w)-2]
	case len(w) > 4 && (strings.HasSuffix(w, "sses") || strings.HasSuffix(w, "xes") ||
		strings.HasSuffix(w, "zes") || strings.HasSuffix(w, "ches") || strings.HasSuffix(w, "shes")):
		// -es is a real suffix only after a sibilant: classes -> class,
		// boxes -> box. Elsewhere the plural marker is the -s alone
		// (files -> file, not fil).
		return w[:len(w)-2]
	case len(w) > 3 && strings.HasSuffix(w, "s") && !strings.HasSuffix(w, "ss"):
		return w[:len(w)-1]
	}
	return w
}

// selector is one entry from a types/catalog request: a namespace, or a
// namespace and a single tool within it.
type selector struct {
	ns   string
	tool string
}

func parseSelectors(names []string) []selector {
	var out []selector
	for _, n := range names {
		for _, part := range strings.Split(n, ",") {
			part = strings.TrimSpace(part)
			if part == "" {
				continue
			}
			// A dot separates namespace from tool. Namespaces are sanitised
			// identifiers and never contain one, so the split is unambiguous.
			if i := strings.Index(part, "."); i > 0 {
				out = append(out, selector{ns: part[:i], tool: part[i+1:]})
				continue
			}
			out = append(out, selector{ns: part})
		}
	}
	return out
}

// CodegenNamespaces builds the codegen model for the requested selectors.
//
// A selector is either a namespace ("chrome_devtools") or one tool within it
// ("chrome_devtools.click"). Asking for a single tool is the difference
// between 4,402 tokens and about 90, which matters when an agent already
// knows the name and only needs the argument shape.
//
// An empty list means every namespace.
func (r *Registry) CodegenNamespaces(names []string, prof config.Profile) ([]codegen.Namespace, error) {
	sels := parseSelectors(names)

	// Namespaces wanted whole, and the specific tools wanted from others.
	whole := map[string]bool{}
	tools := map[string]map[string]bool{}
	for _, sel := range sels {
		if sel.tool == "" {
			whole[sel.ns] = true
			continue
		}
		if tools[sel.ns] == nil {
			tools[sel.ns] = map[string]bool{}
		}
		tools[sel.ns][sel.tool] = true
	}

	r.mu.RLock()
	defer r.mu.RUnlock()

	if len(r.testTools) > 0 {
		byNS := map[string][]codegen.Tool{}
		for _, t := range r.testTools {
			if len(sels) > 0 && !whole[t.Namespace] && (tools[t.Namespace] == nil || !tools[t.Namespace][t.Tool]) {
				continue
			}
			byNS[t.Namespace] = append(byNS[t.Namespace], codegen.Tool{
				Name:        t.Tool,
				Description: t.Description,
				Tags:        t.Tags,
				InputSchema: t.InputSchema,
			})
		}
		var nsList []string
		for ns := range byNS {
			nsList = append(nsList, ns)
		}
		sort.Strings(nsList)
		var out []codegen.Namespace
		for _, ns := range nsList {
			out = append(out, codegen.Namespace{
				Name:  ns,
				Tools: byNS[ns],
			})
		}
		return out, nil
	}

	matchedNS := map[string]bool{}
	matchedTool := map[string]bool{}
	var out []codegen.Namespace
	for _, name := range r.order {
		p := r.pools[name]
		view := r.views[name]
		if !prof.Includes(view) {
			continue
		}
		ns := view.Namespace

		wantWhole := whole[ns] || whole[name]
		wantTools := tools[ns]
		if wantTools == nil {
			wantTools = tools[name]
		}
		if len(sels) > 0 && !wantWhole && wantTools == nil {
			continue
		}
		matchedNS[ns], matchedNS[name] = true, true

		all, _, at := p.CachedSchemas()
		cached := visibleTools(view, r.viewCatalogue(name, view, all))
		cn := codegen.Namespace{
			Name: ns, Server: name,
			Description: view.Description,
			Prelude:     view.Prelude,
		}
		cn.Cold = at.IsZero() && !view.ScriptOnly()
		if view.Virtual() {
			cn.Cold = !r.virtualCached(view)
		}
		if cn.Cold && !wantWhole && len(sels) > 0 {
			for requested := range wantTools {
				cn.LazyTools = append(cn.LazyTools, requested)
				matchedTool[ns+"."+requested], matchedTool[name+"."+requested] = true, true
			}
			sort.Strings(cn.LazyTools)
		}
		// Server guidance is long and describes a whole namespace, so it is
		// noise when a single tool was asked for.
		if wantWhole || len(sels) == 0 {
			cn.Instructions = p.Instructions()
		}
		for _, t := range cached {
			if !wantWhole && len(sels) > 0 {
				if !wantTools[t.Name] && !wantTools[codegen.ToolFuncName(t.Name)] {
					continue
				}
				matchedTool[ns+"."+t.Name] = true
				matchedTool[ns+"."+codegen.ToolFuncName(t.Name)] = true
				matchedTool[name+"."+t.Name] = true
			}
			cn.Tools = append(cn.Tools, codegen.Tool{
				Name:         t.Name,
				Description:  t.Description,
				Tags:         toolTags(view, t.Name),
				InputSchema:  effectiveViewSchema(view, t.Name, t.InputSchema),
				OutputSchema: t.OutputSchema,
			})
		}
		out = append(out, cn)
	}

	var unknown []string
	for _, sel := range sels {
		if !matchedNS[sel.ns] {
			unknown = append(unknown, sel.ns)
			continue
		}
		if sel.tool != "" && !matchedTool[sel.ns+"."+sel.tool] {
			unknown = append(unknown, sel.ns+"."+sel.tool)
		}
	}
	if len(unknown) > 0 {
		sort.Strings(unknown)
		return out, fmt.Errorf("unknown namespace or tool: %s", strings.Join(unknown, ", "))
	}
	return out, nil
}

// UnknownServer is a request naming a server or namespace that is not
// configured: the caller's mistake, which every /v1 route answers with 400.
// It was 400 from some routes and 502 from others (conflict #12), because
// each route decided by itself and most decided "upstream failed".
type UnknownServer struct{ Name string }

func (e UnknownServer) Error() string { return fmt.Sprintf("unknown server or namespace %q", e.Name) }

// HiddenTool is a call to a tool this server's `tools`/`excludeTools`
// configuration removes. Hiding a tool only from listings left it callable
// by any script that knew its name, so a deny list denied nothing.
type HiddenTool struct{ Server, Tool string }

func (e HiddenTool) Error() string {
	return fmt.Sprintf("tool %q on %q is hidden by its tools/excludeTools configuration", e.Tool, e.Server)
}

// failureStatus is the HTTP status of a failed upstream request: 400 when
// the request named nothing, 502 when the server behind it failed.
func failureStatus(err error) int {
	var unknown UnknownServer
	var hidden HiddenTool
	var secret SecretRequired
	var denied ErrWriteDenied
	var ceilingDenied toolCeilingDenied
	var notConfirmed ErrNotConfirmed
	var argDenied ErrArgumentRuleDenied
	var unknownOutcome ErrUnknownOutcome
	switch {
	case errors.As(err, &unknownOutcome):
		// The daemon has durable state that makes repeating this write unsafe.
		return http.StatusConflict
	case errors.As(err, &denied):
		// The write policy refused the call: a permission answer, not
		// a bad request and not an upstream failure.
		return http.StatusForbidden
	case errors.As(err, &ceilingDenied):
		return http.StatusForbidden
	case errors.As(err, &notConfirmed):
		// The confirmation gate refused the call (#6116): nobody
		// confirmed it -- in a headless session, nobody could. That
		// is a permission answer like the write policy's, not an
		// upstream failure; answering 502 here made the gate
		// indistinguishable from a tool that ran and broke.
		return http.StatusForbidden
	case errors.As(err, &secret):
		// A conflict with the state of the daemon, not a fault in the request
		// and not a failure of the server: it can succeed once a value exists.
		return http.StatusConflict
	case errors.As(err, &unknown), errors.As(err, &hidden), errors.As(err, &argDenied):
		// An argument-rule refusal is 400 like a hidden tool (#1986):
		// the caller's arguments broke a configured constraint.
		return http.StatusBadRequest
	}
	return http.StatusBadGateway
}

// Call dispatches a tool call, resolving the server's scope against the
// caller's context to pick the instance.
// mountCall resolves a call addressed to a tool of a virtual
// namespace (#1933 slice 3). handled is false when the addressed
// tool is not a mount (an ordinary tool, or a script view of the
// namespace), and the caller proceeds as usual. For a mount it
// returns the home server, the tool's real name there, and the
// arguments with the mount's pins merged over the caller's. The
// namespace's own gate runs here, before the call leaves it --
// visibility (its include/exclude lists) and preconditions -- so a
// mount the namespace hides is not callable by name either; the
// home server's views, policies and process then see the call
// exactly as if it had been addressed there, so history and the
// write ledger record the home server and the real tool name.
// Argument rules apply at both levels, matching the advertised
// schema: the mounting namespace's (keyed by the qualified From)
// are checked here, and the home view's apply on the far side.
// Every call
// entry point (Call, CallAsk, CallReporting) routes through here,
// so a mount behaves the same however it is invoked.
func (r *Registry) mountCall(server, tool string, cc config.CallContext, args any) (string, string, any, bool, error) {
	view, ok := r.View(server)
	if !ok || !view.Virtual() {
		return "", "", nil, false, nil
	}
	tv, ok := view.ToolViews[tool]
	if !ok || tv.MountServer == "" {
		return "", "", nil, false, nil
	}
	// The addressed namespace's own blocked state gates the call
	// before it leaves, exactly as resolveAndGuard gates an
	// ordinary one: its own missing secrets, the servers it
	// requires, and -- through blockedBy -- its mount sources.
	// Without this a namespace whose declared dependency waits on
	// a secret would still execute any mount whose home server is
	// ready, and the dependency's secret request would never be
	// raised on the call path (Codex P2 on PR #8632).
	if err := r.refuseBlocked(server); err != nil {
		return "", "", nil, false, err
	}
	if !view.VisibleTool(tool) {
		// The same answer resolveAndGuard gives for a tool the
		// addressed namespace does not expose.
		if ok, reason := view.PassesPreconditions(tool, func(s string) bool { _, exists := r.Pool(s); return exists }); !ok {
			return "", "", nil, false, fmt.Errorf("tool %q failed preconditions: %s", tool, reason)
		}
		return "", "", nil, false, HiddenTool{Server: server, Tool: tool}
	}
	merged := mergePinnedArgs(args, tv.Pin)
	// The mounting namespace's own argument rules are advertised
	// on the mount (keyed by the qualified From, as
	// effectiveViewSchema generates them), so they are enforced
	// here, against the pin-merged arguments the home server
	// will receive; the home view's rules then apply there as
	// usual (Codex P2 on PR #8632).
	if !view.ArgumentRules.Empty() {
		if v := view.ArgumentRules.Check(ruleToolName(view, tool), merged); v != nil {
			return "", "", nil, false, ErrArgumentRuleDenied{Tool: server + "." + tool, Violation: v}
		}
	}
	return tv.MountServer, tv.MountTool, merged, true, nil
}

// virtualCached reports whether every mount source of a virtual
// namespace has a cached catalogue. A virtual namespace has no
// catalogue of its own to be ready; its readiness is its sources'.
func (r *Registry) virtualCached(view *config.Resolved) bool {
	for _, tv := range view.ToolViews {
		if tv.MountServer == "" {
			continue
		}
		sp, ok := r.pools[tv.MountServer]
		if !ok || sp == nil {
			return false
		}
		if _, _, sat := sp.CachedSchemas(); sat.IsZero() {
			return false
		}
	}
	return true
}

func (r *Registry) Call(ctx context.Context, server, tool string, cc config.CallContext, args any) (json.RawMessage, error) {
	if server == "" {
		if idx := strings.IndexAny(tool, ":."); idx > 0 {
			candServer := tool[:idx]
			candTool := tool[idx+1:]
			if _, ok := r.Pool(candServer); ok {
				server = candServer
				tool = candTool
			}
		}
	}
	if server == "" {
		r.mu.RLock()
		for _, name := range r.order {
			view := r.views[name]
			if view != nil && view.VisibleTool(tool) {
				server = name
				break
			}
		}
		if server == "" {
			for _, name := range r.order {
				p := r.pools[name]
				if p != nil {
					tools, _, _ := p.CachedSchemas()
					for _, t := range tools {
						if t.Name == tool {
							server = name
							break
						}
					}
					if server != "" {
						break
					}
				}
			}
		}
		r.mu.RUnlock()
	}

	// A call into a virtual namespace (#1933 slice 3) is a call to
	// the mounted tool on its home server: the mount's pins merge
	// over the caller's arguments first, then the home server's own
	// views, policies and pool see the call exactly as if it had
	// been addressed there -- so history and the write ledger record
	// the home server and the real tool name, while the caller
	// addressed the mount. The home server is never itself virtual
	// (config validation refuses a mount of a mount), so this
	// delegation is exactly one hop.
	if target, targetTool, merged, handled, err := r.mountCall(server, tool, cc, args); err != nil {
		return nil, err
	} else if handled {
		return r.Call(ctx, target, targetTool, cc, merged)
	}
	if err := r.authorizeToolCall(ctx, server, tool); err != nil {
		return nil, err
	}

	p, ok := r.Pool(server)
	if !ok {
		return nil, UnknownServer{Name: server}
	}
	rs, effTool, effArgs, script, err := r.resolveAndGuard(ctx, p, server, tool, cc, args)
	if err != nil {
		return nil, err
	}
	if script != nil {
		return r.callScriptWithLedger(withParentSession(ctx, cc.ParentSessionID), p, server, effTool, script, effArgs, cc.SessionID, "call")
	}
	defer r.joinAsk(ctx, server, rs.Key)()
	res, err := r.callWithLedger(withRequestedCallTimeout(ctx), p, server, effTool, effArgs, rs, "call")

	if err != nil {
		return nil, r.explainCall(ctx, server, tool, args, err)
	}
	return res, nil
}

func toolReadOnly(p *pool.Pool, tool string) bool {
	return toolReadOnlyFor(context.Background(), p, tool)
}

func toolReadOnlyFor(ctx context.Context, p *pool.Pool, tool string) bool {
	if p == nil {
		return false
	}
	tools, at, expired := policySchemas(ctx, p)
	// A missing, invalidated, or expired catalogue cannot be trusted to
	// exempt the call: Pool.Invalidate clears the timestamp but retains
	// the old tools, and an expired deadline means the annotations may
	// no longer hold. Conservatively treat all of those as a write.
	if at.IsZero() || expired {
		return false
	}
	for _, candidate := range tools {
		if candidate.Name == tool {
			return policy.Classify(candidate.Annotations).ReadOnly
		}
	}
	// Missing annotations are conservatively treated as a write.
	return false
}

func (r *Registry) callWithLedger(ctx context.Context, p *pool.Pool, server, tool string, args any, rs config.ResolvedScope, surface string) (json.RawMessage, error) {
	var dispatched atomic.Bool
	callCtx := mcpclient.WithToolCallDispatchHook(ctx, func() { dispatched.Store(true) })
	result, err := p.Call(callCtx, rs, tool, args)
	// The unknown-outcome classification honors the operator's
	// readOnlyTools declaration (#6493) as well as the annotation-based
	// classification: a declared read-only tool's post-dispatch failure
	// cannot have written, so it must not record an unknown outcome and
	// block later writes. declaredReadOnly reads the requested server's
	// view -- the same name this call was made under.
	readOnly := toolReadOnlyFor(ctx, p, tool) || r.declaredReadOnly(server, tool)
	if err != nil && dispatched.Load() && !readOnly && r.writeLedger != nil && !mcpclient.IsConclusiveUpstreamError(err) && !r.taskCancelled(ctx) {
		return nil, r.recordUnknownOutcome(p, server, tool, args, surface)
	}
	return result, err
}

// taskCancelled reports whether this call is a task's inner call whose
// task context was cancelled (#8922). A tasks/cancel is a protocol-level
// disposition owned by the task store: the task's status becomes
// cancelled, visible to the client that cancelled it, so the outcome is
// accounted for -- not unknown. Recording it poisoned the server: the
// conformance suite cancels the task it just created as cleanup, the
// in-flight upstream call aborted with the cancellation, and every
// later non-read-only call to that server was refused as an unknown
// write. A task call that fails while its context is still live (a
// genuine transport failure) still records, exactly as before. The mark
// reaches this check three ways: directly, for the in-process surfaces
// (mcpserver.WithinTask); restored from the X-Mcpx-Task-Execution
// header for calls that crossed the daemon API, where context values do
// not travel (mcpclient.TaskExecutionFrom); and, for an interruptible
// (ask) call, through the ask table -- an asked call starts before its
// task exists, so the flag can only be set retroactively, when the
// task's cancellation abandons the ask (Registry.markAskTaskCancelled).
func (r *Registry) taskCancelled(ctx context.Context) bool {
	if ctx.Err() == nil {
		return false
	}
	if mcpserver.WithinTask(ctx) || mcpclient.TaskExecutionFrom(ctx) {
		return true
	}
	id, _ := ctx.Value(askCallKey{}).(string)
	return r.askTaskCancelled(id)
}

// ledgerLookupFor finds an unknown-outcome block affecting server, across
// every name sharing its pool. Pools are shared by process identity, so an
// alias added later must not lose the block recorded under the earlier
// creating name: all names mapping to the same pool are checked, plus the
// requested and canonical spellings.
func (r *Registry) ledgerLookupFor(server string, p *pool.Pool) (unknownWriteRecord, bool) {
	if r.writeLedger == nil {
		return unknownWriteRecord{}, false
	}
	seen := map[string]bool{}
	var candidates []string
	add := func(name string) {
		if name == "" || seen[name] {
			return
		}
		seen[name] = true
		candidates = append(candidates, name)
	}
	add(server)
	add(r.CanonicalName(server))
	if p != nil {
		add(p.Name())
		r.mu.RLock()
		for name, other := range r.pools {
			if other == p {
				add(name)
			}
		}
		r.mu.RUnlock()
	}
	for _, name := range candidates {
		if record, blocked := r.writeLedger.Lookup(name); blocked {
			return record, true
		}
	}
	return unknownWriteRecord{}, false
}

func (r *Registry) recordUnknownOutcome(p *pool.Pool, fallbackServer, tool string, args any, surface string) error {
	// Record under the requested server's canonical name so `mcpx writes
	// clear <server>` names the same key the refusal names, and so the
	// block survives a restart that changes which alias created the pool.
	server := r.CanonicalName(fallbackServer)
	if server == "" {
		server = fallbackServer
	}
	if server == "" && p != nil {
		server = p.Name()
	}
	digest := sha256.Sum256([]byte(policy.CanonicalArgs(args)))
	record := unknownWriteRecord{
		Server: server, Tool: tool,
		ArgsSHA256: hex.EncodeToString(digest[:]),
		At:         time.Now().UTC(), Surface: surface,
	}
	return ErrUnknownOutcome{Record: record, PersistenceError: r.writeLedger.Record(record)}
}

// resolveAndGuard picks the instance key for a tool call and applies the
// consumer policies. Every path that calls a tool goes through it: the ask
// path once skipped both, so a destructive-tool guard was off for exactly the
// clients that declared they could answer it.
//
// script is non-nil when the call names a script-backed view (#1933 slice
// 2): the caller must run it locally with callScriptView, never through
// the pool, so a script view cannot fall through to an upstream tool.
func (r *Registry) resolveAndGuard(ctx context.Context, p *pool.Pool, server, tool string, cc config.CallContext, args any) (config.ResolvedScope, string, any, *config.ToolView, error) {
	// A call through a declared tool view (#1933 slice 1) names the
	// view; everything past this point -- policies, the destructive
	// floor, the pool, history -- works with the target's real name
	// and the effective arguments, pins merged over the caller's.
	effTool, effArgs := tool, args
	var script *config.ToolView

	// The view, not the pool: aliases share one pool and filter differently.
	if view, ok := r.View(server); ok {
		// Before the child is touched: a server waiting for a secret is not
		// started just to fail.
		if err := r.refuseBlocked(server); err != nil {

			return config.ResolvedScope{}, "", nil, nil, err
		}
		if !view.VisibleTool(tool) {
			if ok, reason := view.PassesPreconditions(tool, func(s string) bool { _, exists := r.Pool(s); return exists }); !ok {
				return config.ResolvedScope{}, "", nil, nil, fmt.Errorf("tool %q failed preconditions: %s", tool, reason)
			}
			return config.ResolvedScope{}, "", nil, nil, HiddenTool{Server: server, Tool: tool}
		}
		if tv, isView := view.ToolViews[tool]; isView {
			if tv.Command != "" || tv.File != "" {
				// A script-backed view has no upstream name: the view's
				// own name is what policies and rules identify it by.
				script = &tv
			} else {
				effTool = tv.From
			}
			effArgs = mergePinnedArgs(args, tv.Pin)

		}
	}
	rs, selected := generatedScope(ctx, p)
	if !selected {
		rs = r.disambiguate(ctx, p, cc, r.resolvedFor(p, cc))
	}
	asked, err := r.applyWritePolicyFor(ctx, p, server, effTool, cc, effArgs, script)
	if err != nil {
		return config.ResolvedScope{}, "", nil, nil, err

	}
	if !asked {
		// Not asked by the write policy: the destructive floor still
		// gets its say. Under ask the policy already asked once, and
		// asking twice about one call would be noise, not consent.
		if err := r.confirmDestructiveFor(ctx, p, server, effTool, cc, script); err != nil {
			return config.ResolvedScope{}, "", nil, nil, err
		}
	}
	return rs, effTool, effArgs, script, nil

}

// ReadResource dispatches a resource read.
func (r *Registry) ReadResource(ctx context.Context, server, uri string, cc config.CallContext) (json.RawMessage, error) {
	p, ok := r.Pool(server)
	if !ok {
		return nil, UnknownServer{Name: server}
	}
	if err := r.refuseBlocked(server); err != nil {
		return nil, err
	}
	rs := r.resolvedFor(p, cc)
	// The listing drops a leading '/', so mcpx://ns/abs/doc names /abs/doc;
	// the server only knows its own spelling.
	return p.ReadResource(ctx, rs, upstreamResourceURI(ctx, p, uri))
}

// PromptInfo is one prompt, with the namespace it came from.
type PromptInfo struct {
	Namespace   string                     `json:"namespace"`
	Server      string                     `json:"server"`
	Name        string                     `json:"name"`
	Title       string                     `json:"title,omitempty"`
	Description string                     `json:"description,omitempty"`
	Arguments   []mcpclient.PromptArgument `json:"arguments,omitempty"`
	Icons       json.RawMessage            `json:"icons,omitempty"`
	Meta        json.RawMessage            `json:"_meta,omitempty"`
}

// ResourceInfo is one resource, with the namespace it came from.
type ResourceInfo struct {
	Namespace   string          `json:"namespace"`
	Server      string          `json:"server"`
	URI         string          `json:"uri"`
	Name        string          `json:"name,omitempty"`
	Description string          `json:"description,omitempty"`
	MimeType    string          `json:"mimeType,omitempty"`
	Title       string          `json:"title,omitempty"`
	Size        *int64          `json:"size,omitempty"`
	Annotations json.RawMessage `json:"annotations,omitempty"`
	Icons       json.RawMessage `json:"icons,omitempty"`
	Meta        json.RawMessage `json:"_meta,omitempty"`
}

// resourceInfo is one cached resource or template under its namespace.
func resourceInfo(ns, server, uri string, res mcpclient.Resource) ResourceInfo {
	return ResourceInfo{
		Namespace: ns, Server: server, URI: uri,
		Name: res.Name, Description: res.Description, MimeType: res.MimeType,
		Title: res.Title, Size: res.Size, Annotations: res.Annotations,
		Icons: res.Icons, Meta: res.Meta,
	}
}

// Prompts aggregates every prompt across the configured servers.
func (r *Registry) Prompts(namespaces []string) []PromptInfo {
	want := map[string]bool{}
	for _, n := range namespaces {
		want[n] = true
	}
	r.mu.RLock()
	defer r.mu.RUnlock()

	var out []PromptInfo
	for _, name := range r.order {
		p := r.pools[name]
		view := r.views[name]
		if len(want) > 0 && !want[view.Namespace] && !want[name] {
			continue
		}
		for _, pr := range p.CachedPrompts() {
			out = append(out, PromptInfo{
				Namespace: view.Namespace, Server: name, Name: pr.Name,
				Title: pr.Title, Description: pr.Description, Arguments: pr.Arguments,
				Icons: pr.Icons, Meta: pr.Meta,
			})
		}
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].Namespace != out[j].Namespace {
			return out[i].Namespace < out[j].Namespace
		}
		return out[i].Name < out[j].Name
	})
	return out
}

// Resources aggregates every resource across the configured servers.
func (r *Registry) Resources(namespaces []string) []ResourceInfo {
	want := map[string]bool{}
	for _, n := range namespaces {
		want[n] = true
	}
	r.mu.RLock()
	defer r.mu.RUnlock()

	var out []ResourceInfo
	for _, name := range r.order {
		p := r.pools[name]
		view := r.views[name]
		if len(want) > 0 && !want[view.Namespace] && !want[name] {
			continue
		}
		_, resources, _ := p.CachedSchemas()
		for _, res := range resources {
			// Templates share the cache (see pool.CachedTemplates) and
			// have no uri; listing one here put an entry with an empty
			// URI in resources/list, which no revision's schema allows.
			if res.URITemplate != "" {
				continue
			}
			out = append(out, resourceInfo(view.Namespace, name, res.URI, res))
		}
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].Namespace != out[j].Namespace {
			return out[i].Namespace < out[j].Namespace
		}
		return out[i].URI < out[j].URI
	})
	return out
}

// ResourceTemplates aggregates templated resources across servers.
func (r *Registry) ResourceTemplates(namespaces []string) []ResourceInfo {
	want := map[string]bool{}
	for _, n := range namespaces {
		want[n] = true
	}
	r.mu.RLock()
	defer r.mu.RUnlock()
	var out []ResourceInfo
	for _, name := range r.order {
		p := r.pools[name]
		view := r.views[name]
		if len(want) > 0 && !want[view.Namespace] && !want[name] {
			continue
		}
		for _, t := range p.CachedTemplates() {
			out = append(out, resourceInfo(view.Namespace, name, t.URITemplate, t))
		}
	}
	return out
}

// GetPrompt renders one prompt.
func (r *Registry) GetPrompt(ctx context.Context, server, name string, args map[string]string, cc config.CallContext) (json.RawMessage, error) {
	p, ok := r.Pool(server)
	if !ok {
		return nil, UnknownServer{Name: server}
	}
	if err := r.refuseBlocked(server); err != nil {
		return nil, err
	}
	return p.GetPrompt(ctx, r.resolvedFor(p, cc), name, args)
}

// resolvedFor resolves a server's scope and records the association so
// the caller can later release exactly what it created.
func (r *Registry) resolvedFor(p *pool.Pool, cc config.CallContext) config.ResolvedScope {
	scope := p.Config().Scope
	rs := scope.Resolve(cc)
	key, degraded := rs.Key, rs.Degraded
	if degraded != "" {
		r.warnDegraded(p.Name(), scope, key, degraded)
	}
	if cc.CallID != "" {
		r.sessMu.Lock()
		st, ok := r.leases[cc.CallID]
		if !ok {
			st = &leaseState{owned: map[string]string{}, owner: cc.Owner}
			r.leases[cc.CallID] = st
		}
		st.lastSeen = time.Now()
		if cc.CallerOwned(key) {
			st.owned[p.Name()] = key
		}
		r.sessMu.Unlock()
	}
	return rs
}

// warnDegraded reports a scope that could not be resolved as configured, once
// per server, resolved key and reason. Silent degradation would look like a
// performance problem rather than a configuration one, so the line names the
// key the scope actually degraded to: only some scopes fall back to per-call
// isolation, while repo/worktree/cwd degrade to a directory shared by every
// caller in it and parent-session can degrade to the session key.
func (r *Registry) warnDegraded(server string, scope config.Scope, key, reason string) {
	k := server + "\x00" + string(scope) + "\x00" + key + "\x00" + reason
	if _, seen := r.degraded.LoadOrStore(k, true); seen {
		return
	}
	r.logf("server %q: scope %q degraded to %s: %s", server, scope, key, reason)
}

// LeaseOwner reports the per-user key that created a caller lease ("" for
// the daemon owner) and whether the handle is a live lease at all (#21056).
func (r *Registry) LeaseOwner(callID string) (string, bool) {
	r.sessMu.Lock()
	defer r.sessMu.Unlock()
	st, ok := r.leases[callID]
	if !ok || st == nil {
		return "", false
	}
	return st.owner, true
}

// ReleaseCaller stops instances created for a caller whose scope made them
// caller-private. A shared or long-lived scope is left alone: another caller
// may legitimately still want it.
func (r *Registry) ReleaseCaller(callID string) int {
	if callID == "" {
		return 0
	}
	r.sessMu.Lock()
	st := r.leases[callID]
	delete(r.leases, callID)
	r.sessMu.Unlock()
	if st == nil {
		return 0
	}
	n := 0
	for server, key := range st.owned {
		if p, ok := r.Pool(server); ok {
			n += p.ReleaseKey(key)
		}
	}
	if n > 0 {
		r.logf("released %d instance(s) for caller %s", n, callID)
	}
	return n
}

// KillCaller ends the instances created for a caller, even when they are
// busy (#1931 slice 2). ReleaseCaller detaches the caller and stops only
// the owned instances that are already idle; KillCaller is the force path:
// every owned instance is ended and the caller is detached either way. The
// address in both cases is the caller session handle (the lease key): kill
// ends what that session created, not one instance by id. The second result
// reports whether the handle was known at all, so the route can refuse an
// unknown handle instead of answering an empty success.
func (r *Registry) KillCaller(callID string) (int, bool) {
	if callID == "" {
		return 0, false
	}
	r.sessMu.Lock()
	st := r.leases[callID]
	delete(r.leases, callID)
	r.sessMu.Unlock()
	if st == nil {
		return 0, false
	}
	n := 0
	for server, key := range st.owned {
		if p, ok := r.Pool(server); ok {
			n += p.KillKey(key)
		}
	}
	if n > 0 {
		r.logf("killed %d instance(s) for caller %s", n, callID)
	}
	return n, true
}

// Reap drops idle instances and abandoned sessions. Called on a timer.
func (r *Registry) Reap() {
	now := time.Now()

	var stale []string
	r.sessMu.Lock()
	for k, s := range r.leases {
		if now.Sub(s.lastSeen) > r.leaseTTL() {
			stale = append(stale, k)
		}
	}
	r.sessMu.Unlock()
	for _, k := range stale {
		r.ReleaseCaller(k)
	}

	r.mu.RLock()
	pools := make([]*pool.Pool, 0, len(r.pools))
	for _, p := range r.pools {
		pools = append(pools, p)
	}
	r.mu.RUnlock()
	for _, p := range pools {
		if n := p.ReapIdle(now); n > 0 {
			r.logf("reaped %d idle %s instance(s)", n, p.Name())
		}
	}
}

// Status snapshots every pool.
func (r *Registry) Status() []pool.Status {
	r.mu.RLock()
	defer r.mu.RUnlock()
	out := make([]pool.Status, 0, len(r.order))
	// Several names can share one pool. Report the pool once, under the names
	// that reach it, so a shared instance does not look like two.
	seen := map[*pool.Pool][]string{}
	var order []*pool.Pool
	for _, name := range r.order {
		p := r.pools[name]
		if _, ok := seen[p]; !ok {
			order = append(order, p)
		}
		seen[p] = append(seen[p], r.views[name].Namespace)
	}
	for _, p := range order {
		st := p.Status()
		names := seen[p]
		st.Namespace = strings.Join(names, ", ")
		out = append(out, st)
	}
	return out
}

// ServerRestart is one pool's part of a restart.
type ServerRestart struct {
	Server string `json:"server"`
	pool.RestartResult
}

// Restart restarts one server, or all servers when name is empty. Unless lazy,
// each replacement is started and waited for; see pool.Restart.
func (r *Registry) Restart(ctx context.Context, name string, lazy bool) ([]ServerRestart, error) {
	var pools []*pool.Pool
	if name == "" {
		r.mu.RLock()
		// Several names can reach one pool; restart it once.
		seen := map[*pool.Pool]bool{}
		for _, n := range r.order {
			if p := r.pools[n]; !seen[p] {
				seen[p] = true
				pools = append(pools, p)
			}
		}
		r.mu.RUnlock()
	} else {
		p, ok := r.Pool(name)
		if !ok {
			return nil, fmt.Errorf("unknown server or namespace %q", name)
		}
		pools = []*pool.Pool{p}
	}
	out := make([]ServerRestart, len(pools))
	var wg sync.WaitGroup
	for i, p := range pools {
		wg.Add(1)
		go func() {
			defer wg.Done()
			out[i] = ServerRestart{Server: p.Name(), RestartResult: p.Restart(ctx, lazy)}
		}()
	}
	wg.Wait()
	return out, nil
}

// VectorIndex returns the underlying persistent vector index if initialized.
func (r *Registry) VectorIndex() *catalog.VectorIndex {
	r.mu.RLock()
	defer r.mu.RUnlock()
	return r.vectorIdx
}

// FeedbackStore returns the underlying feedback and interaction store if initialized.
func (r *Registry) FeedbackStore() *logstore.FeedbackStore {
	r.mu.RLock()
	defer r.mu.RUnlock()
	return r.feedbackStore
}

// Embedder returns the active embedding model engine.
func (r *Registry) Embedder() catalog.Embedder {
	r.mu.RLock()
	defer r.mu.RUnlock()
	if r.embedder == nil {
		return &catalog.SubwordEmbedder{}
	}
	return r.embedder
}

// SetScriptToolRunner installs the daemon's executor for file-backed tool
// views (#1933 slice 2). A registry built without one still lists and guards
// such tools; only a call that reaches one reports that no runner is set.
func (r *Registry) SetScriptToolRunner(fn func(ctx context.Context, tool string, view config.ToolView, values map[string]any, session string) (json.RawMessage, error)) {
	r.mu.Lock()
	r.scriptRun = fn
	r.mu.Unlock()
}

// UseSettings gives the registry the daemon's resolved configuration.
//
// Separate from NewRegistry for the same reason InstallHooks is: a registry
// built for a test should work without one.
func (r *Registry) UseSettings(set *settings.Set) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.set = set
	if set != nil {
		emb, err := buildCascadeEmbedder(context.Background(), set)
		if err != nil {
			// Startup must not fail for a bad model path: keep serving
			// on the fallback tiers and log, while the settings PUT
			// path refuses the same value with rollback (SwapEmbedder).
			log.Printf("mcpx: embeddings: %v; serving without wasm", err)
			emb = catalog.NewCascadeEmbedder(set.String("embeddings.backend"), nil, nil)
		}
		r.embedder = emb
	}
}

// buildCascadeEmbedder constructs the cascade embedder from live settings.
// Unlike the startup path it returns a wasm load/compile error instead of
// swallowing it, so the settings PUT handler can refuse the change.
func buildCascadeEmbedder(ctx context.Context, set *settings.Set) (*catalog.CascadeEmbedder, error) {
	backend := set.String("embeddings.backend")
	var remote *catalog.RemoteEmbedder
	if u := set.String("embeddings.url"); u != "" {
		remote = catalog.NewRemoteEmbedder(u, set.String("embeddings.apiKey"), set.String("embeddings.model"))
	}
	var wasm *catalog.WasmEmbedder
	if p := set.String("embeddings.wasmPath"); p != "" {
		w, err := catalog.NewWasmEmbedder(ctx, p)
		if err != nil {
			return nil, fmt.Errorf("embeddings.wasmPath %q: %w", p, err)
		}
		wasm = w
	}
	return catalog.NewCascadeEmbedder(backend, remote, wasm), nil
}

// SwapEmbedder rebuilds the cascade embedder from the live settings set and
// atomically replaces the active one, flushing the persistent vector cache
// so new-model queries never score against old-model tool vectors (#13616).
// The build and wasm compile happen outside the registry lock; only the
// pointer swap and cache flush hold it. The retired wasm runtime is closed
// after the swap, outside the lock, so in-flight embeds drain first via the
// wasm mutex. A build failure leaves the active embedder and cache untouched.
func (r *Registry) SwapEmbedder(set *settings.Set) error {
	fresh, err := buildCascadeEmbedder(context.Background(), set)
	if err != nil {
		return err
	}
	r.mu.Lock()
	old := r.embedder
	vIdx := r.vectorIdx
	if vIdx != nil {
		if err := vIdx.Flush(); err != nil {
			r.mu.Unlock()
			fresh.CloseWasm(context.Background())
			return err
		}
	}
	r.embedder = fresh
	r.mu.Unlock()
	if old, ok := old.(*catalog.CascadeEmbedder); ok {
		old.CloseWasm(context.Background())
	}
	return nil
}

// embedderSnapshot captures the active embedder, vector index and cache
// generation under one lock, so a search runs its whole pass in one
// embedding space even across a concurrent swap.
func (r *Registry) embedderSnapshot() (catalog.Embedder, *catalog.VectorIndex, uint64) {
	r.mu.RLock()
	defer r.mu.RUnlock()
	emb := r.embedder
	if emb == nil {
		emb = &catalog.SubwordEmbedder{}
	}
	var gen uint64
	if r.vectorIdx != nil {
		gen = r.vectorIdx.Generation()
	}
	return emb, r.vectorIdx, gen
}

func (r *Registry) leaseTTL() time.Duration {
	if r.set == nil {
		return defaults.LeaseTTL
	}
	return r.set.Duration("daemon.leaseTTL")
}

// Close shuts every pool down, giving calls in flight the whole drain window.
func (r *Registry) Close() { r.CloseWithin(pool.ExecDrainTimeout) }

// CloseWithin shuts every pool down. Each pool is drained, not closed: a call
// running on it finishes if it can, up to drain, and is then cut. It returns
// once every pool has drained, so the daemon does not stop under a call that
// is still within its window. The caller is responsible for persisting the
// schema cache first; doing it here would write after the daemon has already
// told its client that it stopped.
func (r *Registry) CloseWithin(drain time.Duration) {
	r.closeWithin(drain, false)
}

// CloseWithinForRestart is CloseWithin for a daemon that is restarting rather
// than stopping for good (#1414). Pools keep upstream HTTP sessions alive and
// their persisted records resumable, so the successor process can resume them
// instead of finding sessions a DELETE already ended.
func (r *Registry) CloseWithinForRestart(drain time.Duration) {
	r.closeWithin(drain, true)
}

func (r *Registry) closeWithin(drain time.Duration, restartIntent bool) {
	r.mu.RLock()
	pools := make([]*pool.Pool, 0, len(r.pools))
	for _, p := range r.pools {
		pools = append(pools, p)
	}
	vIdx := r.vectorIdx
	fb := r.feedbackStore
	r.mu.RUnlock()
	for _, p := range pools {
		if restartIntent {
			p.CloseDrainedWithinForRestart(drain)
		} else {
			p.CloseDrainedWithin(drain)
		}
	}
	for _, p := range pools {
		p.WaitDrained()
	}
	if vIdx != nil {
		_ = vIdx.Close()
	}
	if fb != nil {
		_ = fb.Close()
	}
}
