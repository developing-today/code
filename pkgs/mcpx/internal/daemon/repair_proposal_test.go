package daemon

import (
	"context"
	"errors"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/artifacts"
	"github.com/developing-today/code/pkgs/mcpx/internal/diagnose"
	"github.com/developing-today/code/pkgs/mcpx/internal/scripting"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

func TestRepairProposalGateUsesEffectiveAutonomyCeiling(t *testing.T) {
	schema, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatal(err)
	}
	set := settings.NewSet(schema).WithOverrides(map[string]string{
		"autonomy.max":    "ask",
		"repair.autonomy": "run",
	}, "test call settings")
	policy := consumerPolicyFrom(set)
	if policy.RepairAutonomy != "ask" {
		t.Fatalf("oracle: request run should be lowered by autonomy.max=ask, got %q", policy.RepairAutonomy)
	}
	if settings.AutonomyAtLeast(policy.RepairAutonomy, "propose") {
		t.Fatal("clamped ask must not reach the repair proposal rung without consent")
	}
	if settings.AutonomyAtLeast(policy.RepairAutonomy, "run") {
		t.Fatal("clamped ask must not reach the automatic retry rung")
	}
}

func TestCallRepairProposalIsValidatedAndStoredForReview(t *testing.T) {
	store, err := artifacts.Open(artifacts.Options{Dir: t.TempDir(), TTL: time.Hour})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = store.Close() })

	const repaired = "await demo.create_issue({title: \"fixed\"});\n"
	providerCalls := 0
	provider := scripting.NewCallbackProvider("test", func(_ context.Context, req scripting.CompletionRequest) (string, error) {
		providerCalls++
		if !strings.Contains(req.UserPrompt, "Invalid params") {
			t.Errorf("repair prompt omitted upstream failure: %s", req.UserPrompt)
		}
		return repaired, nil
	})
	catalog := diagnose.Catalog{Tools: []diagnose.Tool{{
		Namespace: "demo", Name: "create_issue", Func: "create_issue",
		Shape: diagnose.Shape{Props: map[string]string{"title": "string"}, Required: []string{"title"}},
	}}}
	diagnostics := []diagnose.Diagnostic{{
		Kind: diagnose.KindInvalidParams, Tool: "demo.create_issue", Message: "Invalid params", Fatal: true,
	}}
	failure := errors.New("mcp error -32602: Invalid params")
	proposal, err := createCallRepairProposal(
		context.Background(), repairCallSource("demo", "create_issue", `{"title":""}`),
		diagnostics, catalog, provider, store, failure, "run-1", "session-1",
	)
	if err != nil {
		t.Fatalf("proposal: %v", err)
	}
	if providerCalls != 1 {
		t.Fatalf("oracle: one model completion creates one proposal, got %d", providerCalls)
	}
	body, meta, err := store.Bytes(proposal.Artifact.ID)
	if err != nil {
		t.Fatalf("proposal artifact is not retrievable: %v", err)
	}
	if strings.TrimSuffix(string(body), "\n") != strings.TrimSuffix(repaired, "\n") {
		t.Fatalf("artifact body = %q, want validated script %q", body, repaired)
	}
	if meta.Run != "run-1" || meta.Session != "session-1" || meta.URI != "mcpx://artifacts/"+meta.ID {
		t.Fatalf("artifact metadata lost its call context: %+v", meta)
	}
}

func TestCallRepairProposalRejectsChangedToolIdentity(t *testing.T) {
	store, err := artifacts.Open(artifacts.Options{Dir: t.TempDir(), TTL: time.Hour})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = store.Close() })
	provider := scripting.NewCallbackProvider("wrong-tool", func(context.Context, scripting.CompletionRequest) (string, error) {
		return "await demo.delete_issue({title: \"fixed\"});", nil
	})
	catalog := diagnose.Catalog{Tools: []diagnose.Tool{
		{Namespace: "demo", Name: "create_issue", Func: "create_issue", Shape: diagnose.Shape{Props: map[string]string{"title": "string"}, Required: []string{"title"}}},
		{Namespace: "demo", Name: "delete_issue", Func: "delete_issue", Shape: diagnose.Shape{Props: map[string]string{"title": "string"}, Required: []string{"title"}}},
	}}
	_, err = createCallRepairProposal(context.Background(),
		repairCallSource("demo", "create_issue", `{"title":""}`),
		[]diagnose.Diagnostic{{Kind: diagnose.KindInvalidParams, Tool: "demo.create_issue", Message: "Invalid params"}},
		catalog, provider, store, errors.New("mcp error -32602: Invalid params"), "run-3", "",
	)
	if err == nil || !strings.Contains(err.Error(), "changed the original tool identity") {
		t.Fatalf("oracle: proposal must preserve the original tool identity, got %v", err)
	}
	items, err := store.List(artifacts.Filter{Run: "run-3"})
	if err != nil {
		t.Fatal(err)
	}
	if len(items) != 0 {
		t.Fatalf("a changed tool identity must never be published, got %+v", items)
	}
}

func TestCallRepairProposalProviderFailureLeavesNoArtifact(t *testing.T) {
	store, err := artifacts.Open(artifacts.Options{Dir: t.TempDir(), TTL: time.Hour})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = store.Close() })
	provider := scripting.NewCallbackProvider("offline", func(context.Context, scripting.CompletionRequest) (string, error) {
		return "", errors.New("provider unavailable")
	})
	catalog := diagnose.Catalog{Tools: []diagnose.Tool{{
		Namespace: "demo", Name: "create_issue", Func: "create_issue",
	}}}
	_, err = createCallRepairProposal(context.Background(),
		repairCallSource("demo", "create_issue", `{}`),
		[]diagnose.Diagnostic{{Kind: diagnose.KindInvalidParams, Message: "Invalid params"}},
		catalog, provider, store, errors.New("mcp error -32602: Invalid params"), "run-2", "",
	)
	if err == nil || !strings.Contains(err.Error(), "repair provider completion failed") {
		t.Fatalf("provider failure should refuse the proposal: %v", err)
	}
	items, err := store.List(artifacts.Filter{Run: "run-2"})
	if err != nil {
		t.Fatal(err)
	}
	if len(items) != 0 {
		t.Fatalf("oracle: a failed provider must leave no proposal artifact, got %+v", items)
	}
}
