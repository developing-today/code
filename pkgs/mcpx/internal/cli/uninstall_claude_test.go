package cli

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

// The .mcp.json file itself is the oracle, mirroring the install tests:
// uninstall removes only the exact entry install writes, an absent entry
// or file is a byte-idle no-op that creates nothing, a customized entry
// is refused untouched, and unrelated content survives.

func TestUninstallClaudeConfigRemovesExactEntryAndPreservesUnrelated(t *testing.T) {
	path := filepath.Join(t.TempDir(), ".mcp.json")
	before := []byte("{\n  \"mcpServers\": {\n    \"other\": {\"type\": \"stdio\", \"command\": \"other\", \"args\": [\"serve\"]}\n  },\n  \"env\": {\"EXAMPLE\": \"1\"}\n}\n")
	if err := os.WriteFile(path, before, 0o640); err != nil {
		t.Fatal(err)
	}
	if _, err := installClaudeConfig(path); err != nil {
		t.Fatal(err)
	}
	changed, err := uninstallClaudeConfig(path)
	if err != nil || !changed {
		t.Fatalf("uninstall = %v, %v", changed, err)
	}
	after, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var got map[string]any
	if err := json.Unmarshal(after, &got); err != nil {
		t.Fatalf("uninstalled config is not valid strict JSON: %v\n%s", err, after)
	}
	servers, ok := got["mcpServers"].(map[string]any)
	if !ok {
		t.Fatalf("mcpServers object was not retained: %#v", got)
	}
	if _, ok := servers["mcpx"]; ok {
		t.Fatalf("mcpx entry still present: %s", after)
	}
	wantOther := map[string]any{"type": "stdio", "command": "other", "args": []any{"serve"}}
	if !reflect.DeepEqual(servers["other"], wantOther) {
		t.Fatalf("unrelated server changed: %#v", servers["other"])
	}
	if !reflect.DeepEqual(got["env"], map[string]any{"EXAMPLE": "1"}) {
		t.Fatalf("unrelated top-level key changed: %#v", got["env"])
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o640 {
		t.Fatalf("mode = %o", info.Mode().Perm())
	}
	// Repetition is a byte-idle no-op.
	changed, err = uninstallClaudeConfig(path)
	if err != nil || changed {
		t.Fatalf("repeat = %v, %v", changed, err)
	}
	repeat, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if string(repeat) != string(after) {
		t.Fatal("repeat changed bytes")
	}
}

func TestUninstallClaudeConfigAbsentEntryAndAbsentFileAreNoOps(t *testing.T) {
	dir := t.TempDir()
	absent := filepath.Join(dir, ".mcp.json")
	changed, err := uninstallClaudeConfig(absent)
	if err != nil || changed {
		t.Fatalf("absent file = %v, %v", changed, err)
	}
	if _, err := os.Stat(absent); !os.IsNotExist(err) {
		t.Fatalf("absent file was created: %v", err)
	}

	path := filepath.Join(dir, "other.json")
	before := []byte("{\"mcpServers\": {\"other\": {\"type\": \"stdio\", \"command\": \"other\"}}}\n")
	if err := os.WriteFile(path, before, 0o600); err != nil {
		t.Fatal(err)
	}
	changed, err = uninstallClaudeConfig(path)
	if err != nil || changed {
		t.Fatalf("absent entry = %v, %v", changed, err)
	}
	after, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if string(after) != string(before) {
		t.Fatalf("absent entry changed bytes:\n%s", after)
	}
}

func TestUninstallClaudeConfigRefusesCustomizedEntry(t *testing.T) {
	for name, entry := range map[string]string{
		"different command": `{"type": "stdio", "command": "other", "args": ["serve", "--transport", "stdio"]}`,
		"extra field":       `{"type": "stdio", "command": "mcpx", "args": ["serve", "--transport", "stdio"], "env": {}}`,
		"missing args":      `{"type": "stdio", "command": "mcpx"}`,
	} {
		t.Run(name, func(t *testing.T) {
			path := filepath.Join(t.TempDir(), ".mcp.json")
			before := []byte("{\"mcpServers\": {\"mcpx\": " + entry + "}}\n")
			if err := os.WriteFile(path, before, 0o600); err != nil {
				t.Fatal(err)
			}
			changed, err := uninstallClaudeConfig(path)
			if err == nil || changed {
				t.Fatalf("customized entry = %v, %v", changed, err)
			}
			if !strings.Contains(err.Error(), "customized") {
				t.Fatalf("error does not name the refusal: %v", err)
			}
			after, err := os.ReadFile(path)
			if err != nil {
				t.Fatal(err)
			}
			if string(after) != string(before) {
				t.Fatalf("customized entry was edited:\n%s", after)
			}
		})
	}
}

func TestUninstallClaudeConfigRoundtripThroughInstall(t *testing.T) {
	path := filepath.Join(t.TempDir(), ".mcp.json")
	if _, err := installClaudeConfig(path); err != nil {
		t.Fatal(err)
	}
	changed, err := uninstallClaudeConfig(path)
	if err != nil || !changed {
		t.Fatalf("uninstall after install = %v, %v", changed, err)
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var got map[string]any
	if err := json.Unmarshal(raw, &got); err != nil {
		t.Fatal(err)
	}
	servers, ok := got["mcpServers"].(map[string]any)
	if !ok || len(servers) != 0 {
		t.Fatalf("expected retained empty mcpServers, got %#v", got)
	}
	// And install can register again from the uninstalled state.
	if _, err := installClaudeConfig(path); err != nil {
		t.Fatal(err)
	}
}
