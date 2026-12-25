package api_test

import (
	"flag"
	"os"
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/api"
)

var update = flag.Bool("update", false, "rewrite generated files instead of comparing them")

const pluginOpsPath = "../../plugin/core/ops.gen.ts"

// TestPluginOpsAreGenerated fails when the plugin's operation methods no
// longer match the table -- an operation added, a parameter renamed -- so
// the plugin cannot fall behind /v1 the way its hand-written methods did.
func TestPluginOpsAreGenerated(t *testing.T) {
	want := api.PluginTS()
	if *update {
		if err := os.WriteFile(pluginOpsPath, []byte(want), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	got, err := os.ReadFile(pluginOpsPath)
	if err != nil {
		t.Fatalf("%s should exist: %v", pluginOpsPath, err)
	}
	if string(got) != want {
		t.Errorf("%s is stale; regenerate it with\n  go test ./internal/api -run TestPluginOpsAreGenerated -update", pluginOpsPath)
	}
}

func TestPluginIntentClientCarriesProviderAndModel(t *testing.T) {
	// Oracle: generated intent's method type comes from the shared operation
	// parameters, and the typed arguments are forwarded unchanged to invoke.
	generated := api.PluginTS()
	start := strings.Index(generated, "intent(args:")
	if start < 0 {
		t.Fatal("generated plugin has no intent method")
	}
	end := strings.Index(generated[start:], "\n  }\n")
	if end < 0 {
		t.Fatal("generated plugin intent method has no body")
	}
	method := generated[start : start+end]
	for _, field := range []string{"provider?: string", "model?: string"} {
		if !strings.Contains(method, field) {
			t.Errorf("generated intent method omits %q:\n%s", field, method)
		}
	}
	if !strings.Contains(method, `this.invoke("intent", args, opts)`) {
		t.Errorf("generated intent method does not forward args unchanged:\n%s", method)
	}
}
