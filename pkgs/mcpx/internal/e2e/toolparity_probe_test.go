package e2e_test

import (
	"strings"
	"testing"
)

// Throwaway diagnostic for #13481 (lane 0156-W-D), variant 3: tools/list
// first (no adapters) — is the serve-first sequence alone enough to make
// the daemon's client snapshot cold for demo? Variant 4 (same test, second
// half): after a blocking mcpx call, is the client warm?
func TestProbeToolparityClient(t *testing.T) {
	e := newEnv(t, oneServer)

	listed := toolsList(t, e)
	t.Logf("tools/list has demo_echo: %v (n=%d)", contains(listed, "demo_echo"), len(listed))

	client := e.run("client")
	t.Logf("client after serve: demo eager=%v demo lazy=%v",
		strings.Contains(client, `"demo", "echo"`),
		strings.Contains(client, `export const demo = __lazyNamespace`))

	e.run("call", "demo.echo", `{"message":"warm"}`)
	client2 := e.run("client")
	t.Logf("client after call: demo eager=%v demo lazy=%v",
		strings.Contains(client2, `"demo", "echo"`),
		strings.Contains(client2, `export const demo = __lazyNamespace`))
	listed2 := toolsList(t, e)
	t.Logf("tools/list after call has demo_echo: %v (n=%d)", contains(listed2, "demo_echo"), len(listed2))
}

func contains(xs []string, want string) bool {
	for _, x := range xs {
		if x == want {
			return true
		}
	}
	return false
}
