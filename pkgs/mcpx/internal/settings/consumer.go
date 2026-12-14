package settings

import (
	"encoding/json"
	"os"
	"strconv"

	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
)

// AutonomyLevels is the one autonomy dial, least to most
// (docs/decisions/0002-autonomy-dial.md). Each permits everything before it.
var AutonomyLevels = []string{"off", "advise", "ask", "propose", "apply", "run"}

// AutonomyAtLeast reports whether level permits want.
func AutonomyAtLeast(level, want string) bool {
	return autonomyRank(level) >= autonomyRank(want)
}

func autonomyRank(v string) int {
	for i, l := range AutonomyLevels {
		if l == v {
			return i
		}
	}
	return -1
}

// consumerSettings are the knobs for the things mcpx asks for itself.
//
// Sampling, elicitation and completion are things a server asks of its
// client, and mcpx is a client to its upstream servers. Everything here is a
// case where mcpx stops forwarding and initiates -- which is exactly the
// behaviour somebody will want to switch off, so each one is a setting rather
// than a decision buried in a handler.
//
// Defaults are taken from the embedded layer rather than written twice.
func consumerSettings() []Setting {
	return []Setting{
		{
			Path: "elicit.disambiguate", Scope: ScopeDaemon, Kind: KindEnum, Default: defaults.Disambiguate,
			Enum: []string{"never", "ask"},
			Name: "Disambiguate instances",
			Short: "ask which instance of a stateful server to use when several " +
				"are live and the script did not choose",
			Long: "With several exclusive instances of one server -- three browsers, " +
				"three indexes -- a script that names none of them gets whichever " +
				"the scope resolves to, which may be a fourth. Set to ask and mcpx " +
				"raises a question listing the live ones, who holds each and what " +
				"it has been doing. Never is the default because a question nobody " +
				"answers costs the whole deadline.",
		},
		{
			Path: "elicit.disambiguateDefault", Scope: ScopeDaemon, Kind: KindEnum, Default: defaults.DisambiguateDefault,
			Enum: []string{"new", "recent"},
			Name: "Disambiguation default",
			Short: "which instance is used when nobody answers in time: the one " +
				"the scope would have chosen, or the most recently used",
			Long: "Every question needs an answer for the case where there is nobody " +
				"to ask. New keeps today's behaviour, which is the conservative " +
				"choice: a caller that wanted a particular browser and did not say " +
				"so gets a fresh one rather than somebody else's.",
		},
		{
			Path: "elicit.confirmDestructive", Scope: ScopeDaemon, Kind: KindBool, Default: boolDefault(defaults.ConfirmDestructive),
			Name:  "Confirm destructive calls",
			Short: "ask before a call to a tool that may be destructive",
			Long: "MCP tool annotations carry destructiveHint, and a human-driven " +
				"client uses it to ask before acting. The specification's " +
				"defaults apply: a tool not annotated readOnlyHint, and not " +
				"annotated destructiveHint false, may be destructive, so an " +
				"unannotated tool is asked about too. Annotations are hints, " +
				"not proof: a remote server's readOnlyHint or destructiveHint " +
				"false never clears a call (#2191) -- only a locally declared " +
				"(stdio) server's annotations are taken at face value. " +
				"A script has no such step. " +
				"Turning this on gives it one. Off by default: it puts a question " +
				"on the path of every destructive call, and a caller that cannot " +
				"answer waits out the deadline before the call proceeds.",
		},
		{
			Path: "policy.write", Scope: ScopeDaemon, Kind: KindEnum, Default: defaults.WritePolicy,
			Enum: []string{"ask", "allow", "deny"},
			Name: "Write policy",
			Short: "what to do before a call that may write: ask for confirmation, " +
				"allow it, or deny it",
			Long: "The write policy gate (#1979) sits on every tool call, between " +
				"resolving an instance and using it. A call is a write when its tool " +
				"is not annotated readOnlyHint true, with the specification's " +
				"defaults, and a per-server writePolicy in that server's mcpx block " +
				"overrides this daemon-wide mode for that server alone. Ask raises " +
				"a confirmation showing the exact tool and its canonical arguments, " +
				"and a caller that cannot answer is refused rather than waited out " +
				"silently; allow lets writes proceed with no confirmation from the " +
				"policy; deny refuses them. elicit.confirmDestructive is a floor, " +
				"not an alternative: a destructive call asks even under allow, and " +
				"the floor never weakens a deny. This is an operator consent gate, " +
				"not the autonomy dial (docs/decisions/0002-autonomy-dial.md): the " +
				"dial bounds what mcpx does on its own, this bounds what a caller " +
				"may do to the outside world through it, and neither clamps the " +
				"other.",
		},
		{
			Path: "elicit.askTimeout", Scope: ScopeDaemon, Kind: KindDuration, Default: defaults.AskTimeout.String(),
			Name:  "Question deadline",
			Short: "how long mcpx waits for an answer to a question it raised itself",
			Long: "Bounded far below the deadline on a question an upstream server " +
				"asked, because this one is on the path of a call that would " +
				"otherwise have already happened.",
		},
		{
			Path: "elicit.ttl", Scope: ScopeDaemon, Kind: KindDuration, Default: defaults.Builtin().Elicit.TTL,
			Name:  "Question time to live",
			Short: "how long a question waits for an answer, renewed by use",
			Long: "The idle deadline on a broker question, under the touch-on-read " +
				"convention (docs/decisions/0006-ttl-touch-on-read.md): an item " +
				"read of a pending question renews its deadline to now plus this " +
				"long, bounded by elicit.maxAge from its creation. A question " +
				"nobody looks at expires this long after it was last touched. " +
				"Listing questions is a collection read and does not renew them.",
		},
		{
			Path: "elicit.maxAge", Scope: ScopeDaemon, Kind: KindDuration, Default: defaults.Builtin().Elicit.MaxAge,
			Name:  "Question maximum age",
			Short: "the absolute ceiling on a question's life, however often it is read",
			Long: "Touch-on-read renewal (elicit.ttl) can never push a question's " +
				"deadline past its creation plus this long. The ceiling is what " +
				"keeps a question somebody keeps glancing at from living forever: " +
				"renewal exists for a human mid-answer, not for immortality.",
		},
		{
			Path: "diagnose.preflight", Scope: ScopeCall, Hot: true, Kind: KindBool, Default: boolDefault(defaults.DiagnosePreflight),
			Commands: []string{"run", "exec", "diagnose"},
			Name:     "Diagnose before running",
			Short:    "check a script's tool calls against the live schemas first",
			Long: "Deterministic and local: it compares what the script calls against " +
				"what the servers currently publish, and explains any difference " +
				"in terms of what changed and when. No model is involved.",
		},
		{
			Path: "diagnose.history", Scope: ScopeDaemon, Kind: KindInt, Default: strconv.Itoa(defaults.HistoryPerTool),
			Plumbing: true,
			Name:     "Schema changes remembered",
			Short:    "how many changes are kept per tool",
		},
		{
			Path: "recipes.minScore", Scope: ScopeCall, Hot: true, Kind: KindInt, Default: strconv.Itoa(defaults.RecipeMinScore),
			Name:  "Recipe match floor",
			Short: "the score below which a request is not considered a match for any recipe",
		},
		{
			Path: "recipes.matchMargin", Scope: ScopeCall, Hot: true, Kind: KindInt, Default: strconv.Itoa(defaults.RecipeMatchMargin),
			Name:  "Recipe match margin",
			Short: "how far ahead the best recipe must be, as a percentage of the next one",
			Long: "150 means half as much again. Below the margin mcpx returns the " +
				"candidates instead of choosing, because running the wrong saved " +
				"script is a side effect rather than a wrong answer.",
		},
		{
			Path: "recipes.limit", Scope: ScopeCall, Hot: true, Kind: KindInt, Default: strconv.Itoa(defaults.RecipeLimit),
			Name: "Recipe candidates", Short: "how many ranked recipes are returned",
		},
		{
			Path: "autonomy.max", Scope: ScopeDaemon, Kind: KindEnum, Default: defaults.AutonomyMax,
			Enum:  AutonomyLevels,
			Name:  "Autonomy ceiling",
			Short: "the most autonomy this daemon exercises, whatever a caller asks for",
			Long: "The ceiling on every <feature>.autonomy setting " +
				"(docs/decisions/0002-autonomy-dial.md): off < advise < ask < " +
				"propose < apply < run. A request above it is lowered to it and " +
				"the answer says so -- requested, used, and this setting -- rather " +
				"than refused. Set to propose and a prompt or a recipe run by name " +
				"returns its script instead of running it, whatever the caller " +
				"sends. Daemon-scoped and not hot: a caller's header cannot raise " +
				"it and the runtime API will not change it without a restart. It " +
				"bounds what mcpx does on its own, not code a caller sends to " +
				"/v1/exec itself.",
		},
		{
			Path: "repair.autonomy", Scope: ScopeCall, Hot: true, Kind: KindEnum, Default: defaults.RepairAutonomy,
			Enum: AutonomyLevels, ClampedBy: "autonomy.max",
			Name:  "Repair autonomy",
			Short: "how far mcpx goes about a failed call: off attaches nothing, advise attaches diagnostics",
			Long: "Bounded by autonomy.max. At advise, a refused tool call carries " +
				"deterministic diagnostics naming the argument and schema. At ask, " +
				"a direct /v1/call asks before sending the failed call and diagnostic " +
				"to the repair provider; consent returns a proposal only. At propose " +
				"or apply, a direct call may return a validated repair artifact. At run, " +
				"mcpx may retry once after a deterministic InvalidParams refusal, and " +
				"only when the repaired output is one same-tool JSON-argument call. " +
				"Timeouts and uncertain outcomes are never replayed. off returns the " +
				"server's error alone.",
		},
		{
			Path: "hooks.autonomy", Scope: ScopeCall, Hot: true, Kind: KindEnum, Default: defaults.HooksAutonomy,
			Enum: AutonomyLevels, ClampedBy: "autonomy.max",
			Name:  "Hook autonomy",
			Short: "whether configured script hooks (before, onSuccess, onError) run",
			Long: "Bounded by autonomy.max. A hook from a configuration file or " +
				"the environment is code the command did not send, so it runs " +
				"only at run; below run it is skipped and mcpx says so on stderr. " +
				"A hook given as a flag on the command itself (--on-success and " +
				"so on) is the caller's own code and is not governed.",
		},
		{
			Path: "prompt.autonomy", Scope: ScopeCall, Hot: true, Kind: KindEnum, Default: defaults.PromptAutonomy,
			Enum: []string{"propose", "run"}, ClampedBy: "autonomy.max",
			Name: "Prompt autonomy", Short: "whether a request returns the script (propose) or runs it (run)",
			Long: "Proposing is the default and the safe direction: generated " +
				"code runs with your credentials, and review before execution " +
				"needs no new trust decision. The two levels are the ones this " +
				"feature has on the one autonomy dial " +
				"(docs/decisions/0002-autonomy-dial.md): off < advise < ask < " +
				"propose < apply < run. Bounded by autonomy.max: a request above " +
				"it is lowered and the answer says so.",
		},
		{
			Path: "prompt.sample", Scope: ScopeDaemon, Kind: KindEnum, Default: defaults.PromptSample,
			Enum: []string{"never", "ask"},
			Name: "Generate by sampling",
			Short: "whether a request with no matching recipe may ask the caller's " +
				"model to write one",
			Long: "mcpx has no model. Set to ask, it raises a sampling request " +
				"through the broker, which whatever drives mcpx may answer. Never " +
				"is the default for the reason the feature was sequenced last: " +
				"most callers cannot answer sampling, and one that cannot pays " +
				"the whole deadline to find out. Turn it on where the harness " +
				"answers -- the opencode plugin, an agent watching `mcpx elicit`, " +
				"an MCP client that declared the capability.",
		},
		{
			Path: "prompt.catalogBudget", Scope: ScopeCall, Hot: true, Kind: KindInt, Default: strconv.Itoa(defaults.PromptCatalogBudget),
			Name:  "Prompt catalog budget",
			Short: "approximate token ceiling for the slice of catalog sent with a sampling request",
			Long: "The point of mcpx is that tool schemas stay out of a model's " +
				"context. A generation request has to send some, so it sends the " +
				"slice the existing search ranked for this request and no more.",
		},
		{
			Path: "prompt.sampleTimeout", Scope: ScopeDaemon, Kind: KindDuration, Default: defaults.PromptSampleTimeout.String(),
			Name:  "Sampling deadline",
			Short: "how long a generation request waits for a model",
			Long: "When it expires, mcpx concludes there is no sampling answerer and " +
				"returns the ranked recipes instead.",
		},
		{
			Path: "prompt.maxTokens", Scope: ScopeCall, Hot: true, Kind: KindInt, Default: strconv.Itoa(defaults.PromptMaxTokens),
			Plumbing: true,
			Name:     "Sampling token ceiling", Short: "maxTokens on the sampling request",
		},
		{
			Path: "prompt.model", Scope: ScopeDaemon, Kind: KindString, Default: "",
			Name:  "Prompt model",
			Short: "the model or profile intent generation and prompt hooks use when the request names none",
			Long: "The per-operation model override for prompts (#1925): a " +
				"provider/model id or a model.profiles name. An intent " +
				"request or prompt hook that names its own model keeps it; " +
				"one that names none uses prompt.model, then model.default. " +
				"Empty means model.default alone. Script-side generate and " +
				"sampling.answerLocally are not prompts and keep model.default.",
		},
		{
			Path: "repair.model", Scope: ScopeDaemon, Kind: KindString, Default: "",
			Name:  "Repair model",
			Short: "the model or profile used when a generated script needs repair",
			Long: "The per-operation model override for script repair (#1925). " +
				"When the model layer is active, this model or profile " +
				"overrides the generation model for repair only. Empty reuses the " +
				"model selected for generation, then prompt.model/model.default. " +
				"It does not select a provider or cause generation by itself; " +
				"configure model.provider and the corresponding provider settings. " +
				"On the legacy provider path it remains a provider-native model id.",
		},
		{
			Path: "prompt.runTimeout", Scope: ScopeCall, Hot: true, Kind: KindDuration, Default: defaults.RunTimeout.String(),
			Name: "Recipe run timeout", Short: "how long a recipe or generated script may run",
		},
	}
}

