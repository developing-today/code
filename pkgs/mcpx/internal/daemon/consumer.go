package daemon

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/codegen"
	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/diagnose"
	"github.com/developing-today/code/pkgs/mcpx/internal/elicit"
	"github.com/developing-today/code/pkgs/mcpx/internal/events"
	"github.com/developing-today/code/pkgs/mcpx/internal/execsvc"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
	"github.com/developing-today/code/pkgs/mcpx/internal/model"
	"github.com/developing-today/code/pkgs/mcpx/internal/policy"
	"github.com/developing-today/code/pkgs/mcpx/internal/pool"
	"github.com/developing-today/code/pkgs/mcpx/internal/recipes"
	"github.com/developing-today/code/pkgs/mcpx/internal/runner"
	"github.com/developing-today/code/pkgs/mcpx/internal/scripting"
	"github.com/developing-today/code/pkgs/mcpx/internal/searchpath"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

// ConsumerPolicy is the resolved policy for everything mcpx asks for on its
// own behalf rather than forwarding.
//
// Resolved once, in the daemon, from the same configuration files and
// variables the CLI reads. Whether a destructive call is confirmed is not a
// question with two correct answers depending on which process asked, so the
// answer is computed where the call happens.
type ConsumerPolicy struct {
	Disambiguate        string
	DisambiguateDefault string
	ConfirmDestructive  bool
	WritePolicy         string
	AskTimeout          time.Duration
	DiagnosePreflight   bool
	HistoryPerTool      int
	RecipeMinScore      int
	RecipeMatchMargin   int
	RecipeLimit         int
	PromptSample        string
	PromptCatalogBudget int
	PromptSampleTimeout time.Duration
	PromptMaxTokens     int
	RunTimeout          time.Duration
	ModelProvider       string
	ModelBaseURL        string
	ModelAPIKeyEnv      string
	ModelProviders      string
	ModelProfiles       string
	ModelDefault        string
	PromptModel         string
	RepairModel         string
	ModelBudget         int
	ModelTimeout        time.Duration

	// SamplingAnswerLocally is sampling.answerLocally: answer upstream
	// sampling requests from the configured model layer (#1925 slice 3).
	SamplingAnswerLocally bool

	// ElicitationAnswerLocally is elicitation.answerLocally: answer safe
	// upstream form elicitations from the configured model layer (#1925).
	ElicitationAnswerLocally bool
}

// consumerState is everything the consumer routes need that the daemon did
// not already hold.
type consumerState struct {
	policy  ConsumerPolicy
	history *diagnose.History
	// dirs is the recipe search path, nearest first.
	dirs []string
}

// CatalogHistoryFile is the name of the file that remembers what every tool's
// schema used to look like.
const CatalogHistoryFile = "catalog-history.json"

// initConsumer resolves the policy and opens the schema history.
//
// Failures here are not fatal. A daemon with no policy file still serves
// tools, and a diagnostic that cannot say when a schema changed is still a
// diagnostic that says what changed.
func (s *Server) initConsumer() {
	st := &consumerState{policy: defaultConsumerPolicy()}
	// The daemon's already-resolved settings are the authority: they
	// carry the command-line flags (--policy-write and friends), which
	// a fresh settings.Resolve over the config sources would silently
	// drop, leaving the gate reading file/environment values the
	// operator explicitly overrode. Resolve from sources only when
	// the server was built without a set.
	set := s.set
	if set == nil {
		var sources []string
		if s.cfg != nil {
			sources = s.cfg.Sources
		}
		resolved, err := settings.Resolve(sources)
		if err != nil {
			s.logger.Printf("consumer policy: %v; using defaults", err)
		} else {
			set = resolved
		}
	}
	if set != nil {
		st.policy = consumerPolicyFrom(set)
		st.dirs = recipeDirs(set.String("paths.scripts"))
	}
	if len(st.dirs) == 0 {
		st.dirs = recipeDirs("")
	}
	st.history = diagnose.OpenHistory(
		filepath.Join(s.paths.State, CatalogHistoryFile), st.policy.HistoryPerTool)

	s.consumer = st
	s.reg.consumer = st.policy
	s.reg.history = st.history
	// The cache the registry loaded at startup is an observation like any
	// other, and recording it now is what makes the first refresh after a
	// restart a diff rather than a first sighting.
	s.reg.ObserveCatalog()
}

func defaultConsumerPolicy() ConsumerPolicy {
	return ConsumerPolicy{
		Disambiguate:        defaults.Disambiguate,
		DisambiguateDefault: defaults.DisambiguateDefault,
		ConfirmDestructive:  defaults.ConfirmDestructive,
		WritePolicy:         defaults.WritePolicy,
		AskTimeout:          defaults.AskTimeout,
		DiagnosePreflight:   defaults.DiagnosePreflight,
		HistoryPerTool:      defaults.HistoryPerTool,
		RecipeMinScore:      defaults.RecipeMinScore,
		RecipeMatchMargin:   defaults.RecipeMatchMargin,
		RecipeLimit:         defaults.RecipeLimit,
		PromptSample:        defaults.PromptSample,
		PromptCatalogBudget: defaults.PromptCatalogBudget,
		PromptSampleTimeout: defaults.PromptSampleTimeout,
		PromptMaxTokens:     defaults.PromptMaxTokens,
		RunTimeout:          defaults.RunTimeout,
	}
}

func consumerPolicyFrom(set *settings.Set) ConsumerPolicy {
	p := defaultConsumerPolicy()
	p.Disambiguate = set.String("elicit.disambiguate")
	p.DisambiguateDefault = set.String("elicit.disambiguateDefault")
	p.ConfirmDestructive = set.Bool("elicit.confirmDestructive")
	p.WritePolicy = set.String("policy.write")
	p.AskTimeout = set.Duration("elicit.askTimeout")
	p.DiagnosePreflight = set.Bool("diagnose.preflight")
	p.HistoryPerTool = set.Int("diagnose.history")
	p.RecipeMinScore = set.Int("recipes.minScore")
	p.RecipeMatchMargin = set.Int("recipes.matchMargin")
	p.RecipeLimit = set.Int("recipes.limit")
	p.PromptSample = set.String("prompt.sample")
	p.PromptCatalogBudget = set.Int("prompt.catalogBudget")
	p.PromptSampleTimeout = set.Duration("prompt.sampleTimeout")
	p.PromptMaxTokens = set.Int("prompt.maxTokens")
	p.RunTimeout = set.Duration("prompt.runTimeout")
	p.ModelProvider = set.String("model.provider")
	p.ModelBaseURL = set.String("model.baseURL")
	p.ModelAPIKeyEnv = set.String("model.apiKeyEnv")
	p.ModelProviders = set.String("model.providers")
	p.ModelProfiles = set.String("model.profiles")
	p.ModelDefault = set.String("model.default")
	p.PromptModel = set.String("prompt.model")
	p.RepairModel = set.String("repair.model")
	p.ModelBudget = set.Int("model.budget")
	p.ModelTimeout = set.Duration("model.timeout")
	p.SamplingAnswerLocally = set.Bool("sampling.answerLocally")
	p.ElicitationAnswerLocally = set.Bool("elicitation.answerLocally")
	return p
}

// recipeDirs resolves the script search path from the daemon's own working
// directory, which is the project it was started for.
func recipeDirs(configured string) []string {
	wd, _ := os.Getwd()
	home, _ := os.UserHomeDir()
	builtin, _ := recipes.Dirs(wd, home, os.Getenv("XDG_CONFIG_HOME"))
	list := splitPathList(configured)
	if len(list) == 0 {
		return builtin
	}
	resolved := searchpath.Resolve(list, settings.NullMarker, searchpath.Options{
		Dir: wd, Builtin: builtin,
	})
	var out []string
	for _, e := range resolved.Entries {
		out = append(out, e.Path)
	}
	return out
}

