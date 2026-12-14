package pool_test

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
	"github.com/developing-today/code/pkgs/mcpx/internal/pool"
	"github.com/developing-today/code/pkgs/mcpx/internal/testsupport"
)

// Catalogue refresh and invocation use different clients in session-scoped
// pools. The invocation client must still enforce both compiled validators.
func TestCallerScopedClientUsesCatalogueSchemas(t *testing.T) {
	bin := testsupport.FakeMCPBinary(t)
	scriptPath := filepath.Join(t.TempDir(), "script.json")
	script := `{"tools":[
		{"name":"requires_value","inputSchema":{"type":"object","properties":{"value":{"type":"string"}},"required":["value"]},"response":{"text":"upstream-called"}},
		{"name":"bad_output","inputSchema":{"type":"object","properties":{}},"outputSchema":{"type":"object","properties":{"n":{"type":"integer"}},"required":["n"]},"response":{"text":"returned","structuredContent":{"n":"not-an-integer"}}}
	]}`
	if err := os.WriteFile(scriptPath, []byte(script), 0o600); err != nil {
		t.Fatal(err)
	}
	r := resolvedWith(t, &config.Server{
		Command: bin,
		Env:     map[string]string{"FAKEMCP_SCRIPT_FILE": scriptPath},
		Mcpx:    &config.Extras{Sharing: config.SharingExclusive, Scope: config.ScopeSession},
	})
	p := pool.New(r)
	p.Hooks = &pool.Hooks{}
	defer p.Close()

	// RefreshSchemas uses the pool's catalogue instance; the call below uses
	// a distinct session instance.
	if _, _, err := p.RefreshSchemas(context.Background()); err != nil {
		t.Fatalf("catalogue refresh: %v", err)
	}

	var warnings []string
	previousLifecycle := pool.Lifecycle
	pool.Lifecycle = func(event string, attrs map[string]any) {
		if event == "server.warning" {
			if reason, ok := attrs["reason"].(string); ok {
				warnings = append(warnings, reason)
			}
		}
	}
	t.Cleanup(func() { pool.Lifecycle = previousLifecycle })

	cc := config.CallContext{SessionID: "caller-session", CallID: "caller-call"}
	_, err := call(t, p, r, cc, "requires_value", map[string]any{})
	var invalid *mcpclient.InvalidParamsError
	if !errors.As(err, &invalid) {
		t.Fatalf("invalid arguments: error = %T (%v), want InvalidParamsError; upstream transport must not run", err, err)
	}

	// Refresh the catalogue with a relaxed input schema. The same invocation
	// client must replace its stale validator from the refreshed pool snapshot.
	refreshed := strings.Replace(script, `,"required":["value"]`, "", 1)
	refreshed = strings.Replace(refreshed, `"text":"upstream-called"`, `"text":"refreshed"`, 1)
	if err := os.WriteFile(scriptPath, []byte(refreshed), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, _, err := p.RefreshSchemas(context.Background()); err != nil {
		t.Fatalf("refresh changed catalogue: %v", err)
	}
	res, err := call(t, p, r, cc, "requires_value", map[string]any{})
	if err != nil {
		t.Fatalf("call after schema refresh: %v", err)
	}
	if got := textOf(t, res); got != "refreshed" {
		t.Fatalf("call after schema refresh = %q, want refreshed upstream result", got)
	}

	if _, err := call(t, p, r, cc, "bad_output", map[string]any{}); err != nil {
		t.Fatalf("call with invalid structured output: %v", err)
	}
	if len(warnings) != 1 || !strings.Contains(warnings[0], "violates outputSchema") {
		t.Fatalf("output warnings = %v, want one outputSchema warning", warnings)
	}
}
