package daemon

import (
	"context"
	"encoding/json"
	"fmt"
	"strings"

	"github.com/developing-today/code/pkgs/mcpx/internal/artifacts"
	"github.com/developing-today/code/pkgs/mcpx/internal/codegen"
	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/diagnose"
	"github.com/developing-today/code/pkgs/mcpx/internal/elicit"
	"github.com/developing-today/code/pkgs/mcpx/internal/events"
	"github.com/developing-today/code/pkgs/mcpx/internal/scripting"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

const repairConsentField = "allowRepair"

// proposeFailedCallRepair creates a reviewable script artifact for a direct
// call whose upstream error has a deterministic diagnostic. It does not run
// or retry the script. Callers keep the original failure when any proposal
// step is unavailable.
func (s *Server) proposeFailedCallRepair(ctx context.Context, server, tool string, args any, err error, session, run string, consented bool) *CallRepairProposal {
	pol := s.policyFor(ctx)
	askConsent := consented && settings.AutonomyAtLeast(pol.RepairAutonomy, "ask")
	if !settings.AutonomyAtLeast(pol.RepairAutonomy, "propose") && !askConsent {
		return nil
	}
	source, err := s.buildFailedCallRepairSource(ctx, server, tool, args, err, session)
	if err != nil {
		return nil
	}
	return s.storeCallRepairProposal(source, run, session)
}

// buildFailedCallRepairSource uses the configured provider and validator but
// does not persist or execute the result. The run rung can therefore retry a
// safe call without requiring artifacts to be enabled.
func (s *Server) buildFailedCallRepairSource(ctx context.Context, server, tool string, args any, failure error, session string) (string, error) {
	diagnostics := callDiagnostics(failure)
	if len(diagnostics) == 0 {
		return "", fmt.Errorf("repair requires a deterministic call diagnostic")
	}
	pol := s.policyFor(ctx)
	provider, ok := s.repairProposalProvider(ctx, pol, session)
	if !ok {
		return "", fmt.Errorf("no repair provider available")
	}
	view, found := s.reg.View(server)
	if !found || view == nil || view.Namespace == "" {
		return "", fmt.Errorf("repair namespace is unavailable")
	}
	namespaces, err := s.reg.CodegenNamespaces(
		[]string{view.Namespace + "." + tool}, config.Profile{All: true},
	)
	if err != nil {
		return "", err
	}
	var namespace *codegen.Namespace
	for i := range namespaces {
		if namespaces[i].Name == view.Namespace {
			namespace = &namespaces[i]
			break
		}
	}
	if namespace == nil {
		return "", fmt.Errorf("repair tool is unavailable")
	}
	knownTool := false
	for _, candidate := range namespace.Tools {
		if candidate.Name == tool {
			knownTool = true
			break
		}
	}
	if !knownTool {
		return "", fmt.Errorf("repair tool is unavailable")
	}
	argJSON, err := marshalCallArgs(args)
	if err != nil {
		return "", err
	}
	repaired, err := repairCallScript(
		ctx, repairCallSource(namespace.Name, tool, argJSON), diagnostics,
		s.reg.DiagnoseCatalog(), provider, failure,
	)
	if err != nil {
		return "", err
	}
	return repaired.RepairedSource, nil
}

func (s *Server) storeCallRepairProposal(source, run, session string) *CallRepairProposal {
	store, err := s.Artifacts()
	if err != nil {
		return nil
	}
	meta, err := store.Put(strings.NewReader(source), artifacts.PutOptions{
		Name: "repair-proposal.ts", Mime: "text/typescript", Run: run, Session: session,
	})
	if err != nil {
		return nil
	}
	return &CallRepairProposal{Artifact: meta}
}

func repairCallSource(namespace, tool, argJSON string) string {
	return fmt.Sprintf("await %s.%s(%s);\n",
		namespace, codegen.ToolFuncName(tool), argJSON)
}

func createCallRepairProposal(ctx context.Context, source string, diagnostics []diagnose.Diagnostic, catalog diagnose.Catalog, provider scripting.Provider, store *artifacts.Store, failure error, run, session string) (*CallRepairProposal, error) {
	if store == nil {
		return nil, fmt.Errorf("no artifact store available")
	}
	repaired, err := repairCallScript(ctx, source, diagnostics, catalog, provider, failure)
	if err != nil {
		return nil, err
	}
	meta, err := store.Put(strings.NewReader(repaired.RepairedSource), artifacts.PutOptions{
		Name: "repair-proposal.ts", Mime: "text/typescript", Run: run, Session: session,
	})
	if err != nil {
		return nil, err
	}
	return &CallRepairProposal{Artifact: meta}, nil
}

func repairCallScript(ctx context.Context, source string, diagnostics []diagnose.Diagnostic, catalog diagnose.Catalog, provider scripting.Provider, failure error) (*scripting.RepairResult, error) {
	if provider == nil {
		return nil, fmt.Errorf("no repair provider available")
	}
	originalCalls := diagnose.Calls(source)
	if len(originalCalls) != 1 {
		return nil, fmt.Errorf("repair source must contain exactly one tool call")
	}
	repaired, err := scripting.Repair(ctx, source, failure, diagnostics, &catalog, provider)
	if err != nil {
		return nil, err
	}
	if repaired == nil || repaired.Validation.HasFatal() {
		return nil, fmt.Errorf("repair did not produce a valid script")
	}
	candidateCalls := diagnose.Calls(repaired.RepairedSource)
	if len(candidateCalls) != 1 || candidateCalls[0].Namespace != originalCalls[0].Namespace || candidateCalls[0].Func != originalCalls[0].Func {
		return nil, fmt.Errorf("repair changed the original tool identity")
	}
	return repaired, nil
}

// failedCallRepairEligible limits proposals to the direct synchronous call
// surface. Generated calls and background calls keep their established error
// contract; reporting calls return from handleCall before reaching this gate.
func failedCallRepairEligible(req callReq) bool {
	return req.LazyLanguage == "" && req.Task == nil
}

func marshalCallArgs(args any) (string, error) {
	data, err := json.Marshal(args)
	if err != nil {
		return "", err
	}
	return string(data), nil
}

func (s *Server) repairProposalProvider(ctx context.Context, pol ConsumerPolicy, session string) (scripting.Provider, bool) {
	if modelLayerConfigured(pol) {
		provider, err := s.modelLayer(ctx, session)
		if err != nil || provider == nil {
			return nil, false
		}
		return modelRepairProvider{s: s, mp: provider}, true
	}
	provider := s.resolveProvider()
	return provider, provider != nil
}

// askRepairConsent asks before model-backed repair at the ask rung. The
// proposal is not executed or retried here; the person is consenting only to
// sending this failed call and its diagnostic to the configured repair model.
func (s *Server) askRepairConsent(ctx context.Context, server, tool, session string, failure error) bool {
	if s.reg == nil || s.reg.broker == nil || s.reg.consumer.AskTimeout <= 0 || len(callDiagnostics(failure)) == 0 {
		return false
	}
	questionSchema, _ := json.Marshal(map[string]any{
		"type": "object",
		"properties": map[string]any{
			repairConsentField: map[string]any{
				"type": "boolean", "description": "true to allow a repair proposal; this does not execute the repair", "default": false,
			},
		},
		"required": []string{repairConsentField},
	})
	req := elicit.FormAsk(elicit.Ask{
		Server:  server,
		Tool:    tool,
		Session: session,
		Message: fmt.Sprintf("%s.%s failed: %s. Allow mcpx to send the failed call and diagnostic to the configured repair provider to generate a validated proposal? The proposal will not be executed or retried.", server, tool, failure),
		TTL:     s.reg.consumer.AskTimeout,
	}, questionSchema)
	req.Audience = elicit.ToHuman
	req.Reason = "repair consent exposes the failed call and diagnostic to the configured provider"
	opened, err := s.reg.broker.OpenRequest(req)
	if err != nil {
		return false
	}
	s.reg.publish(events.Event{Kind: events.ElicitOpened, Server: server, Data: mustJSON(elicitEventSummary(opened))})

	actx, cancel := context.WithTimeout(ctx, s.reg.consumer.AskTimeout)
	defer cancel()
	answer, err := s.reg.broker.Await(actx, opened.ID)
	if err != nil || answer.Action != elicit.Accept {
		return false
	}
	confirmed, _ := elicit.Resolve(answer, repairConsentField, "false")
	return confirmed == "true"
}

// repairFailureSideEffectFree is intentionally narrower than a conclusive
// transport result: only an InvalidParams refusal, locally detected before
// dispatch or explicitly returned by the upstream, proves the original call
// did not take effect. Timeouts, disconnects and other failures are not safe
// to replay.
func repairFailureSideEffectFree(err error) bool {
	if code, _, ok := clientFault(err); ok {
		return code == diagnose.InvalidParams
	}
	code, _, ok := upstreamFault(err)
	return ok && code == diagnose.InvalidParams
}

// retryCallFromSource extracts only a JSON-literal argument object from the
// validated one-call repair. Running a repaired TypeScript program would allow
// arbitrary code, so automatic retry is limited to the same declared tool
// invocation with a JSON object and no other statements.
func (s *Server) retryCallFromSource(ctx context.Context, server, tool string, cc config.CallContext, source string) (json.RawMessage, map[string]any, bool, error) {
	view, found := s.reg.View(server)
	if !found || view == nil || view.Namespace == "" {
		return nil, nil, false, fmt.Errorf("repair retry namespace is unavailable")
	}
	calls := diagnose.Calls(source)
	if len(calls) != 1 || calls[0].Namespace != view.Namespace || calls[0].Func != codegen.ToolFuncName(tool) {
		return nil, nil, false, fmt.Errorf("repair retry must preserve the original tool identity")
	}
	if strings.TrimSpace(source) != strings.TrimSpace(repairCallSource(view.Namespace, tool, calls[0].Args)) {
		return nil, nil, false, fmt.Errorf("repair retry must contain only the original tool call")
	}
	var repairedArgs map[string]any
	if err := json.Unmarshal([]byte(calls[0].Args), &repairedArgs); err != nil || repairedArgs == nil {
		return nil, nil, false, fmt.Errorf("repair retry arguments must be a JSON object")
	}
	result, err := s.reg.Call(ctx, server, tool, cc, repairedArgs)
	return result, repairedArgs, true, err
}
