//go:build realsoftware

package e2e_test

import (
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/testsupport"
)

// TestRealPlaywrightConsoleMessages asks the pinned real browser server for
// console output from a loopback page. The oracle is the page message returned
// by browser_console_messages, not text echoed by the test script.
func TestRealPlaywrightConsoleMessages(t *testing.T) {
	const marker = "mcpx-playwright-console-oracle"
	playwright := testsupport.RealServer(t, "playwright-mcp")
	page := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		fmt.Fprintf(w, `<!doctype html><title>console oracle</title><script>console.info(%q)</script><main>loaded</main>`, marker)
	}))
	defer page.Close()

	cfg := fmt.Sprintf(`{
  "mcpServers": {
    "browser": {
      "command": %q,
      "args": ["--headless"],
      "mcpx": {"sharing":"exclusive", "scope":"session", "max":1}
    }
  }
}`, playwright)
	e := newEnv(t, cfg)
	e.run("ls")

	script := fmt.Sprintf(`await browser.browser_navigate({ url: %q });
const messages = await browser.browser_console_messages({ level: "info", all: true });
console.log("CONSOLE_MESSAGES " + JSON.stringify(messages));`, page.URL)
	out, err := e.try("exec", "--session", "browser-console", script)
	if err != nil {
		t.Fatalf("read the real page console: %v\n%s", err, out)
	}
	if !strings.Contains(out, marker) {
		t.Fatalf("browser_console_messages did not return the page console marker %q:\n%s", marker, out)
	}
}