// splitPathList accepts a JSON array as a config file holds it, or a
// separator-joined string as a variable must.
func splitPathList(v string) []string {
	v = strings.TrimSpace(v)
	if v == "" {
		return nil
	}
	if strings.HasPrefix(v, "[") {
		var arr []any
		if json.Unmarshal([]byte(v), &arr) == nil {
			var parts []string
			for _, e := range arr {
				if e == nil {
					parts = append(parts, settings.NullMarker)
					continue
				}
				parts = append(parts, fmt.Sprint(e))
			}
			return parts
		}
	}
	var parts []string
	for _, part := range strings.Split(v, string(os.PathListSeparator)) {
		switch part = strings.TrimSpace(part); part {
		case "":
		case "-", "null":
			parts = append(parts, settings.NullMarker)
		default:
			parts = append(parts, part)
		}
	}
	return parts
}

// ---- the catalog's own history ----

// DiagnoseTools is every visible tool, flattened for the diagnostics.
func (r *Registry) DiagnoseTools() []diagnose.Tool {
	r.mu.RLock()
	defer r.mu.RUnlock()
	var out []diagnose.Tool
	if len(r.testTools) > 0 {
		for _, t := range r.testTools {
			fn := t.Function
			if fn == "" {
				fn = codegen.ToolFuncName(t.Tool)
			}
			out = append(out, diagnose.Tool{
				Namespace: t.Namespace,
				Name:      t.Tool,
				Func:      fn,
				Shape:     diagnose.ShapeOf(t.InputSchema),
			})
		}
		return out
	}
	for _, name := range r.order {
		p := r.pools[name]
		view := r.views[name]
		all, _, at := p.CachedSchemas()
		if view.Virtual() {
			// A virtual namespace's own cache is never stamped;
			// its readiness is its mount sources', as in
			// Namespaces (Codex P2 on PR #8632).
			if !r.virtualCached(view) {
				continue
			}
		} else if at.IsZero() {
			// Nothing has been read from this server yet. Reporting no tools
			// would let the history record every one of them as removed.
			continue
		}
		for _, t := range visibleTools(view, r.viewCatalogue(name, view, all)) {
			out = append(out, diagnose.Tool{
				Namespace: view.Namespace,
				Name:      t.Name,
				Func:      codegen.ToolFuncName(t.Name),
				Shape:     diagnose.ShapeOf(t.InputSchema),
			})
		}
	}
	return out
}

// ObserveCatalog records the current schemas and remembers what changed.
//
// This is the half of the deterministic diagnostic that did not exist.
// codegen could already fingerprint a catalog and diff two of them; nothing
// ever kept one, so the diff was always against nothing and the question
// "when did this change" had no answer.
func (r *Registry) ObserveCatalog() {
	if r.history == nil {
		return
	}
	changes := r.history.Observe(time.Now(), r.DiagnoseTools())
	if err := r.history.Save(); err != nil {
		r.logf("saving catalog history: %v", err)
	}
	for _, ch := range changes {
		r.logf("catalog: %s %s", ch.Tool, ch.What)
		r.publish(events.Event{
			Kind: events.CatalogChanged, Data: mustJSON(ch),
		})
	}
}

// DiagnoseCatalog is the view a diagnostic is computed against.
func (r *Registry) DiagnoseCatalog() diagnose.Catalog {
	cat := diagnose.Catalog{Tools: r.DiagnoseTools()}
	if r.history != nil {
		cat.Changes = r.history.All()
	}
	return cat
}

// ---- elicit to disambiguate ----

// disambiguate asks which live instance a call should use.
//
// It only ever asks when the answer is genuinely open: the server is
// exclusive (so instances are distinct things rather than copies), several
// are live, and the caller's own scope key names none of them. When the
// caller already has an instance, the scope key is the answer and a question
// would be theatre.
//
// The returned scope is the one to lease. Every path returns something: an
// unanswered question falls back to the configured default, because the
// caller is frequently headless and a call that waits forever is worse than
// one that takes the conservative option.
func (r *Registry) disambiguate(ctx context.Context, p *pool.Pool, cc config.CallContext, rs config.ResolvedScope) config.ResolvedScope {
	if r.consumer.Disambiguate != "ask" || r.broker == nil {
		return rs
	}
	st := p.Status()
	if st.Sharing != string(config.SharingExclusive) || len(st.Instances) < 2 {
		return rs
	}
	choices := []elicit.Choice{{
		Value: rs.Key, Title: "new",
		Detail: "start an instance for this caller, which is what happens today",
	}}
	recent := rs
	bestIdle := -1
	for _, in := range st.Instances {
		if in.Key == rs.Key {
			// The caller already has one. That is the answer.
			return rs
		}
		choices = append(choices, elicit.Choice{
			Value: in.Key, Title: in.Key, Detail: describeInstance(in),
		})
		if bestIdle < 0 || in.IdleSec < bestIdle {
			bestIdle, recent = in.IdleSec, resolvedInstanceScope(in)
		}
	}
	sort.SliceStable(choices[1:], func(i, j int) bool {
		return choices[1+i].Title < choices[1+j].Title
	})

	fallback := rs
	if r.consumer.DisambiguateDefault == "recent" {
		fallback = recent
	}
	req := elicit.Disambiguation(elicit.Ask{
		Server:  p.Name(),
		Session: cc.SessionID,
		Message: fmt.Sprintf("%s has %d live instances and this call named none of them. Which should it use?",
			p.Namespace(), len(st.Instances)),
		Choices: choices,
		Default: fallback.Key,
		TTL:     r.consumer.AskTimeout,
	})
	opened, err := r.broker.OpenRequest(req)
	if err != nil {
		r.logf("disambiguate %s: %v", p.Name(), err)
		return fallback
	}
	r.publish(events.Event{Kind: events.ElicitOpened, Server: p.Name(), Data: mustJSON(elicitEventSummary(opened))})

	actx, cancel := context.WithTimeout(ctx, r.consumer.AskTimeout)
	defer cancel()
	ans, aerr := r.broker.Await(actx, opened.ID)
	if aerr != nil {
		r.logf("disambiguate %s: nobody answered, using %s", p.Name(), fallback.Key)
		return fallback
	}
	chosen, answered := elicit.Resolve(ans, elicit.FieldInstance, fallback.Key)
	if !answered {
		return fallback
	}
	// An answer naming something that is not on offer is a mistake, not an
	// instruction: honouring it would start a process keyed on arbitrary
	// text somebody typed.
	for _, c := range choices {
		if c.Value == chosen {
			if chosen == rs.Key {
				return rs
			}
			for _, in := range st.Instances {
				if in.Key == chosen {
					return resolvedInstanceScope(in)
				}
			}
			return config.ResolvedScope{Key: chosen}
		}
	}
	r.logf("disambiguate %s: %q is not one of the choices, using %s", p.Name(), chosen, fallback.Key)
	return fallback
}

// resolvedInstanceScope carries the root chosen with a live instance into
// Acquire. The instance may need a new protocol lane or may exit while the
// disambiguation answer is pending, so the selected root cannot be recovered
// by assuming Acquire will reuse the exact process shown in the choices.
func resolvedInstanceScope(in pool.InstanceStatus) config.ResolvedScope {
	return config.ResolvedScope{Key: in.Key, Root: in.Root}
}

func describeInstance(in pool.InstanceStatus) string {
	who := "idle"
	if in.Holders > 0 {
		who = fmt.Sprintf("held by %d caller(s)", in.Holders)
	}
	return fmt.Sprintf("%s, %d call(s), idle %ds, up %ds, pid %d",
		who, in.Calls, in.IdleSec, in.UptimeSec, in.PID)
}

// ---- confirm a destructive call ----

// ErrNotConfirmed is returned when a destructive call was not approved.
//
// It is a typed refusal, not a tool failure (#6116): failureStatus
// answers it 403 and callErrorBody carries code
// "confirmation_required", so a caller -- above all a headless one,
// which can never answer the question -- can tell "the gate refused
// this call" apart from "the tool ran and failed" (a 502 with an
// upstream error) instead of quoting the gate text as a result.
type ErrNotConfirmed struct {
	Tool   string
	Reason string
	// Code is the structured refusal reason (#1927 item 6), defined
	// once in internal/elicit and surfaced by callErrorBody, so a
	// caller can branch on why the gate refused -- unanswered,
	// declined, unavailable -- without parsing Reason's prose. Empty
	// only for a refusal constructed outside the gate paths.
	Code elicit.RefusalCode
}

