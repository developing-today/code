package daemon

import (
	"context"
	"fmt"
	"strings"

	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/elicit"
	"github.com/developing-today/code/pkgs/mcpx/internal/events"
	"github.com/developing-today/code/pkgs/mcpx/internal/model"
)

// Script-side generate over broker answerers (#1925 slices 2 and 3):
// the tested capability, cancellation and loop contract that
// docs/script-generate.md section 3 requires for explicit sampling and
// plugin selections.
//
// The contract, as implemented by scriptSampler below:
//
//   - Explicit only. An answerer is installed solely when the daemon's
//     model.provider is "sampling" or "plugin" outright
//     (scriptModelProvider). It is never installed for auto, none, or
//     a direct provider, so neither answerer is an automatic fallback.
//   - Caller-scoped. The question carries the calling script's own
//     session (the x-mcpx-session header the generated client sends),
//     so the caller driving that session is the answerer the broker
//     shows the question to, and one request opens exactly one
//     question, awaited exactly once: a completed answer ends the
//     call, nothing samples twice for one generate.
//   - Loop-proof. At most one answer question per (session, run) may
//     be in flight, and a context already inside a script answer
//     refuses to open another: the answer path cannot recursively
//     invoke script-side generate.
//   - Cancellation settles. The wait honours the call context (the
//     run deadline, the call timeout and model.timeout, composed by
//     scriptGenerate) and, when the caller goes away, the open
//     question is answered cancel on the caller's behalf instead of
//     being left live in the broker for a later answerer to pick up.

// scriptGenerateAnswerKey marks a context as already inside a
// script-side sampling or plugin answer, so a nested generate on that
// path refuses instead of opening a second question.
type scriptGenerateAnswerKey struct{}

func inScriptGenerateAnswer(ctx context.Context) bool {
	v, _ := ctx.Value(scriptGenerateAnswerKey{}).(bool)
	return v
}

func markScriptGenerateAnswer(ctx context.Context) context.Context {
	return context.WithValue(ctx, scriptGenerateAnswerKey{}, true)
}

// claimScriptAnswer takes the single in-flight slot for one caller
// (session + run). False means a question is already open for that
// caller.
func (s *Server) claimScriptAnswer(key string) bool {
	s.scriptAnswerMu.Lock()
	defer s.scriptAnswerMu.Unlock()
	if s.scriptAnswerInFlight == nil {
		s.scriptAnswerInFlight = map[string]struct{}{}
	}
	if _, taken := s.scriptAnswerInFlight[key]; taken {
		return false
	}
	s.scriptAnswerInFlight[key] = struct{}{}
	return true
}

func (s *Server) releaseScriptAnswer(key string) {
	s.scriptAnswerMu.Lock()
	defer s.scriptAnswerMu.Unlock()
	delete(s.scriptAnswerInFlight, key)
}

// scriptSampler is the sampling backend for script-side generate: the
// broker plumbing narrowed to the script-call contract above. A nil
// return means the daemon has no broker, and resolution reports
// sampling unavailable with that reason named.
func (s *Server) scriptSampler(session string) model.SampleFunc {
	return s.scriptAnswerer(session, "sampling")
}

// scriptPluginSampler is the plugin backend for script-side generate.
// It uses the same caller-scoped broker contract as sampling but labels
// the question so plugin answerers can distinguish the request.
func (s *Server) scriptPluginSampler(session string) model.SampleFunc {
	return s.scriptAnswerer(session, "plugin")
}

func (s *Server) scriptAnswerer(session, provider string) model.SampleFunc {
	if s.reg == nil || s.reg.broker == nil {
		return nil
	}
	broker := s.reg.broker
	return func(ctx context.Context, req model.Request) (model.Response, error) {
		if inScriptGenerateAnswer(ctx) {
			return model.Response{}, fmt.Errorf(
				"model: %s: a script-side generate answer cannot itself call generate: %w", provider, model.ErrUnavailable)
		}
		key := session + "\x00" + runFrom(ctx)
		if !s.claimScriptAnswer(key) {
			return model.Response{}, fmt.Errorf(
				"model: %s: an answer is already in flight for this caller: %w", provider, model.ErrUnavailable)
		}
		defer s.releaseScriptAnswer(key)
		ctx = markScriptGenerateAnswer(ctx)

		params, err := samplingParams(req)
		if err != nil {
			return model.Response{}, err
		}
		// The question's TTL follows the same chain as the broker
		// sampler: model.timeout, then prompt.sampleTimeout.
		pol := s.policyFor(ctx)
		ttl := pol.ModelTimeout
		if ttl <= 0 {
			ttl = pol.PromptSampleTimeout
		}
		if ttl <= 0 {
			ttl = defaults.PromptSampleTimeout
		}
		question, err := broker.OpenRequest(elicit.SampleAsk(elicit.Ask{
			Server:  "mcpx",
			Session: session,
			Message: "mcpx asks for a model completion (script-side generate, model.provider=" + provider + ")",
			TTL:     ttl,
		}, params))
		if err != nil {
			return model.Response{}, err
		}
		// As on the broker sampler path: attach to an interruptible
		// ask call when there is one, and publish the lifecycle so an
		// event-driven answerer learns there is a question to answer.
		s.reg.attachSample(ctx, question, params)
		s.reg.publish(events.Event{Kind: events.SampleOpened, Server: question.Server,
			Data: mustJSON(elicitEventSummary(question))})
		// The deadline goes on the context, not only the question's
		// TTL: reads of the question renew its expiry, so a TTL alone
		// does not bound the wait (same reasoning as brokerSamplerFor).
		awaitCtx, cancel := context.WithTimeout(ctx, ttl)
		defer cancel()
		ans, err := broker.Await(awaitCtx, question.ID)
		if err != nil {
			if ctx.Err() != nil {
				// The caller went away (run cancelled or the call
				// deadline expired): settle the question as a
				// cancel on the caller's behalf, so no live
				// request is left behind for an answerer to pick
				// up after the generate has already returned.
				// A refusal here means the question already
				// settled (answered or expired); nothing to do.
				_ = broker.Respond(elicit.Answer{
					ID: question.ID, Action: elicit.Cancel, By: "script-generate"})
			}
			return model.Response{}, err
		}
		s.reg.publish(events.Event{Kind: events.SampleAnswered, Server: question.Server,
			Data: mustJSON(elicitAnsweredSummary(question, ans))})
		// The broker TTL and model deadline can expire together. Whichever
		// wins must report the same timeout; sampleTimeout alone retains
		// the unavailable-provider fallback, as on brokerSamplerFor.
		if ans.By == "expiry" && pol.ModelTimeout > 0 {
			return model.Response{}, context.DeadlineExceeded
		}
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
