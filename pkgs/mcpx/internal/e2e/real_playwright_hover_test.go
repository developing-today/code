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

// TestRealPlaywrightHover observes the state change caused by a real hover
// action through the flake-pinned Playwright MCP server. The assertion uses
// only the browser's post-action accessibility snapshot.
func TestRealPlaywrightHover(t *testing.T) {
	playwright := testsupport.RealServer(t, "playwright-mcp")
	page := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		fmt.Fprint(w, `<!doctype html><button id="hover-target" onmouseenter="document.querySelector('main').textContent='hovered'">Hover target</button><main>ready</main>`)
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
const before = await browser.browser_snapshot({});
const snapshot = typeof before === "string" ? before : JSON.stringify(before);
const target = snapshot.match(/button \\?"Hover target\\?".*?\[ref=(e\d+)\]/);
if (!target) throw new Error("hover target missing from accessibility snapshot: " + snapshot);
await browser.browser_hover({ element: "Hover target button", target: target[1] });
const after = await browser.browser_snapshot({});
console.log("SNAPSHOT " + JSON.stringify(after));`, page.URL)
	out, err := e.try("exec", "--session", "browser-hover", script)
	if err != nil {
		t.Fatalf("hover a real page button: %v\n%s", err, out)
	}
	if !strings.Contains(out, "hovered") {
		t.Fatalf("post-hover browser snapshot did not observe the hover state:\n%s", out)
	}
}
