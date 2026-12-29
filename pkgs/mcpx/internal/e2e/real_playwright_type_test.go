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

// TestRealPlaywrightType proves that the pinned browser tool can type into a
// real editable control and that the resulting page state is visible through
// a subsequent accessibility snapshot. The oracle is the page's greeting,
// rendered only after its input event receives the typed value.
func TestRealPlaywrightType(t *testing.T) {
	playwright := testsupport.RealServer(t, "playwright-mcp")
	page := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		fmt.Fprint(w, `<!doctype html><label for="name">Name</label><input id="name"><p id="greeting">Waiting</p><script>document.querySelector('#name').addEventListener('input', event => { document.querySelector('#greeting').textContent = 'Hello ' + event.target.value })</script>`)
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
const target = snapshot.match(/textbox \\?"Name\\?".*?\[ref=(e\d+)\]/);
if (!target) throw new Error("Name textbox missing from accessibility snapshot: " + snapshot);
await browser.browser_type({ element: "Name textbox", target: target[1], text: "Ada Lovelace", submit: false });
const after = await browser.browser_snapshot({});
console.log("SNAPSHOT " + JSON.stringify(after));`, page.URL)
	out, err := e.try("exec", "--session", "browser-type", script)
	if err != nil {
		t.Fatalf("type into a real page textbox: %v\n%s", err, out)
	}
	if !strings.Contains(out, "Hello Ada Lovelace") {
		t.Fatalf("browser snapshot did not observe the page update after typing:\n%s", out)
	}
}