func boolDefault(b bool) string { return strconv.FormatBool(b) }

// Resolve builds a settings set outside the CLI.
//
// The daemon needs the same answers the command line does -- whether to ask
// before a destructive call is not a question with two correct answers
// depending on which process is asking -- but it has no App and never sees a
// flag. So it folds the same two layers everything else starts from: the
// configuration files that produced it, farthest first, and the environment.
//
// A file that will not parse is skipped rather than fatal. The daemon is
// already running by the time this is called, and refusing to answer because
// a policy file is malformed would take out the tool calls too.
func Resolve(filesNearestFirst []string) (*Set, error) {
	sch, err := New(Registry())
	if err != nil {
		return nil, err
	}
	set := NewSet(sch)
	for i := len(filesNearestFirst) - 1; i >= 0; i-- {
		path := filesNearestFirst[i]
		b, rerr := os.ReadFile(path)
		if rerr != nil {
			continue
		}
		var doc map[string]any
		if json.Unmarshal(b, &doc) != nil {
			continue
		}
		rank := len(filesNearestFirst) - 1 - i
		if aerr := sch.ApplyFile(set, doc, path, rank); aerr != nil {
			return nil, aerr
		}
	}
	if eerr := sch.ApplyEnv(set, Environ()); eerr != nil {
		return nil, eerr
	}
	return set, nil
}
