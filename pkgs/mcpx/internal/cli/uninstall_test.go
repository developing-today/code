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

// Oracle: uninstall is a single-key deletion in the parsed config model; all
// other settings, comments and permissions survive, then repetition is byte-idle.
func TestUninstallOpenCodeConfigRoundtrip(t *testing.T) {
	before := []byte("{\n// project comment\n\"model\":\"example/model\",\"permission\":{\"edit\":\"ask\"},\"mcp\":{\"servers\":{\"docs\":{\"type\":\"remote\",\"url\":\"https://example.invalid\"}}},\n}\n")
	path := filepath.Join(t.TempDir(), "opencode.jsonc")
	if err := os.WriteFile(path, before, 0o640); err != nil {
		t.Fatal(err)
	}
	if _, err := installOpenCodeConfig(path); err != nil {
		t.Fatal(err)
	}
	if changed, err := uninstallOpenCodeConfig(path); err != nil || !changed {
		t.Fatalf("uninstall = %v, %v", changed, err)
	}
	after, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(uninstallConfigModel(t, after), uninstallConfigModel(t, before)) {
		t.Fatalf("non-mcpx settings changed: %s", after)
	}
	if !strings.Contains(string(after), "// project comment") {
		t.Fatal("lost project comment")
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o640 {
		t.Fatalf("mode = %o", info.Mode().Perm())
	}
	if changed, err := uninstallOpenCodeConfig(path); err != nil || changed {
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

// Oracle: each sibling's literal source and comments remain present when the
// removed registration occurs first, in the middle, or last in a JSONC object.
func TestUninstallOpenCodeConfigPreservesSiblingSource(t *testing.T) {
	const server = `"mcpx":{"type":"local","command":["mcpx","serve"],"codemode":false}`
	const first = `"first" : { "type" : "remote", "url" : "https://first.invalid" }`
	const last = `"last" : { "type" : "remote", "url" : "https://last.invalid" }`
	for _, members := range []string{
		server + ",\n// first sibling\n" + first + ",\n// last sibling\n" + last,
		strings.Replace(server, "mcpx", `\u006dcpx`, 1) + ",\n// first sibling\n" + first + ",\n// last sibling\n" + last,
		"// first sibling\n" + first + ",\n" + server + ",\n// last sibling\n" + last,
		"// first sibling\n" + first + ",\n// last sibling\n" + last + ",\n" + server + ",",
	} {
		path := filepath.Join(t.TempDir(), "opencode.jsonc")
		before := "{\n\"mcp\":{\"servers\":{\n" + members + "\n}},\n// user permission\n\"permission\" : { \"edit\" : \"ask\" }\n}"
		if err := os.WriteFile(path, []byte(before), 0o600); err != nil {
			t.Fatal(err)
		}
		if changed, err := uninstallOpenCodeConfig(path); err != nil || !changed {
			t.Fatalf("uninstall = %v, %v", changed, err)
		}
		after, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		for _, preserved := range []string{first, last, "// first sibling", "// last sibling", "// user permission", `"permission" : { "edit" : "ask" }`} {
			if !strings.Contains(string(after), preserved) {
				t.Fatalf("lost source %q: %s", preserved, after)
			}
		}
		uninstallConfigModel(t, after)
	}
}

func uninstallConfigModel(t *testing.T, raw []byte) map[string]any {
	t.Helper()
	standard, err := hujson.Standardize(append([]byte(nil), raw...))
	if err != nil {
		t.Fatal(err)
	}
	var model map[string]any
	if err := json.Unmarshal(standard, &model); err != nil {
		t.Fatal(err)
	}
	return model
}

// Oracle: absent registrations are exact no-ops; malformed or customized
// registrations are errors with byte-for-byte preservation, never deletions.
func TestUninstallOpenCodeConfigRefusesOrNoops(t *testing.T) {
	for _, tc := range []struct {
		name, input string
		wantError   bool
	}{
		{"empty", "{}", false}, {"no servers", `{"mcp":{}}`, false},
		{"other server", `{"mcp":{"servers":{"docs":{}}}}`, false},
		{"remote", `{"mcp":{"servers":{"mcpx":{"type":"remote","url":"https://example.invalid"}}}}`, true},
		{"extra field", `{"mcp":{"servers":{"mcpx":{"type":"local","command":["mcpx","serve"],"codemode":false,"enabled":false}}}}`, true},
		{"custom command", `{"mcp":{"servers":{"mcpx":{"type":"local","command":["custom-mcpx","serve"],"codemode":false}}}}`, true},
		{"null server", `{"mcp":{"servers":{"mcpx":null}}}`, true},
		{"duplicate server", `{"mcp":{"servers":{"mcpx":{},"mcpx":{"type":"local","command":["mcpx","serve"],"codemode":false}}}}`, true},
		{"duplicate mcp", `{"mcp":{},"mcp":{"servers":{"mcpx":{"type":"local","command":["mcpx","serve"],"codemode":false}}}}`, true},
		{"duplicate field", `{"mcp":{"servers":{"mcpx":{"type":"remote","type":"local","command":["mcpx","serve"],"codemode":false}}}}`, true},
		{"malformed", `{"mcp":`, true}, {"not object", `[]`, true},
		{"invalid mcp", `{"mcp":null}`, true}, {"invalid servers", `{"mcp":{"servers":[]}}`, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			path := filepath.Join(t.TempDir(), "opencode.jsonc")
			if err := os.WriteFile(path, []byte(tc.input), 0o600); err != nil {
				t.Fatal(err)
			}
			changed, err := uninstallOpenCodeConfig(path)
			if changed || (err != nil) != tc.wantError {
				t.Fatalf("uninstall = %v, %v; want error %v", changed, err, tc.wantError)
			}
			after, readErr := os.ReadFile(path)
			if readErr != nil {
				t.Fatal(readErr)
			}
			if string(after) != tc.input {
				t.Fatal("changed protected bytes")
			}
		})
	}
	path := filepath.Join(t.TempDir(), "absent.jsonc")
	if changed, err := uninstallOpenCodeConfig(path); err != nil || changed {
		t.Fatalf("absent = %v, %v", changed, err)
	}
	if _, err := os.Stat(path); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("created absent file: %v", err)
	}
}

// Oracle: the first mcpx definition in install's precedence order is the only
// candidate; unrelated higher settings and every lower file stay byte-identical.
func TestCmdUninstallOpenCodePrecedence(t *testing.T) {
	const same = `{"mcp":{"servers":{"mcpx":{"type":"local","command":["mcpx","serve"],"codemode":false}}}}`
	const custom = `{"mcp":{"servers":{"mcpx":{"type":"local","command":["custom"],"codemode":false}}}}`
	paths := []string{filepath.Join(".opencode", "opencode.jsonc"), filepath.Join(".opencode", "opencode.json"), "opencode.jsonc", "opencode.json"}
	for selected := range paths {
		for _, conflict := range []bool{false, true} {
			t.Run(paths[selected]+"/conflict="+map[bool]string{true: "yes", false: "no"}[conflict], func(t *testing.T) {
				t.Chdir(t.TempDir())
				before := make(map[string]string)
				for i, path := range paths {
					content := `{"model":"untouched"}`
					if i >= selected {
						content = same
					}
					if i == selected && conflict {
						content = custom
					}
					before[path] = content
					if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
						t.Fatal(err)
					}
					if err := os.WriteFile(path, []byte(content), 0o600); err != nil {
						t.Fatal(err)
					}
				}
				out, err := captureStdout(t, func() error { return (&App{}).CmdUninstall(t.Context(), []string{"opencode"}) })
				if (err != nil) != conflict {
					t.Fatalf("uninstall = %q, %v", out, err)
				}
				for i, path := range paths {
					raw, err := os.ReadFile(path)
					if err != nil {
						t.Fatal(err)
					}
					if i != selected || conflict {
						if string(raw) != before[path] {
							t.Fatalf("changed unselected/protected %s", path)
						}
					} else {
						servers := uninstallConfigModel(t, raw)["mcp"].(map[string]any)["servers"].(map[string]any)
						if _, found := servers["mcpx"]; found {
							t.Fatal("selected registration remains")
						}
					}
				}
			})
		}
	}
}

