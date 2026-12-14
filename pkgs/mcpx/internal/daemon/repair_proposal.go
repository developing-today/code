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
	"github.com/developing-today/code/pkgs/mcpx/internal/scripting"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

// proposeFailedCallRepair creates a reviewable script artifact for a direct
// call whose upstream error has a deterministic diagnostic. It does not run
// or retry the script. Callers keep the original failure when any proposal
// step is unavailable.
func (s *Server) proposeFailedCallRepair(ctx context.Context, server, tool string, args any, err error, session, run string) *CallRepairProposal {
	failure := err
	pol := s.policyFor(ctx)
	if !settings.AutonomyAtLeast(pol.RepairAutonomy, "propose") {
		return nil
	}
	diagnostics := callDiagnostics(err)
	if len(diagnostics) == 0 {
		return nil
	}

	provider, ok := s.repairProposalProvider(ctx, pol, session)
	if !ok {
		return nil
	}
	view, found := s.reg.View(server)
	if !found || view == nil || view.Namespace == "" {
		return nil
	}
	namespaces, err := s.reg.CodegenNamespaces(
		[]string{view.Namespace + "." + tool}, config.Profile{All: true},
	)
	if err != nil {
		return nil
	}
	var namespace *codegen.Namespace
	for i := range namespaces {
		if namespaces[i].Name == view.Namespace {
			namespace = &namespaces[i]
			break
		}
	}
	if namespace == nil {
		return nil
	}
	knownTool := false
	for _, candidate := range namespace.Tools {
		if candidate.Name == tool {
			knownTool = true
			break
		}
	}
	if !knownTool {
		return nil
	}

	argJSON, err := marshalCallArgs(args)
	if err != nil {
		return nil
	}
	source := repairCallSource(namespace.Name, tool, argJSON)
	catalog := s.reg.DiagnoseCatalog()
	store, err := s.Artifacts()
	if err != nil {
		return nil
	}
	proposal, err := createCallRepairProposal(ctx, source, diagnostics, catalog, provider, store, failure, run, session)
	if err != nil {
		return nil
	}
	return proposal
}

func repairCallSource(namespace, tool, argJSON string) string {
	return fmt.Sprintf("await %s.%s(%s);\n",
		namespace, codegen.ToolFuncName(tool), argJSON)
}

func createCallRepairProposal(ctx context.Context, source string, diagnostics []diagnose.Diagnostic, catalog diagnose.Catalog, provider scripting.Provider, store *artifacts.Store, failure error, run, session string) (*CallRepairProposal, error) {
	if provider == nil {
		return nil, fmt.Errorf("no repair provider available")
	}
	if store == nil {
		return nil, fmt.Errorf("no artifact store available")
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
	meta, err := store.Put(strings.NewReader(repaired.RepairedSource), artifacts.PutOptions{
		Name: "repair-proposal.ts", Mime: "text/typescript", Run: run, Session: session,
	})
	if err != nil {
		return nil, err
	}
	return &CallRepairProposal{Artifact: meta}, nil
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
