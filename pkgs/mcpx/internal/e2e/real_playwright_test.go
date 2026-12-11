//go:build realsoftware

package e2e_test

import (
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/testsupport"
)

// TestRealPlaywrightSessionIsolation runs concurrent browser tools through
// one mcpx daemon. The server and its Chromium build are pinned together by
// the separate #1990 browser-server derivation; each mcpx session must see
// its own page marker and not the other session's tab.
func TestRealPlaywrightSessionIsolation(t *testing.T) {
	playwright := testsupport.RealServer(t, "playwright-mcp")
	pages := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		fmt.Fprintf(w, "<!doctype html><title>%s</title><main>%s</main>", r.URL.Path, strings.TrimPrefix(r.URL.Path, "/"))
	}))
	defer pages.Close()

	cfg := fmt.Sprintf(`{
  "mcpServers": {
    "browser": {
      "command": %q,
      "args": ["--headless"],
      "mcpx": {"sharing":"exclusive", "scope":"session", "max":2}
    }
  }
}`, playwright)
	e := newEnv(t, cfg)
	e.run("ls")

	const sessions = 2
	outputs := make([]string, sessions)
	errs := make([]error, sessions)
	var wg sync.WaitGroup
	for i := 0; i < sessions; i++ {
		i := i
		wg.Add(1)
		go func() {
			defer wg.Done()
			marker := fmt.Sprintf("tab-marker-%d", i)
			script := fmt.Sprintf(`await browser.browser_navigate({ url: %q });
const snapshot = await browser.browser_snapshot({});
// Emit only the observed browser snapshot: echoing marker or navigate's
// returned URL would let the assertion pass without proving page isolation.
console.log("SNAPSHOT " + JSON.stringify(snapshot));`, pages.URL+"/"+marker)
			outputs[i], errs[i] = e.try("exec", "--session", fmt.Sprintf("browser-session-%d", i), script)
		}()
	}
	wg.Wait()

	for i, out := range outputs {
		if errs[i] != nil {
			t.Fatalf("session %d failed: %v\n%s", i, errs[i], out)
		}
		own := fmt.Sprintf("tab-marker-%d", i)
		other := fmt.Sprintf("tab-marker-%d", 1-i)
		if !strings.Contains(out, own) {
			t.Errorf("session %d snapshot lost its own page marker %q:\n%s", i, own, out)
		}
		if strings.Contains(out, other) {
			t.Errorf("session %d snapshot leaked the other session's tab marker %q:\n%s", i, other, out)
		}
	}
}