// Oracle: argument validation precedes even config parsing; an absent project
// remains empty and invalid invocations cannot reach malformed config files.
func TestCmdUninstallArgumentsAndAbsent(t *testing.T) {
	t.Chdir(t.TempDir())
	if _, err := captureStdout(t, func() error { return (&App{}).CmdUninstall(t.Context(), []string{"opencode"}) }); err != nil {
		t.Fatal(err)
	}
	entries, err := os.ReadDir(".")
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 0 {
		t.Fatal("absent project mutated")
	}
	if err := os.WriteFile("opencode.jsonc", []byte("invalid"), 0o600); err != nil {
		t.Fatal(err)
	}
	for _, args := range [][]string{nil, {"codex"}, {"opencode", "--global"}, {"--help"}} {
		if err := (&App{}).CmdUninstall(t.Context(), args); err == nil || !strings.Contains(err.Error(), "usage:") {
			t.Fatalf("args %q: %v", args, err)
		}
	}
}

// Property oracle: for any valid server-free object, install followed by
// uninstall retains the parsed user model (allowing empty mcp/servers scaffolds).
func FuzzUninstallOpenCodeRoundtrip(f *testing.F) {
	f.Add(`{"model":"example/model"}`)
	f.Add("{ // comment\n\"mcp\":{\"servers\":{\"docs\":{}}},}")
	f.Add(`{"mcp":{}}`)
	f.Fuzz(func(t *testing.T, input string) {
		if len(input) > 1<<16 {
			t.Skip()
		}
		standard, err := hujson.Standardize([]byte(input))
		if err != nil {
			t.Skip()
		}
		top, err := decodeConfigObject(standard)
		if err != nil {
			t.Skip()
		}
		if m, ok := top["mcp"]; ok {
			mcp, err := decodeConfigObject(m)
			if err != nil {
				t.Skip()
			}
			if s, ok := mcp["servers"]; ok {
				servers, err := decodeConfigObject(s)
				if err != nil {
					t.Skip()
				}
				if _, ok := servers["mcpx"]; ok {
					t.Skip()
				}
			}
		}
		path := filepath.Join(t.TempDir(), "opencode.jsonc")
		if err := os.WriteFile(path, []byte(input), 0o600); err != nil {
			t.Fatal(err)
		}
		if _, err := installOpenCodeConfig(path); err != nil {
			t.Fatal(err)
		}
		want := uninstallConfigModel(t, []byte(input))
		if _, exists := want["mcp"]; !exists {
			want["mcp"] = map[string]any{}
		}
		mcp := want["mcp"].(map[string]any)
		if _, exists := mcp["servers"]; !exists {
			mcp["servers"] = map[string]any{}
		}
		if changed, err := uninstallOpenCodeConfig(path); err != nil || !changed {
			t.Fatalf("uninstall = %v, %v", changed, err)
		}
		after, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(uninstallConfigModel(t, after), want) {
			t.Fatal("non-mcpx model changed")
		}
		if changed, err := uninstallOpenCodeConfig(path); err != nil || changed {
			t.Fatalf("repeat = %v, %v", changed, err)
		}
		repeat, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if string(repeat) != string(after) {
			t.Fatal("repeat changed bytes")
		}
	})
}
