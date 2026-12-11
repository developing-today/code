//go:build realregistry

package e2e_test

import (
	"encoding/json"
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/registry"
)

// The real-registry leg of #1990 (item 9): the one internet-dependent leg
// of the mcpx testing programme. Every other registry test in this
// package talks to a local stub (newEnv points MCPX_REGISTRY_URL at
// stubRegistry precisely so no per-PR or nightly test depends on a
// network it cannot control, #65), and the realsoftware nightly
// deliberately excludes this leg for the same reason. This test is the
// isolated exception: it lives behind its own `realregistry` build tag,
// in its own file that is NOT named real_* (so the realsoftware guard
// does not pull it into that subset), and runs only in its own workflow
// (.github/workflows/mcpx-realregistry.yml).
//
// Oracle: the official MCP Registry's live catalogue at
// registry.DefaultURL. The assertions are on shape, not on any one
// entry's continued existence — names and versions are non-empty, the
// result set is non-empty, and the stub's marker entry never appears —
// so a registry-side catalogue change does not break the leg, while a
// client that silently fell back to the stub, or parsed nothing, does.
func TestLiveRegistrySearchReachesTheOfficialRegistry(t *testing.T) {
	e := newEnv(t, oneServer)
	// Appended after newEnv's stub override: os/exec keeps the last
	// value for a duplicated key, so this is the URL the CLI and the
	// daemon actually use (the same override shape as withRegistry).
	e.envVars = append(e.envVars, "MCPX_REGISTRY_URL="+registry.DefaultURL)

	out := e.run("--json", "registry", "search", "time", "--limit", "3")
	var doc struct {
		Servers []map[string]any `json:"servers"`
	}
	if err := json.Unmarshal([]byte(jsonOf(t, out)), &doc); err != nil {
		t.Fatalf("live registry search output is not the documented JSON shape: %v\n%s", err, out)
	}
	if len(doc.Servers) == 0 {
		t.Fatalf("the official registry returned no servers for a broad name search; the client reached something that is not the live catalogue:\n%s", out)
	}
	for _, entry := range doc.Servers {
		// The CLI emits each result as the server object itself; the
		// registry API's wrapped {server: ...} envelope is unwrapped
		// before printing (firsthand from run 47190846412's failure
		// output, where every entry carried name/version at top level
		// and none carried a "server" key). Accept either shape so the
		// leg asserts on the catalogue, not on the envelope.
		server, _ := entry["server"].(map[string]any)
		if server == nil {
			server = entry
		}
		name, _ := server["name"].(string)
		version, _ := server["version"].(string)
		if strings.TrimSpace(name) == "" || strings.TrimSpace(version) == "" {
			t.Errorf("live registry entry without a name and version: %v", entry)
		}
		if name == "io.example/demo" {
			t.Errorf("the stub registry's marker entry came back; the override to %s did not take effect", registry.DefaultURL)
		}
	}
}
