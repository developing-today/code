package e2e_test

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

// Throwaway diagnostic for #13481 (lane 0156-W-D), variant 4: with the
// adapters spec configured (the failing scenario), poll tools/list and
// the generated client — do demo's tools ever arrive in either snapshot?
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

	for i := 0; i < 18; i++ {
		listed := toolsList(t, e)
		client := e.run("client")
		t.Logf("poll %d: list demo_echo=%v list greet_once=%v client demo eager=%v lazy=%v",
			i, contains(listed, "demo_echo"), contains(listed, "greet_once"),
			strings.Contains(client, `"demo", "echo"`),
			strings.Contains(client, `export const demo = __lazyNamespace`))
		if contains(listed, "demo_echo") && strings.Contains(client, `"demo", "echo"`) {
			return
		}
		time.Sleep(5 * time.Second)
	}
}

func contains(xs []string, want string) bool {
	for _, x := range xs {
		if x == want {
			return true
		}
	}
	return false
}