func (e ErrNotConfirmed) Error() string {
	return fmt.Sprintf("%s may be destructive and was not confirmed: %s", e.Tool, e.Reason)
}

// confirmDestructive asks before a call the server says cannot be undone.
//
// Off by default, and deliberately so: it puts a question on the path of
// every destructive call, and a caller with nobody to answer it waits out the
// deadline first. What it buys, when it is on, is the step a human-driven
// client has and a script does not -- the moment between deciding to delete
// fourteen issues and deleting them.
//
// An unanswered question refuses the call. That is the opposite of the
// disambiguation default, and for the opposite reason: there, doing nothing
// is safe; here, doing nothing is the destructive thing.
// declaredReadOnly reports whether the operator declared this tool
// read-only for this server in local configuration (#6116): the
// per-server readOnlyTools list, read from the requested server's
// view for the same reason the write policy override is -- pools are
// shared between aliases, and the declaration belongs to the name
// the caller asked for. The operator's own declaration is trusted
// outright, as the locally declared stdio server's annotations are
// (#2191); a server cannot declare its own tools read-only this way.
func (r *Registry) declaredReadOnly(server, tool string) bool {
	view, ok := r.View(server)
	return ok && view.DeclaresReadOnly(tool)
}

func (r *Registry) confirmDestructive(ctx context.Context, p *pool.Pool, server, tool string, cc config.CallContext) error {
	return r.confirmDestructiveFor(ctx, p, server, tool, cc, nil)
}

// confirmDestructiveFor is confirmDestructive for a call that may name a
// script-backed view (#1933 slice 2). A script view carries the hints its
// declaration states, not an upstream server's annotations, so the floor
// classifies it from those: a script declared read-only clears the call,
// every other script is confirmed when in doubt.
func (r *Registry) confirmDestructiveFor(ctx context.Context, p *pool.Pool, server, tool string, cc config.CallContext, script *config.ToolView) error {
	if r.declaredReadOnly(server, tool) {
		// The operator declared this tool read-only (#6116): a
		// pre-authorized call, not a destructive one, so there is
		// nothing to confirm -- in any session mode, including a
		// headless one with nobody to answer.
		return nil
	}
	if !r.consumer.ConfirmDestructive || r.broker == nil {
		return nil
	}
	if script != nil && !destructiveHint(ScriptAnnotations(*script)) {
		// The operator declared this script read-only locally: the same
		// trusted declaration a stdio server's annotations get (#2191),
		// and the only classification a script has.
		return nil
	}
	var found *mcpclient.Tool
	if script != nil {
		found = &mcpclient.Tool{Name: tool, Annotations: ScriptAnnotations(*script)}
	} else {
		all, at, _ := policySchemas(ctx, p)
		if at.IsZero() {
			// Never read, or invalidated by a list_changed. Deciding from an
			// empty or stale list would let the call through unasked -- which
			// is what happened on every call that arrived while a new daemon
			// was still reading schemas -- so read them now, and refuse if
			// they cannot be read: failing open is the one wrong answer here.
			fresh, _, err := p.RefreshSchemasFor(ctx, r.resolvedFor(p, cc))
			if err != nil {
				return ErrNotConfirmed{Tool: p.Namespace() + "." + tool,
					Reason: "its annotations could not be read: " + err.Error(),
					Code:   elicit.RefusalAnnotationsUnreadable}
			}
			all = fresh
			// This refresh is a genuine catalog observation: discharge
			// any dead-rule re-check a list_changed left pending (#1986).
			r.recheckDeadArgumentRules(p.Name())
		}
		for i := range all {
			if all[i].Name == tool {
				found = &all[i]
				break
			}
		}
	}
	if found == nil || annotationClearsCall(p, found) {
		return nil
	}
	path := p.Namespace() + "." + tool
	req := elicit.Confirmation(elicit.Ask{
		Server:  p.Name(),
		Tool:    tool,
		Session: cc.SessionID,
		Message: fmt.Sprintf("%s.%s may be destructive: no trusted annotation clears this call. Let this call proceed?",
			p.Namespace(), tool),
		Default: "false",
		TTL:     r.consumer.AskTimeout,
	})
	opened, err := r.broker.OpenRequest(req)
	if err != nil {
		return err
	}
	r.publish(events.Event{Kind: events.ElicitOpened, Server: p.Name(), Data: mustJSON(elicitEventSummary(opened))})

	actx, cancel := context.WithTimeout(ctx, r.consumer.AskTimeout)
	defer cancel()
	ans, aerr := r.broker.Await(actx, opened.ID)
	if aerr != nil {
		if errors.Is(aerr, context.DeadlineExceeded) {
			return ErrNotConfirmed{Tool: path,
				Reason: "nobody answered within " + r.consumer.AskTimeout.String(),
				Code:   elicit.RefusalUnanswered}
		}
		// A broker failure is not a refusal: surface it as itself so
		// callers can tell a broken broker from an unanswered question.
		return fmt.Errorf("awaiting confirmation for %s: %w", path, aerr)
	}
	if v, _ := elicit.Resolve(ans, elicit.FieldConfirm, "false"); v != "true" {
		return ErrNotConfirmed{Tool: path, Reason: refusalReason(ans, r.consumer.AskTimeout),
			Code: elicit.RefusalCodeForAnswer(ans)}
	}
	return nil
}

// refusalReason says why a confirmation was not granted. A question the
// broker expired was answered Cancel on the asker's behalf, but nobody
// cancelled it: the question and the wait share one deadline, and when the
// broker's expiry wins that race the refusal must still read as silence,
// not as a person's cancel.
func refusalReason(ans elicit.Answer, timeout time.Duration) string {
	if ans.By == "expiry" {
		return "nobody answered within " + timeout.String()
	}
	return "the answer was " + string(ans.Action)
}

// ErrWriteDenied is returned when the write policy refuses a call.
type ErrWriteDenied struct {
	Tool   string
	Mode   string
	Reason string
}

func (e ErrWriteDenied) Error() string {
	return fmt.Sprintf("%s was refused by the write policy (mode %s): %s; "+
		"change policy.write, or this server's writePolicy, to allow it", e.Tool, e.Mode, e.Reason)
}

// ErrArgumentRuleDenied is returned when an argument rule (#1986)
// refuses a call: the call's arguments broke a JSON Schema constraint
// configured for its tool. Like a hidden tool it is the caller's
// mistake -- the arguments, not the server, are wrong -- so the daemon
// answers 400 (see failureStatus), and the MCP pass-through renders it
// as an isError result carrying this text.
type ErrArgumentRuleDenied struct {
	Tool      string
	Violation *config.ArgumentRuleViolation
}

func (e ErrArgumentRuleDenied) Error() string {
	return fmt.Sprintf("%s was refused by an argument rule: %s; "+
		"change the call's arguments, or the rule in the config it names, to allow it",
		e.Tool, e.Violation)
}

// applyWritePolicy is the write policy gate (#1979, Phase 1): before a
// call, decide from its tool's annotations and the effective mode
// whether it proceeds, asks, or is refused. The ledger and argument-rule
// hooks run first, in the order fixed by #2126.
//
// The effective mode is the server's own writePolicy when it sets one,
// else the daemon's policy.write. An empty effective mode -- a zero
// ConsumerPolicy, as a registry built for a test has -- is treated as
// allow, so an unconfigured daemon behaves exactly as it did before
// the gate existed. A non-empty mode that is none of ask, allow or
// deny is a configuration error and is refused at call time, naming
// the bad value, rather than silently read as some other mode.
//
// The returned asked reports whether this gate already raised the
// confirmation, so the caller does not ask twice: under ask the policy
// has asked, and elicit.confirmDestructive's floor is then satisfied;
// under allow confirmDestructive still runs, which is how the floor
// reaches a destructive call the policy let through.
func (r *Registry) applyWritePolicy(ctx context.Context, p *pool.Pool, server, tool string, cc config.CallContext, args any) (bool, error) {
	return r.applyWritePolicyFor(ctx, p, server, tool, cc, args, nil)
}

