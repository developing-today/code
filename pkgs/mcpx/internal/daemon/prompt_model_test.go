package daemon

import (
	"context"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/model"
	"github.com/developing-today/code/pkgs/mcpx/internal/scripting"
)

// prompt.model is the per-operation override for intent generation
// (#1925): it wins over model.default when set, blank falls back to
// model.default, and setting it alone makes the model layer configured,
// the same as model.default alone does.
func TestPromptModelOverridesModelDefaultForIntentGeneration(t *testing.T) {
	cases := []struct {
		prompt, def, want string
	}{
		{"", "openai/default-model", "openai/default-model"},
		{"openai/prompt-model", "openai/default-model", "openai/prompt-model"},
		{"  ", "openai/default-model", "openai/default-model"},
		{"quick", "", "quick"},
		{"", "", ""},
	}
	for _, c := range cases {
		pol := ConsumerPolicy{PromptModel: c.prompt, ModelDefault: c.def}
		if got := pol.promptModel(); got != c.want {
			t.Errorf("promptModel(prompt.model=%q, model.default=%q) = %q, want %q", c.prompt, c.def, got, c.want)
		}
	}
	if modelLayerConfigured(ConsumerPolicy{}) {
		t.Fatal("oracle: an empty policy must not configure the model layer")
	}
	if !modelLayerConfigured(ConsumerPolicy{PromptModel: "openai/prompt-model"}) {
		t.Fatal("prompt.model alone should configure the model layer, as model.default alone does")
	}
	if modelLayerConfigured(ConsumerPolicy{RepairModel: "repair-chain"}) {
		t.Fatal("repair.model alone must not opt an unmatched prompt into generation")
	}
}

type repairModelCapture struct {
	request model.Request
}

func (p *repairModelCapture) Name() string { return "capture" }

func (p *repairModelCapture) Generate(_ context.Context, req model.Request) (model.Response, error) {
	p.request = req
	return model.Response{Text: "repaired"}, nil
}

// TestRepairModelOverridesGeneratedModel is the oracle for the #1925
// repair.model operation override: a repair may use a named model profile
// different from the model that generated the invalid script.
func TestRepairModelOverridesGeneratedModel(t *testing.T) {
	provider := &repairModelCapture{}
	server := &Server{}
	ctx := withPolicy(context.Background(), ConsumerPolicy{
		RepairModel:  "repair-chain",
		PromptModel:  "openai/prompt-model",
		ModelDefault: "openai/default-model",
		ModelBudget:  128,
	})
	adapter := modelRepairProvider{
		s:       server,
		mp:      provider,
		modelID: "openai/generation-model",
	}
	if _, err := adapter.Complete(ctx, scripting.CompletionRequest{
		SystemPrompt: "repair system",
		UserPrompt:   "repair this script",
		MaxTokens:    500,
	}); err != nil {
		t.Fatalf("model repair: %v", err)
	}
	if got := provider.request.Model; got != "repair-chain" {
		t.Fatalf("oracle: repair.model should override the generation model with its profile, got %q", got)
	}
	if got := provider.request.MaxTokens; got != 128 {
		t.Fatalf("oracle: model.budget should still cap repair tokens, got %d", got)
	}
}
