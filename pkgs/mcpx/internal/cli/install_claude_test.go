package cli

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

// The config itself is the oracle: after install, Claude Code must see one
// stdio mcpx server with the declared command and args; a second install
// must leave every byte unchanged, and an existing user-owned entry must
// never be replaced. .mcp.json is strict JSON, so a changed file is written
// in the canonical form installClaudeConfig documents (two-space indent,
// encoding/json key order, trailing newline).
func TestInstallClaudeConfigCreatesFreshProjectConfig(t *testing.T) {
	path := filepath.Join(t.TempDir(), ".mcp.json")

	changed, err := installClaudeConfig(path)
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
	var got map[string]any
	if err := json.Unmarshal(raw, &got); err != nil {
		t.Fatalf("installed config is not valid strict JSON: %v\n%s", err, raw)
	}
	server, ok := got["mcpServers"].(map[string]any)["mcpx"].(map[string]any)
	if !ok {
		t.Fatalf("mcpServers.mcpx missing or has wrong type: %#v", got["mcpServers"])
	}
	want := map[string]any{
		"type":    "stdio",
		"command": "mcpx",
		"args":    []any{"serve", "--transport", "stdio"},
	}
	if !reflect.DeepEqual(server, want) {
		t.Fatalf("installed server = %#v, want %#v", server, want)
	}
	if !strings.HasSuffix(string(raw), "\n") || !strings.Contains(string(raw), "\n  \"mcpServers\"") {
		t.Fatalf("installed config is not in the canonical two-space form:\n%s", raw)
	}

	changed, err = installClaudeConfig(path)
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
	if !reflect.DeepEqual(second, raw) {
		t.Fatalf("second install changed config bytes\nfirst:  %s\nsecond: %s", raw, second)
	}
}

func TestInstallClaudeConfigNoOpLeavesIdenticalEntryByteForByte(t *testing.T) {
	path := filepath.Join(t.TempDir(), ".mcp.json")
	// The identical entry in deliberately non-canonical formatting: a no-op
	// must not rewrite the file at all.
	before := []byte(`{"mcpServers":{"mcpx":{"args":["serve","--transport","stdio"],"command":"mcpx","type":"stdio"}}}`)
	if err := os.WriteFile(path, before, 0o600); err != nil {
		t.Fatal(err)
	}
	changed, err := installClaudeConfig(path)
	if err != nil {
		t.Fatal(err)
	}
	if changed {
		t.Fatal("identical entry reported a change")
	}
	after, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(after, before) {
		t.Fatalf("identical entry was rewritten\nbefore: %s\nafter:  %s", before, after)
	}
}

func TestInstallClaudeConfigRefusesConflictingServer(t *testing.T) {
	path := filepath.Join(t.TempDir(), ".mcp.json")
	before := []byte(`{"mcpServers":{"mcpx":{"type":"stdio","command":"custom-mcpx","args":["serve"]}}}`)
	if err := os.WriteFile(path, before, 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := installClaudeConfig(path); err == nil || !strings.Contains(err.Error(), "already has") {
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

func TestInstallClaudeConfigPreservesUnrelatedContent(t *testing.T) {
	path := filepath.Join(t.TempDir(), ".mcp.json")
	before := []byte(`{"env":{"EXAMPLE":"1"},"mcpServers":{"docs":{"type":"http","url":"https://docs.example/mcp"}}}`)
	if err := os.WriteFile(path, before, 0o600); err != nil {
		t.Fatal(err)
	}
	changed, err := installClaudeConfig(path)
	if err != nil || !changed {
		t.Fatalf("install = changed %v, err %v; want changed without error", changed, err)
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var got map[string]any
	if err := json.Unmarshal(raw, &got); err != nil {
		t.Fatalf("updated config is invalid: %v", err)
	}
	if got["env"].(map[string]any)["EXAMPLE"] != "1" {
		t.Fatalf("install discarded unrelated top-level content: %#v", got)
	}
	servers := got["mcpServers"].(map[string]any)
	if _, ok := servers["docs"]; !ok {
		t.Fatalf("install removed existing server: %#v", servers)
	}
	if _, ok := servers["mcpx"]; !ok {
		t.Fatalf("install did not add mcpx: %#v", servers)
	}
}

func TestInstallClaudeConfigReportsMalformedInput(t *testing.T) {
	path := filepath.Join(t.TempDir(), ".mcp.json")
	// A JSONC-style comment is malformed here: .mcp.json is strict JSON and
	// the HuJSON handling from the OpenCode path must not leak into it.
	before := []byte("{\n  // not strict JSON\n  \"mcpServers\": {}\n}\n")
	if err := os.WriteFile(path, before, 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := installClaudeConfig(path); err == nil || !strings.Contains(err.Error(), "parse") {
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

func TestCmdInstallClaudeCreatesProjectMCPJSON(t *testing.T) {
	dir := t.TempDir()
	t.Chdir(dir)
	out, err := captureStdout(t, func() error {
		return (&App{}).CmdInstall(t.Context(), []string{"claude"})
	})
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(out, ".mcp.json") {
		t.Fatalf("install output = %q, want selected config path", out)
	}
	if _, err := os.Stat(filepath.Join(dir, ".mcp.json")); err != nil {
		t.Fatalf("install did not create .mcp.json: %v", err)
	}
	if _, err := os.Stat(filepath.Join(dir, "opencode.jsonc")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("install created unexpected opencode.jsonc: err = %v", err)
	}
}