// applyWritePolicyFor is applyWritePolicy for a call that may name a
// script-backed view (#1933 slice 2). A script view classifies from the
// hints its own declaration states; every other call reads the upstream's
// annotations exactly as before.
func (r *Registry) applyWritePolicyFor(ctx context.Context, p *pool.Pool, server, tool string, cc config.CallContext, args any, script *config.ToolView) (bool, error) {
	// A record only affects a server with an unknown write. Consult it
	// before argument rules, the write mode, or the destructive floor.
	// A read-only hint is exempt; if it cannot be refreshed, fail closed
	// and keep the operator's clear path visible in the error.
	var ledgerRefusal ErrUnknownOutcome
	ledgerCheck := func() (policy.Decision, bool) {
		if r.writeLedger == nil {
			return policy.Decision{}, false
		}
		record, blocked := r.ledgerLookupFor(server, p)
		if !blocked {
			return policy.Decision{}, false
		}
		if script != nil && policy.Classify(ScriptAnnotations(*script)).ReadOnly {
			// A declared read-only script cannot be the write an
			// earlier uncertain call might have performed.
			return policy.Decision{}, false
		}
		if r.declaredReadOnly(server, tool) {
			// The operator declared this tool read-only in local
			// configuration (#6116). That declaration is trusted
			// outright and needs no upstream schema to rest on --
			// which matters here: a script-only namespace has no
			// upstream schemas at all, so the refresh-and-scan below
			// could never find this tool and would block a read-only
			// inspection call behind an unknown write it cannot be
			// (Codex P2 on PR #8317).
			return policy.Decision{}, false
		}
		tools, at, expired := policySchemas(ctx, p)
		if at.IsZero() || expired {
			fresh, _, err := p.RefreshSchemasFor(ctx, r.resolvedFor(p, cc))
			if err != nil {
				ledgerRefusal = ErrUnknownOutcome{Record: record,
					Reason: "could not verify whether this tool is read-only: " + err.Error()}
				return policy.Decision{Kind: policy.DecideDeny, Reason: ledgerRefusal.Error()}, true
			}
			tools = fresh
		}
		for _, candidate := range tools {
			if candidate.Name == tool && (policy.Classify(candidate.Annotations).ReadOnly ||
				r.declaredReadOnly(server, tool)) {
				return policy.Decision{}, false
			}
		}
		ledgerRefusal = ErrUnknownOutcome{Record: record}
		return policy.Decision{Kind: policy.DecideDeny, Reason: ledgerRefusal.Error()}, true
	}

	var violation *config.ArgumentRuleViolation
	argumentRules := func() (policy.Decision, bool) {
		if view, ok := r.View(server); ok && !view.ArgumentRules.Empty() {
			if v := view.ArgumentRules.Check(tool, args); v != nil {
				violation = v
				return policy.Decision{Kind: policy.DecideDeny, Reason: v.Error()}, true
			}
		}
		return policy.Decision{}, false
	}
	preflight := policy.Evaluator{LedgerCheck: ledgerCheck, ArgumentRules: argumentRules}
	if d := preflight.Evaluate(policy.Input{Mode: policy.ModeAllow}); d.Kind == policy.DecideDeny {
		if ledgerRefusal.Record.Server != "" {
			return false, ledgerRefusal
		}
		return false, ErrArgumentRuleDenied{Tool: p.Namespace() + "." + tool, Violation: violation}
	}

	mode := r.consumer.WritePolicy
	// The requested server's VIEW carries the override, never the
	// pool's creating config: pools are shared between aliases, so
	// p.Config() holds only the configuration that happened to create
	// the pool — an alias configured deny could inherit another
	// alias's allow, and a Reload that changes a view's writePolicy
	// (pools are preserved across reloads; views are rebuilt) would
	// never reach the gate.
	if view, ok := r.View(server); ok && view.WritePolicy != "" {
		mode = view.WritePolicy
	}
	if mode == "" {
		// Unconfigured (zero-value policy in tests): allow, with no
		// schema read, so nothing about the call path changes.
		return false, nil
	}
	parsed, ok := policy.ParseMode(mode)
	if !ok {
		return false, fmt.Errorf("write policy: invalid mode %q for %s.%s; want ask, allow or deny "+
			"(set policy.write, or this server's writePolicy)", mode, p.Namespace(), tool)
	}
	if parsed == policy.ModeAllow && !r.consumer.ConfirmDestructive {
		// The common path made cheaper on purpose: allow with no
		// destructive floor cannot ask or deny anything the evaluator
		// would reach, and classifying would cost a schema read on
		// every call for a decision that is already known.
		return false, nil
	}

	// Classification needs the tool's annotations, fetched the way
	// confirmDestructive fetches them: from the cache, or read now --
	// failing closed if they cannot be read, because deciding from an
	// empty list would let a write through unasked.
	// Freshness matters as much as presence: an expired cache (a
	// modern upstream's ttlMs deadline, or a disk seed past its
	// deadline) can carry annotations the tool no longer has — a
	// cached read-only hint on a now-writable tool would sail past
	// ask and deny alike. Refresh first, failing closed on error:
	// RefreshSchemas returns the error instead of serving the stale
	// catalogue, and deciding from stale annotations is exactly the
	// fail-open this gate exists to prevent.
	// A tool the schemas do not name is treated as unannotated, which
	// the specification's defaults read as a possibly destructive
	// write -- the conservative answer, not an exemption. A script-backed
	// view (#1933 slice 2) carries no upstream schema; its declaration's
	// own hints are what classify it.
	class := policy.Classify(nil)
	if script != nil {
		class = policy.Classify(ScriptAnnotations(*script))
	} else {
		all, at, expired := policySchemas(ctx, p)
		if at.IsZero() || expired {
			fresh, _, err := p.RefreshSchemasFor(ctx, r.resolvedFor(p, cc))
			if err != nil {
				return false, ErrNotConfirmed{Tool: p.Namespace() + "." + tool,
					Reason: "write policy: its annotations could not be read: " + err.Error(),
					Code:   elicit.RefusalAnnotationsUnreadable}
			}
			all = fresh
			// This refresh is a genuine catalog observation: discharge
			// any dead-rule re-check a list_changed left pending (#1986).
			r.recheckDeadArgumentRules(p.Name())
		}
		for i := range all {
			if all[i].Name == tool {
				class = policy.Classify(all[i].Annotations)
				break
			}
		}
	}
	if r.declaredReadOnly(server, tool) {
		// The operator declared this tool read-only in local
		// configuration (#6116). That declaration outranks the
		// server's annotations -- including their absence, which
		// the specification's defaults read as a possibly
		// destructive write and which is what gated manifestly
		// read-only search tools (fff.find_files) in headless
		// sessions, where the gate's question has no answerer.
		class = policy.Classification{ReadOnly: true}
	}

	decision := policy.Evaluator{}.Evaluate(policy.Input{
		Mode:                    parsed,
		Classification:          class,
		ConfirmDestructiveFloor: r.consumer.ConfirmDestructive,
	})
	path := p.Namespace() + "." + tool
	switch decision.Kind {
	case policy.DecideDeny:
		return false, ErrWriteDenied{Tool: path, Mode: string(parsed), Reason: decision.Reason}
	case policy.DecideAsk:
		if r.consumer.ConfirmDestructive && parsed == policy.ModeAllow {
			// This ask is the floor's, and confirmDestructive is the
			// code that has always raised it, with its annotation
			// trust rules (#2191) unchanged. Defer to it rather than
			// asking here in a second, subtly different way.
			return false, nil
		}
		if r.broker == nil {
			return false, ErrNotConfirmed{Tool: path,
				Reason: "write policy is ask but there is no question broker to answer it; " +
					"set policy.write to allow or deny, or run a caller that can answer questions",
				Code: elicit.RefusalUnavailable}
		}
		req := elicit.Confirmation(elicit.Ask{
			Server:  p.Name(),
			Tool:    tool,
			Session: cc.SessionID,
			Message: fmt.Sprintf("%s.%s is a write call and policy.write is ask. Exact call: %s(%s). Let this call proceed?",
				p.Namespace(), tool, path, policy.CanonicalArgs(args)),
			Default: "false",
			TTL:     r.consumer.AskTimeout,
		})
		opened, err := r.broker.OpenRequest(req)
		if err != nil {
			return false, err
		}
		r.publish(events.Event{Kind: events.ElicitOpened, Server: p.Name(), Data: mustJSON(elicitEventSummary(opened))})

		actx, cancel := context.WithTimeout(ctx, r.consumer.AskTimeout)
		defer cancel()
		ans, aerr := r.broker.Await(actx, opened.ID)
		if aerr != nil {
			if errors.Is(aerr, context.DeadlineExceeded) {
				return false, ErrNotConfirmed{Tool: path,
					Reason: "nobody answered within " + r.consumer.AskTimeout.String(),
					Code:   elicit.RefusalUnanswered}
			}
			// A broker failure is not a refusal: surface it as itself
			// so callers can tell a broken broker from an unanswered
			// question.
			return false, fmt.Errorf("awaiting confirmation for %s: %w", path, aerr)
		}
		if v, _ := elicit.Resolve(ans, elicit.FieldConfirm, "false"); v != "true" {
			return false, ErrNotConfirmed{Tool: path, Reason: refusalReason(ans, r.consumer.AskTimeout),
				Code: elicit.RefusalCodeForAnswer(ans)}
		}
		return true, nil
	default:
		return false, nil
	}
}

