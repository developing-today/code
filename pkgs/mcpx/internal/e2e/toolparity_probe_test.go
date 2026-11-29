package e2e_test

import (
	"strings"
	"testing"
)

// Throwaway diagnostic for #13481 (lane 0156-W-D): what does the generated
// client actually contain for the demo namespace in the toolparity
// scenario, and is demo.echo callable from a script anyway?
func TestProbeToolparityClient(t *testing.T) {
	e := newEnv(t, oneServer)
	client := e.run("client")
	t.Logf("client bytes: %d", len(client))
	for _, line := range strings.Split(client, "\n") {
		if strings.Contains(line, "demo") || strings.Contains(line, "echo") {
			t.Logf("CLIENTLINE: %s", line)
		}
	}
	out, err := e.try("exec", `console.log(String(await demo.echo({ message: "probe" })));`)
	t.Logf("exec demo.echo: err=%v out=%s", err, out)
}
