package e2e_test

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// Throwaway diagnostic for #13481 (lane 0156-W-D): replicate
// TestEveryToolInToolsListIsReachableFromAScript up to its control check
// (adapters spec + toolsList first) and dump what the generated client
// actually contains for the demo namespace.
func TestProbeToolparityClient(t *testing.T) {
	e := newEnv(t, oneServer)
	spec := filepath.Join(e.dir, "adapters.json")
	if err := os.WriteFile(spec, []byte(`{"adapters":[{"name":"greet","command":"echo",
      "description":"say hello",
      "tools":[{"name":"once","description":"say it once","args":["hello"],
        "params":[{"name":"who","type":"string","required":true,"description":"whom to greet"}]}]}]}`), 0o644); err != nil {
		t.Fatal(err)
	}
	e.envVars = append(e.envVars, "MCPX_PATHS_ADAPTERS="+spec)

	listed := toolsList(t, e)
	t.Logf("tools/list: %v", listed)

	client := e.run("client")
	t.Logf("client bytes: %d", len(client))
	for _, line := range strings.Split(client, "\n") {
		if strings.Contains(line, "demo") || strings.Contains(line, "echo") || strings.Contains(line, "greet") {
			t.Logf("CLIENTLINE: %s", line)
		}
	}
}