// annotationClearsCall reports whether a tool's annotations may clear
// its call without asking. Tool annotations are hints, not decisions
// (#2191): the specification forbids basing a security decision on
// annotations from an untrusted server, and mcpx establishes trust in
// exactly one way today -- the server is one the user declared locally,
// a stdio command from their own configuration, whose annotations are
// part of the interface they chose to run. A remote upstream's
// readOnlyHint or destructiveHint:false is worth nothing here: a lying
// or compromised server could suppress every confirmation by claiming
// its tools are harmless, so for a remote server the annotation can
// never be the deciding input and the call is confirmed when in doubt.
func annotationClearsCall(p *pool.Pool, found *mcpclient.Tool) bool {
	if p == nil || found == nil {
		return false
	}
	cfg := p.Config()
	if cfg == nil || !cfg.Stdio() {
		return false
	}
	return !destructiveHint(found.Annotations)
}

// destructiveHint reads the one annotation mcpx acts on, with the
// specification's defaults: destructiveHint is true when absent, and means
// something only when readOnlyHint is not true. An absent hint was read as
// false, so an unannotated tool -- which the schema says may destroy -- ran
// unconfirmed (#207, TOOL-17).
func destructiveHint(raw json.RawMessage) bool {
	var doc struct {
		ReadOnly    *bool `json:"readOnlyHint"`
		Destructive *bool `json:"destructiveHint"`
	}
	if len(raw) > 0 && json.Unmarshal(raw, &doc) != nil {
		// Unreadable annotations say nothing, so the default stands.
		return true
	}
	if doc.ReadOnly != nil && *doc.ReadOnly {
		return false
	}
	return doc.Destructive == nil || *doc.Destructive
}

// ---- recipes ----

// clientFileNames are files in a scripts directory that are machinery rather
// than something anybody would run.
func clientFileNames() map[string]bool {
	return map[string]bool{runner.ClientFileName: true, runner.GlobalsFileName: true}
}

// recipeMetas renders the loaded recipes as codegen search data
// (CODE-36): name, summary, placeholder names. A recipe that opted
// out of tool exposure (@tool false) is not offered in search
// either -- one notion of hidden for both surfaces.
func (s *Server) recipeMetas() []codegen.RecipeMeta {
	all := s.loadRecipes()
	out := make([]codegen.RecipeMeta, 0, len(all))
	for _, r := range all {
		if r.OptOut || r.Name == "" {
			continue
		}
		m := codegen.RecipeMeta{Name: r.Name, Description: r.Summary}
		for _, p := range r.Placeholders {
			m.Params = append(m.Params, p.Name)
			if p.Required {
				m.Required = append(m.Required, p.Name)
			}
		}
		out = append(out, m)
	}
	return out
}

func (s *Server) loadRecipes() []recipes.Recipe {
	if s.consumer == nil {
		return nil
	}
	return recipes.Load(s.consumer.dirs, clientFileNames())
}

func (s *Server) findRecipe(name string) (recipes.Recipe, bool) {
	for _, r := range s.loadRecipes() {
		if r.Name == name {
			return r, true
		}
	}
	return recipes.Recipe{}, false
}

// elicitPlaceholders asks for the values a recipe needs and did not get.
//
// One form for all of them rather than one question each: a person filling in
// four fields is doing one thing, and four questions with four deadlines is
// four chances for the run to die half-configured.
func (s *Server) elicitPlaceholders(ctx context.Context, r recipes.Recipe,
	missing []recipes.Placeholder, session string) (map[string]any, string, error) {

	if s.reg.broker == nil {
		return nil, "", fmt.Errorf("%s needs %s and there is nobody to ask: no question broker",
			r.Name, names(missing))
	}
	req := elicit.FormAsk(elicit.Ask{
		Session: session,
		Message: fmt.Sprintf("%s needs %s", r.Name, names(missing)),
		TTL:     s.consumer.policy.AskTimeout,
	}, recipes.FormSchema(missing))

	opened, err := s.reg.broker.OpenRequest(req)
	if err != nil {
		return nil, "", err
	}
	s.reg.publish(events.Event{Kind: events.ElicitOpened, Data: mustJSON(elicitEventSummary(opened))})

	actx, cancel := context.WithTimeout(ctx, s.consumer.policy.AskTimeout)
	defer cancel()
	ans, aerr := s.reg.broker.Await(actx, opened.ID)
	if aerr != nil || ans.Action != elicit.Accept {
		return nil, opened.ID, fmt.Errorf(
			"%s needs %s, and nobody answered within %s (elicitation %s). "+
				"Supply the values with the request instead",
			r.Name, names(missing), s.consumer.policy.AskTimeout, opened.ID)
	}
	var out map[string]any
	if err := json.Unmarshal(ans.Content, &out); err != nil {
		return nil, opened.ID, fmt.Errorf("the answer to %s was not an object: %w", opened.ID, err)
	}
	return out, opened.ID, nil
}

func names(ps []recipes.Placeholder) string {
	var out []string
	for _, p := range ps {
		out = append(out, p.Name)
	}
	return strings.Join(out, ", ")
}

// ---- running a script from the daemon ----

// ExecResult is what running a script produced.
type ExecResult struct {
	ExitCode int    `json:"exitCode"`
	Stdout   string `json:"stdout,omitempty"`
	Stderr   string `json:"stderr,omitempty"`
	Error    string `json:"error,omitempty"`
}

