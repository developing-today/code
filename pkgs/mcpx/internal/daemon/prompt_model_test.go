package daemon

import "testing"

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
}
