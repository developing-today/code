package cli

import (
	"encoding/json"
	"errors"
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

func TestInstallOpenCodeConfigPreservesOtherMCPServers(t *testing.T) {
	path := filepath.Join(t.TempDir(), "opencode.jsonc")
	before := []byte(`{"mcp":{"servers":{"docs":{"type":"remote","url":"https://docs.example/mcp"}}}}`)
	if err := os.WriteFile(path, before, 0o600); err != nil {
		t.Fatal(err)
	}
	if changed, err := installOpenCodeConfig(path); err != nil || !changed {
		t.Fatalf("install = changed %v, err %v; want changed without error", changed, err)
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var got map[string]any
	if err := json.Unmarshal(config.StripJSONC(raw), &got); err != nil {
		t.Fatalf("updated config is invalid: %v", err)
	}
	servers := got["mcp"].(map[string]any)["servers"].(map[string]any)
	if _, ok := servers["docs"]; !ok {
		t.Fatalf("install removed existing server: %#v", servers)
	}
	if _, ok := servers["mcpx"]; !ok {
		t.Fatalf("install did not add mcpx: %#v", servers)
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

func TestCmdInstallOpenCodeUsesExistingJSONFile(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "opencode.json")
	if err := os.WriteFile(path, []byte(`{"model":"example/model"}`), 0o600); err != nil {
		t.Fatal(err)
	}
	t.Chdir(dir)
	out, err := captureStdout(t, func() error {
		return (&App{}).CmdInstall(t.Context(), []string{"opencode"})
	})
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(out, "opencode.json") {
		t.Fatalf("install output = %q, want selected config path", out)
	}
	if _, err := os.Stat(filepath.Join(dir, "opencode.jsonc")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("install created opencode.jsonc beside existing JSON: err = %v", err)
	}
}

func TestCmdInstallOpenCodePrefersEffectiveDotOpencodeConfig(t *testing.T) {
	dir := t.TempDir()
	dotConfig := filepath.Join(dir, ".opencode", "opencode.jsonc")
	if err := os.MkdirAll(filepath.Dir(dotConfig), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(dotConfig, []byte(`{"model":"nested/model"}`), 0o600); err != nil {
		t.Fatal(err)
	}
	rootConfig := filepath.Join(dir, "opencode.jsonc")
	rootBefore := []byte(`{"model":"root/model"}`)
	if err := os.WriteFile(rootConfig, rootBefore, 0o600); err != nil {
		t.Fatal(err)
	}
	t.Chdir(dir)
	out, err := captureStdout(t, func() error {
		return (&App{}).CmdInstall(t.Context(), []string{"opencode"})
	})
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(out, filepath.Join(".opencode", "opencode.jsonc")) {
		t.Fatalf("install output = %q, want effective .opencode config path", out)
	}
	rootAfter, err := os.ReadFile(rootConfig)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(rootAfter, rootBefore) {
		t.Fatalf("lower-precedence root config changed\nbefore: %s\nafter:  %s", rootBefore, rootAfter)
	}
}

func TestCmdInstallOpenCodeCreatesProjectJSONC(t *testing.T) {
	dir := t.TempDir()
	t.Chdir(dir)
	_, err := captureStdout(t, func() error {
		return (&App{}).CmdInstall(t.Context(), []string{"opencode"})
	})
	if err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(dir, "opencode.jsonc")
	if _, err := os.Stat(path); err != nil {
		t.Fatalf("install did not create opencode.jsonc: %v", err)
	}
	if _, err := os.Stat(filepath.Join(dir, "opencode.json")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("install created unexpected opencode.json: err = %v", err)
	}
}

func TestCmdInstallRejectsUnsupportedHarnessArguments(t *testing.T) {
	for _, args := range [][]string{nil, {"codex"}, {"opencode", "--global"}} {
		if err := (&App{}).CmdInstall(t.Context(), args); err == nil || !strings.Contains(err.Error(), "usage:") {
			t.Errorf("args %q: err = %v, want usage error", args, err)
		}
	}
}