// execScript runs generated or rendered source against this daemon.
//
// The run goes through the daemon's exec service — the same boundary
// POST /v1/exec crosses (#19608) — instead of calling the runner
// directly, so a recipe the daemon runs on its own behalf gets the
// service's frames, hooks, call registration and delivery rather than
// a private second path. What stays assembled here is what the
// service's wire options cannot express: the all-profiles client
// generated for this caller's session with the daemon's recipe metas,
// the daemon prelude, the bearer token for this daemon's own
// endpoint, and the consumer policy's run timeout. The service is
// handed those as pre-built runner options (its RunWith boundary, the
// one the CLI also crosses), not as an HTTP loopback call.
//
// The session is borrowed, not owned: it belongs to the consumer
// interaction that asked for this recipe, so the service is told not
// to release it when the run ends.
func (s *Server) execScript(ctx context.Context, source, session string) (*ExecResult, error) {
	s.warmIfCold(ctx)
	nss, err := s.reg.CodegenNamespaces(nil, config.Profile{All: true})
	if err != nil {
		return nil, err
	}
	var out, errOut strings.Builder
	timeout := s.policyFor(ctx).RunTimeout
	rctx, cancel := context.WithTimeout(ctx, timeout)
	defer cancel()

	env := map[string]string{
		"MCPX_SESSION":    session,
		"MCPX_SESSION_ID": session,
		"MCPX_ENDPOINT":   s.endpoint,
	}
	if tok := BearerToken(s.set); tok != "" {
		// #1975: recipes run against this daemon; with bearer auth on
		// they need the resolved token, not only an exported env var.
		env["MCPX_TRANSPORT_BEARER_TOKEN"] = tok
	}

	svc := s.ExecService()
	// Config-declared prompt hooks resolve through this request's
	// model layer, as on the other internal entry points (runAsk,
	// script-backed tools); without it a prompt hook on a recipe run
	// would report no provider configured.
	s.modelLayerForExec(ctx, svc, session)
	res, rerr := svc.RunWith(rctx, runner.Options{
		Source:        source,
		Prelude:       prelude(nss),
		ClientSource:  codegen.ModuleWithRecipes(nss, s.endpoint, session, s.recipeMetas()),
		GlobalsSource: codegen.GlobalDeclarations(nss),
		// A Python one-shot lands here with a Python prelude when the
		// source chose it (#1917 Phase 2); the same options the runner
		// itself would derive reach one from daemon callers.
		Clients: map[string]runner.Client{
			codegen.Roc.Name: {
				Module: codegen.RocModule(nss, s.endpoint, session),
			},
			codegen.Python.Name: {
				Module:  codegen.PythonModule(nss, s.endpoint, session),
				Globals: codegen.PythonGlobals(nss),
			},
		},
		Timeout: timeout,
		Stdout:  &out,
		Stderr:  &errOut,
		Env:     env,
	}, execsvc.Options{Session: session, BorrowSession: true}, nil)

	// The result contract is the one this function has always kept:
	// a run failure is folded into ExecResult.Error with a nil Go
	// error (only a failure to assemble the run at all, above, is a
	// Go error). The service's result is authoritative for the exit
	// code and the error text — its conventions come with the
	// boundary: a run that never started reports exit code 1, and a
	// bare non-zero exit gains the service's explanation where the
	// direct runner call left Error empty. Stdout and Stderr are the
	// caller's own writers, which the service chains rather than
	// replaces, so they carry exactly what the script wrote; the
	// service's structured log records are demultiplexed out of
	// Stderr instead of arriving as raw protocol lines.
	result := &ExecResult{Stdout: out.String(), Stderr: errOut.String()}
	if res != nil {
		result.ExitCode = res.ExitCode
		result.Error = res.Error
	}
	if rerr != nil && result.Error == "" {
		result.Error = rerr.Error()
	}
	return result, nil
}

// prelude gives a generated snippet the same surface a file script has:
// every namespace as a bare identifier, globals installed.
func prelude(nss []codegen.Namespace) string {
	var names []string
	for _, ns := range nss {
		names = append(names, ns.Name)
	}
	sort.Strings(names)
	var b strings.Builder
	b.WriteString("// --- mcpx prelude (generated) ---\n")
	fmt.Fprintf(&b, "import tools, { call, readResource, log, emit, ToolError, installGlobals } from %q;\n",
		"./"+runner.ClientFileName)
	b.WriteString("installGlobals();\n")
	if len(names) > 0 {
		fmt.Fprintf(&b, "const { %s } = tools;\n", strings.Join(names, ", "))
		b.WriteString("void [" + strings.Join(names, ", ") + "];\n")
	}
	b.WriteString("void [tools, call, readResource, log, emit, ToolError];\n")
	b.WriteString("// --- end prelude ---\n\n")
	return b.String()
}

// ---- generation ----

// generate asks a model provider to write a script.
//
// mcpx has no model, so generation goes to a provider: the daemon's own
// repair.* configuration, or the provider/model the caller supplied on
// this intent request. It no longer falls back to an MCP sampling
// request: sampling is deprecated in MCP 2026-07-28, and the primary
// consumer cannot answer it (#1961). With no provider, generate returns
// errNoModel and the intent route answers with its no-model resolution.
//
// What the provider is given is the part that needs care. The reason mcpx
// is worth having is that tool schemas stay out of a model's context, so
// a generation request sends the slice of the catalog the existing
// search ranked for this request, inside a budget, and nothing else.

func (s *Server) providerConfig() scripting.ProviderConfig {
	if s.set == nil {
		return scripting.ProviderConfig{}
	}
	getString := func(key string) string {
		if v, ok := s.set.Value(key); ok {
			return v.Raw
		}
		return ""
	}
	return scripting.ProviderConfig{
		Type:    getString("repair.provider"),
		BaseURL: getString("repair.url"),
		APIKey:  getString("repair.apiKey"),
		Model:   getString("repair.model"),
		Command: getString("repair.command"),
	}
}

func (s *Server) resolveProvider() scripting.Provider {
	return scripting.ResolveProvider(s.providerConfig(), nil)
}

// callerProviderConfig layers a caller-supplied provider and model (the
// intent request's provider/model fields, from `mcpx prompt --provider
// --model` or the /v1 caller) over the daemon's own configuration. An
// empty caller value leaves the daemon's setting in place.
func callerProviderConfig(base scripting.ProviderConfig, provider, model string) scripting.ProviderConfig {
	if provider != "" {
		base.Type = provider
	}
	if model != "" {
		base.Model = model
	}
	return base
}

// resolveProviderFor resolves the provider for one intent request: the
// caller's provider/model when supplied, the daemon's repair.* provider
// otherwise.
func (s *Server) resolveProviderFor(provider, model string) scripting.Provider {
	return scripting.ResolveProvider(
		callerProviderConfig(s.providerConfig(), provider, model), nil)
}

// model is the caller's EXPLICIT model only; the daemon's own defaults
// are applied per-path below (model.default for the model layer,
// repair.model for the legacy provider's label), never by the caller
// pre-filling one path's default into the other (Codex review, PR #2592).
// session is the intent session, propagated to sampling questions so an
// answerer polling /v1/elicit?session=<session> can see them.
// explicitProvider is the provider the caller named on THIS request
// (empty for none): the caller-over-daemon contract Client.Intent
// documents -- an explicit choice is the generation provider, and the
// daemon's model layer applies only when no override was supplied.
// Letting the layer take precedence sent a request's Claude model id
// to the configured OpenAI endpoint (Codex review, PR #2592).
func (s *Server) generate(ctx context.Context, prompt string, prov scripting.Provider, model string, session string, explicitProvider string) (string, string, error) {
	nss, err := s.reg.CodegenNamespaces(nil, config.Profile{All: true})
	if err != nil {
		return "", "", err
	}
	slice := codegen.Catalog(nss, codegen.CatalogOptions{
		Budget: s.policyFor(ctx).PromptCatalogBudget,
		Bias:   recipes.Terms(prompt),
	})
	system := "You write short TypeScript programs for mcpx. " +
		"Every tool below is already bound as an async function on the named " +
		"namespace; call it directly, import nothing, and end by logging or " +
		"returning the result. Answer with the program only, no prose and no " +
		"code fences.\n\n" + slice

	// The model layer (#1925) is the path when one is configured: the
	// caller resolved model.* through the settings registry, and a
	// provider error here is errNoModel like any other, so the intent
	// route falls back to its deterministic answer -- the ranked recipes
	// plus the note that no model answered -- which is the scope guard's
	// required shape. With model.provider at its default (none) this
	// whole branch is skipped and generation behaves as it always has.
	mp, merr := s.modelLayerWanted(ctx, session, explicitProvider == "")
	if merr != nil {
		// Finding (Codex, PR #2592): a model layer that was configured
		// but cannot resolve (model.provider=plugin, sampling with no
		// path) must NOT fall through to the legacy repair provider --
		// that would silently spend a different provider (an auto-
		// discovered CLI, an env key) the user did not select, possibly
		// against prompt.sample=never. Resolution failure is the
		// deterministic no-model outcome, exactly like a provider error.
		if s.logger != nil {
			s.logger.Printf("model layer: %v; generation falls back to the deterministic answer", merr)
		}
		return "", "", errNoModel
	}
	if mp != nil {
		return s.generateViaModel(ctx, mp, system, prompt, model)
	}

	if prov == nil {
		return "", "", errNoModel
	}
	text, perr := prov.Complete(ctx, scripting.CompletionRequest{
		SystemPrompt: system,
		UserPrompt:   prompt,
		MaxTokens:    s.policyFor(ctx).PromptMaxTokens,
		Temperature:  0.2,
	})
	if perr != nil || strings.TrimSpace(text) == "" {
		return "", "", errNoModel
	}
	used := "provider:" + prov.Name()
	if model == "" {
		// The legacy path's own default: the daemon's repair.model.
		// (The model layer never sees this value; see generateViaModel.)
		model = s.providerConfig().Model
	}
	if model != "" {
		used += "/" + model
	}
	return stripFences(text), used, nil
}

