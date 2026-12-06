package cli

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
)

// The config itself is the oracle: after install, OpenCode must see one local
// mcpx server with the declared command; a second install must leave every
// byte unchanged, and an existing user-owned entry must never be replaced.
func TestInstallOpenCodeConfigAddsServerOnce(t *testing.T) {
	path := filepath.Join(t.TempDir(), "opencode.jsonc")
	before := []byte("{\n  // Keep this project setting.\n  \"model\": \"example/model\"\n}\n")
	if err := os.WriteFile(path, before, 0o600); err != nil {
		t.Fatal(err)
	}

	changed, err := installOpenCodeConfig(path)
	if err != nil {
		t.Fatal(err)
	}
	if !changed {
		t.Fatal("first install reported no change")
	}

	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(raw), "Keep this project setting") {
		t.Fatal("install discarded the existing JSONC comment")
	}
	var got map[string]any
	if err := json.Unmarshal(config.StripJSONC(raw), &got); err != nil {
		t.Fatalf("installed config is not valid OpenCode JSONC: %v\n%s", err, raw)
	}
	var server map[string]any
	servers, ok := got["mcp"].(map[string]any)["servers"].(map[string]any)
	if !ok {
		t.Fatalf("mcp.servers missing or has wrong type: %#v", got["mcp"])
	}
	server, ok = servers["mcpx"].(map[string]any)
	if !ok {
		t.Fatalf("mcp.servers.mcpx missing or has wrong type: %#v", servers["mcpx"])
	}
	want := map[string]any{
		"type":     "local",
		"command":  []any{"mcpx", "serve"},
		"codemode": false,
	}
	if !reflect.DeepEqual(server, want) {
		t.Fatalf("installed server = %#v, want %#v", server, want)
	}

	first := append([]byte(nil), raw...)
	changed, err = installOpenCodeConfig(path)
	if err != nil {
		t.Fatal(err)
	}
	if changed {
		t.Fatal("second install reported a change")
	}
	second, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(second, first) {
		t.Fatalf("second install changed config bytes\nfirst:  %s\nsecond: %s", first, second)
	}
}

func TestInstallOpenCodeConfigRefusesConflictingServer(t *testing.T) {
	path := filepath.Join(t.TempDir(), "opencode.jsonc")
	before := []byte(`{"mcp":{"servers":{"mcpx":{"type":"remote","url":"https://example.invalid/mcp"}}}}`)
	if err := os.WriteFile(path, before, 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := installOpenCodeConfig(path); err == nil || !strings.Contains(err.Error(), "already exists") {
		t.Fatalf("conflicting server: err = %v, want actionable conflict", err)
	}
	after, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(after, before) {
		t.Fatalf("conflicting entry was modified\nbefore: %s\nafter:  %s", before, after)
	}
}

func TestInstallOpenCodeConfigReportsMalformedInput(t *testing.T) {
	path := filepath.Join(t.TempDir(), "opencode.jsonc")
	before := []byte(`{"model":`)
	if err := os.WriteFile(path, before, 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := installOpenCodeConfig(path); err == nil || !strings.Contains(err.Error(), "parse") {
		t.Fatalf("malformed config: err = %v, want parse error", err)
	}
	after, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(after, before) {
		t.Fatalf("malformed config was modified\nbefore: %s\nafter:  %s", before, after)
	}
}
