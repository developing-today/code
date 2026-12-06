package cli

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/tailscale/hujson"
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
	first := append([]byte(nil), raw...)
	if !strings.Contains(string(raw), "Keep this project setting") {
		t.Fatal("install discarded the existing JSONC comment")
	}
	standard, err := hujson.Standardize(append([]byte(nil), raw...))
	if err != nil {
		t.Fatalf("installed config is not valid OpenCode JSONC: %v\n%s", err, raw)
	}
	var got map[string]any
	if err := json.Unmarshal(standard, &got); err != nil {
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
	if _, err := installOpenCodeConfig(path); err == nil || !strings.Contains(err.Error(), "already has") {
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
	standard, err := hujson.Standardize(raw)
	if err != nil {
		t.Fatalf("updated config is invalid: %v", err)
	}
	var got map[string]any
	if err := json.Unmarshal(standard, &got); err != nil {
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

// FuzzInstallOpenCodeConfigIsIdempotent treats the parsed config and the
// second-run byte equality as its oracle: any valid, non-conflicting object
// gains one mcpx server, then a repeat is an exact no-op.
func FuzzInstallOpenCodeConfigIsIdempotent(f *testing.F) {
	f.Add(`{"model":"example/model"}`)
	f.Add("{\n  // existing comment\n  \"mcp\": {\"servers\": {\"docs\": {\"type\": \"remote\", \"url\": \"https://docs.example/mcp\"},},},\n}")
	f.Add(`{"mcp":{}}`)
	f.Fuzz(func(t *testing.T, input string) {
		if len(input) > 1<<20 {
			t.Skip()
		}
		standard, err := hujson.Standardize([]byte(input))
		if err != nil {
			t.Skip()
		}
		var top map[string]json.RawMessage
		if err := json.Unmarshal(standard, &top); err != nil || top == nil {
			t.Skip()
		}
		if mcpRaw, ok := top["mcp"]; ok {
			mcp, err := decodeConfigObject(mcpRaw)
			if err != nil {
				t.Skip()
			}
			if serversRaw, ok := mcp["servers"]; ok {
				servers, err := decodeConfigObject(serversRaw)
				if err != nil {
					t.Skip()
				}
				if _, exists := servers[openCodeServerName]; exists {
					t.Skip()
				}
			}
		}

		path := filepath.Join(t.TempDir(), "opencode.jsonc")
		if err := os.WriteFile(path, []byte(input), 0o600); err != nil {
			t.Fatal(err)
		}
		changed, err := installOpenCodeConfig(path)
		if err != nil {
			t.Fatalf("install valid config: %v", err)
		}
		if !changed {
			t.Fatal("first install did not add mcpx")
		}
		first, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		changed, err = installOpenCodeConfig(path)
		if err != nil {
			t.Fatalf("repeat install: %v", err)
		}
		if changed {
			t.Fatal("repeat install reported a change")
		}
		second, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(second, first) {
			t.Fatalf("repeat install changed bytes\nfirst: %s\nsecond: %s", first, second)
		}
	})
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

// Oracle: OpenCode replaces a same-name server at higher precedence rather
// than merging it. The first definition must decide install's outcome, and
// either a conflict or an identical effective server leaves all bytes intact.
func TestCmdInstallOpenCodeHonorsInheritedServer(t *testing.T) {
	const same = `{"mcp":{"servers":{"mcpx":{"type":"local","command":["mcpx","serve"],"codemode":false}}}}`
	const different = `{"mcp":{"servers":{"mcpx":{"type":"remote","url":"https://example.invalid/mcp"}}}}`
	paths := []string{
		filepath.Join(".opencode", "opencode.jsonc"),
		filepath.Join(".opencode", "opencode.json"),
		"opencode.jsonc",
		"opencode.json",
	}
	for _, tc := range []struct {
		name     string
		upper    string
		lower    string
		conflict bool
	}{
		{"inherited conflict", "{\n// unrelated upper config\n\"model\":\"example/model\"\n}\n", different, true},
		{"inherited identical", "{\n// unrelated upper config\n\"model\":\"example/model\"\n}\n", same, false},
		{"upper identical overrides lower conflict", same, different, false},
		{"upper conflict overrides lower identical", different, same, true},
	} {
		for upper := 0; upper < len(paths); upper++ {
			for lower := upper + 1; lower < len(paths); lower++ {
				t.Run(tc.name+"/"+paths[upper]+"/"+paths[lower], func(t *testing.T) {
					dir := t.TempDir()
					for path, content := range map[string]string{paths[upper]: tc.upper, paths[lower]: tc.lower} {
						full := filepath.Join(dir, path)
						if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
							t.Fatal(err)
						}
						if err := os.WriteFile(full, []byte(content), 0o600); err != nil {
							t.Fatal(err)
						}
					}
					t.Chdir(dir)
					out, err := captureStdout(t, func() error {
						return (&App{}).CmdInstall(t.Context(), []string{"opencode"})
					})
					if tc.conflict {
						if err == nil || !strings.Contains(err.Error(), "already has") {
							t.Fatalf("install error = %v, want existing-server conflict", err)
						}
					} else if err != nil || !strings.Contains(out, "already configured") {
						t.Fatalf("install = %q, %v; want already configured without error", out, err)
					}
					for _, path := range paths {
						raw, err := os.ReadFile(path)
						want, exists := map[string]string{paths[upper]: tc.upper, paths[lower]: tc.lower}[path]
						if !exists {
							if !errors.Is(err, os.ErrNotExist) {
								t.Fatalf("unexpected config %s: %v", path, err)
							}
							continue
						}
						if err != nil || string(raw) != want {
							t.Fatalf("config %s changed: got %q, err %v; want %q", path, raw, err, want)
						}
					}
				})
			}
		}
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