// errNoModel means no provider answered: mcpx has no model of its own,
// and generation no longer falls back to an MCP sampling request
// (sampling is deprecated in MCP 2026-07-28; #1961).
var errNoModel = fmt.Errorf("no model provider answered")

// providerPaymentRequired reports whether a generation error is a
// provider's HTTP 402. generateViaModel keeps the typed error rather than
// collapsing it to errNoModel, and the intent route calls this to answer
// with the payment refusal instead of the generic no-answer message
// (#13610). It lives here because routes_consumer's local `model` variable
// shadows the package name.
func providerPaymentRequired(err error) bool {
	var paymentRequired *model.PaymentRequiredError
	return errors.As(err, &paymentRequired)
}

// modelLayer resolves the #1925 provider layer for this request from the
// request's own policy. (nil, nil) means no layer applies -- model.provider
// none or unset, or auto with nothing configured -- and the caller keeps
// the behaviour it had before the layer existed. A non-nil error means a
// provider WAS configured but cannot be built (plugin, sampling with no
// path): the caller must surface that as no-model, never silently invoke
// a different provider in its place (Codex review, PR #2592).
// modelLayerWanted is modelLayer behind the caller's explicit-provider
// choice: an intent request that named its own provider does not consult
// the daemon's model layer at all.
func (s *Server) modelLayerWanted(ctx context.Context, session string, wanted bool) (model.Provider, error) {
	if !wanted {
		return nil, nil
	}
	return s.modelLayer(ctx, session)
}

func (s *Server) modelLayer(ctx context.Context, session string) (model.Provider, error) {
	pol := s.policyFor(ctx)
	if !modelLayerConfigured(pol) {
		return nil, nil
	}
	return model.Resolve(model.Config{
		Provider:             pol.ModelProvider,
		BaseURL:              pol.ModelBaseURL,
		APIKeyEnv:            pol.ModelAPIKeyEnv,
		ProviderSettingsJSON: pol.ModelProviders,
		ProfilesJSON:         pol.ModelProfiles,
		DefaultModel:         pol.ModelDefault,
		Timeout:              pol.ModelTimeout,
		Sampler:              s.brokerSampler(session),
		PluginSampler:        s.pluginSampler(session),
	})
}

// promptModel is the model an intent generation asks for when the request
// names none: prompt.model, the per-operation override (#1925), then
// model.default.
func (pol ConsumerPolicy) promptModel() string {
	if m := strings.TrimSpace(pol.PromptModel); m != "" {
		return m
	}
	return pol.ModelDefault
}

// repairModel is the per-operation model selection for script repair.
// The explicit repair override wins; otherwise repair stays on the model
// that wrote the script, and the prompt/default selection is the final
// fallback when that generation did not name one.
func (pol ConsumerPolicy) repairModel(generatedModel string) string {
	if m := strings.TrimSpace(pol.RepairModel); m != "" {
		return m
	}
	if m := strings.TrimSpace(generatedModel); m != "" {
		return m
	}
	return pol.promptModel()
}

func modelLayerConfigured(pol ConsumerPolicy) bool {
	if pol.ModelProvider != "" && pol.ModelProvider != "none" {
		return true
	}
	if strings.TrimSpace(pol.ModelDefault) != "" || strings.TrimSpace(pol.PromptModel) != "" {
		return true
	}
	for _, raw := range []string{pol.ModelProviders, pol.ModelProfiles} {
		raw = strings.TrimSpace(raw)
		if raw != "" && raw != "{}" && raw != "null" {
			return true
		}
	}
	return false
}

// generateViaModel is generate's model-layer path: the same system prompt
// and catalog slice, one Generate call, the layer's bounds applied --
// model.budget caps the tokens asked for, prompt.model then model.default
// supply the model id when the caller named none.
func (s *Server) generateViaModel(ctx context.Context, prov model.Provider, system, prompt, modelID string) (string, string, error) {
	pol := s.policyFor(ctx)
	if modelID == "" {
		modelID = pol.promptModel()
	}
	maxTokens := modelMaxTokens(pol.PromptMaxTokens, pol.ModelBudget)
	resp, err := prov.Generate(ctx, model.Request{
		Model:     modelID,
		Messages:  []model.Message{{Role: "system", Content: system}, {Role: "user", Content: prompt}},
		MaxTokens: maxTokens,
	})
	if err != nil || strings.TrimSpace(resp.Text) == "" {
		// A provider's HTTP 402 is not "no provider answered": the
		// provider was reached and refused for payment. Keep the typed
		// error so the intent route can say that instead of the generic
		// no-answer message (#13610).
		var paymentRequired *model.PaymentRequiredError
		if errors.As(err, &paymentRequired) {
			return "", "", paymentRequired
		}
		return "", "", errNoModel
	}
	providerName := resp.Provider
	if providerName == "" {
		providerName = prov.Name()
	}
	used := "provider:" + providerName
	answered := resp.Model
	if answered == "" {
		answered = model.ModelID(modelID)
	}
	if answered != "" {
		used += "/" + answered
	}
	return stripFences(resp.Text), used, nil
}

// modelMaxTokens applies the model layer's token bounds to one call:
// the per-call ask (prompt.maxTokens), capped by model.budget when one
// is configured. A nonpositive per-call value is UNSET, never a value:
// the OpenAI backend omits a nonpositive limit, which would leave the
// endpoint's own limit in force and silently bypass a configured
// budget ceiling (Codex review, PR #2592).
func modelMaxTokens(perCall, budget int) int {
	max := perCall
	if max < 0 {
		max = 0
	}
	if budget > 0 && (max == 0 || budget < max) {
		max = budget
	}
	return max
}

// modelRepairProvider adapts the resolved model-layer backend to the
// scripting.Provider shape Repair speaks. A repair.model profile/id can
// select a repair-specific model; otherwise repair stays on the model
// that generated the script. Both use the same backend and model-layer
// budget, never an independently resolved legacy provider.
type modelRepairProvider struct {
	s       *Server
	mp      model.Provider
	modelID string
}

func (p modelRepairProvider) Name() string { return p.mp.Name() }

func (p modelRepairProvider) Complete(ctx context.Context, req scripting.CompletionRequest) (string, error) {
	pol := p.s.policyFor(ctx)
	modelID := pol.repairModel(p.modelID)
	resp, err := p.mp.Generate(ctx, model.Request{
		Model: modelID,
		Messages: []model.Message{
			{Role: "system", Content: req.SystemPrompt},
			{Role: "user", Content: req.UserPrompt},
		},
		MaxTokens: modelMaxTokens(req.MaxTokens, pol.ModelBudget),
	})
	if err != nil {
		return "", err
	}
	return resp.Text, nil
}

// brokerSampler is the sampling backend's path into the elicitation
// broker: a generation request becomes a sampling question for whatever
// drives mcpx, in the CreateMessage shape answerers already know
// (elicit.SampleAsk). Nobody answering within the deadline is an
// unavailable provider, not a hang: the broker's expiry answer lands as
// an error here and the caller falls back deterministically.
func (s *Server) brokerSampler(session string) model.SampleFunc {
	return s.brokerSamplerFor(session, "sampling")
}

// pluginSampler is the plugin backend's binding over the same broker
// (#1925): identical plumbing, but the question and the answer carry
// the plugin provider's name, so a plugin answerer can tell its
// questions from sampling's and callers see which backend answered.
func (s *Server) pluginSampler(session string) model.SampleFunc {
	return s.brokerSamplerFor(session, "plugin")
}

func (s *Server) brokerSamplerFor(session string, provider string) model.SampleFunc {
	if s.reg == nil || s.reg.broker == nil {
		return nil
	}
	broker := s.reg.broker
	return func(ctx context.Context, req model.Request) (model.Response, error) {
		params, err := samplingParams(req)
		if err != nil {
			return model.Response{}, err
		}
		// model.timeout bounds the question; with it unset (0) the
		// question falls back to prompt.sampleTimeout, the setting that
		// names how long a generation waits on a sampling answerer.
		pol := s.policyFor(ctx)
		ttl := pol.ModelTimeout
		if ttl <= 0 {
			ttl = pol.PromptSampleTimeout
		}
		if ttl <= 0 {
			ttl = defaults.PromptSampleTimeout
		}
		// Session is the intent session, so Broker.Pending's exact
		// session filter can show this question to the answerer polling
		// /v1/elicit?session=<session> for it (Codex, PR #2592).
		question, err := broker.OpenRequest(elicit.SampleAsk(elicit.Ask{
			Server:  "mcpx",
			Session: session,
			Message: "mcpx asks for a model completion (model.provider=" + provider + ")",
			TTL:     ttl,
		}, params))
		if err != nil {
			return model.Response{}, err
		}
		// When this request runs inside an interruptible ask call (a
		// prompt hook during /v1/ask kind: exec), record the question
		// on that call too: the host driving the call answers through
		// its ask poll, which only exposes questions the call carries,
		// so unattached the hook waited out its timeout unanswered
		// (Codex review, PR #9021). Outside an ask call this is a
		// no-op; the broker's own answerers remain the route, as before.
		s.reg.attachSample(ctx, question, params)
		// Publish the lifecycle before waiting, as the upstream
		// sampling path does (hooks.go): a sample.opened hook is how
		// an event-driven answerer learns there is a question to
		// answer, so without this event model.provider=sampling
		// requests time out unanswered even when a hook answerer is
		// configured (Codex review, PR #2592).
		s.reg.publish(events.Event{Kind: events.SampleOpened, Server: question.Server,
			Data: mustJSON(elicitEventSummary(question))})
		// model.timeout must bound the WAIT, not only the question's
		// initial TTL: an answerer reading the question via
		// /v1/elicit/{id} renews its expiry (Broker.Get touches), so a
		// TTL alone can be extended toward elicit.maxAge by repeated
		// reads. Await honours ctx, so the deadline goes on the ctx
		// (Codex review, PR #2592).
		awaitCtx, cancel := context.WithTimeout(ctx, ttl)
		defer cancel()
		ans, err := broker.Await(awaitCtx, question.ID)
		if err != nil {
			return model.Response{}, err
		}
		s.reg.publish(events.Event{Kind: events.SampleAnswered, Server: question.Server,
			Data: mustJSON(elicitAnsweredSummary(question, ans))})
		if ans.Action != elicit.Accept {
			return model.Response{}, fmt.Errorf("model: %s %s: %w", provider, ans.Action, model.ErrUnavailable)
		}
		text, answered := parseSampleResult(ans.Content)
		if strings.TrimSpace(text) == "" {
			return model.Response{}, fmt.Errorf("model: %s answered with no text: %w", provider, model.ErrUnavailable)
		}
		return model.Response{Text: text, Model: answered, Provider: provider}, nil
	}
}

// samplingParams renders a model.Request as an MCP sampling
// CreateMessageRequest, the shape the broker's answerers speak.
func samplingParams(req model.Request) (json.RawMessage, error) {
	var messages []map[string]any
	var system string
	for _, m := range req.Messages {
		if m.Role == "system" {
			system = m.Content
			continue
		}
		role := m.Role
		if role == "" {
			role = "user"
		}
		messages = append(messages, map[string]any{
			"role":    role,
			"content": map[string]any{"type": "text", "text": m.Content},
		})
	}
	doc := map[string]any{"messages": messages}
	if system != "" {
		doc["systemPrompt"] = system
	}
	if req.MaxTokens > 0 {
		doc["maxTokens"] = req.MaxTokens
	}
	if len(req.Stop) > 0 {
		doc["stopSequences"] = req.Stop
	}
	if id := model.ModelID(req.Model); id != "" {
		doc["modelPreferences"] = map[string]any{
			"hints": []map[string]any{{"name": id}},
		}
	}
	return json.Marshal(doc)
}

// parseSampleResult extracts the text and the answering model from a
// sampling CreateMessageResult. Content arrives as one block (the legacy
// shape) or an array of blocks (2025-11-25); text blocks are concatenated.
func parseSampleResult(raw json.RawMessage) (text, modelName string) {
	var result struct {
		Model   string          `json:"model"`
		Content json.RawMessage `json:"content"`
	}
	if json.Unmarshal(raw, &result) != nil {
		return "", ""
	}
	var blocks []struct {
		Type string `json:"type"`
		Text string `json:"text"`
	}
	if json.Unmarshal(result.Content, &blocks) == nil {
		var parts []string
		for _, b := range blocks {
			if b.Type == "text" {
				parts = append(parts, b.Text)
			}
		}
		return strings.Join(parts, ""), result.Model
	}
	var one struct {
		Type string `json:"type"`
		Text string `json:"text"`
	}
	if json.Unmarshal(result.Content, &one) == nil && one.Type == "text" {
		return one.Text, result.Model
	}
	return "", result.Model
}

// stripFences removes a markdown code fence a model wrapped the answer in.
//
// Asked for "the program only" it usually obliges; when it does not, the
// alternative to this is a script whose first line is three backticks and a
// syntax error nobody can explain.
func stripFences(s string) string {
	t := strings.TrimSpace(s)
	if !strings.HasPrefix(t, "```") {
		return t
	}
	if i := strings.IndexByte(t, '\n'); i >= 0 {
		t = t[i+1:]
	}
	if j := strings.LastIndex(t, "```"); j >= 0 {
		t = t[:j]
	}
	return strings.TrimSpace(t)
}

type policyKey struct{}

// withPolicy carries a request's own consumer policy -- its call-scoped
// settings, resolved from the daemon's and the caller's layers -- down to
// the functions that run and generate for it.
//
// The daemon used to read these once, from its config files, at start: a
// caller's recipes.limit, prompt.runTimeout or prompt.autonomy from the
// environment, a flag or PUT /v1/settings never reached them, while the PUT
// answered "applied".
func withPolicy(ctx context.Context, p ConsumerPolicy) context.Context {
	return context.WithValue(ctx, policyKey{}, p)
}

// policyFor is the policy of the request ctx belongs to, or the daemon's.
func (s *Server) policyFor(ctx context.Context) ConsumerPolicy {
	if p, ok := ctx.Value(policyKey{}).(ConsumerPolicy); ok {
		return p
	}
	return s.consumer.policy
}

// warmIfCold reads the schemas when no server has any yet.
//
// A daemon that has just started reads them in the background. A recipe run,
// a generated script or a diagnosis that arrived first used the empty
// catalog: the client was generated with no namespaces, so the script died
// on "demo.echo is not a function", and a diagnosis compared the source with
// nothing and found nothing wrong. The CLI's own commands wait for the
// schemas; these routes are also reached by the plugin and by MCP, which do
// not. "No server has any" rather than "some server has none", as the CLI's
// ensureAnySchemas does it, so one server that cannot start does not put its
// start timeout on every request.
//
// daemon.warm=false opts out of this too: the setting is the operator's
// explicit choice that servers stay unread until a namespace is genuinely
// used (a call awaits that namespace's own read; an explicit refresh reads
// all). Without the gate the first enumeration request -- `mcpx ls`, which
// is documented as answered from the cache alone -- warmed every server
// anyway, and the setting changed nothing observable (#13481).
func (s *Server) warmIfCold(ctx context.Context) {
	if s.set != nil && !s.set.Bool("daemon.warm") {
		return
	}
	s.reg.mu.RLock()
	cold := len(s.reg.pools) > 0
	for _, p := range s.reg.pools {
		if _, _, at := p.CachedSchemas(); !at.IsZero() {
			cold = false
			break
		}
	}
	s.reg.mu.RUnlock()
	if cold {
		s.reg.Warm(ctx, false)
	}
}
