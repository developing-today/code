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

// TestRealPlaywrightPressKey proves that the pinned browser tool sends a real
// keyboard event to the focused page. The oracle is the submitted state in a
// subsequent browser accessibility snapshot; the test script does not emit
// the expected state itself.
func TestRealPlaywrightPressKey(t *testing.T) {
	playwright := testsupport.RealServer(t, "playwright-mcp")
	page := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		fmt.Fprint(w, `<!doctype html><form onsubmit="event.preventDefault(); document.querySelector('[role=status]').textContent='Submitted'"><label for="command">Command</label><input id="command" autofocus value="send"><button type="submit">Submit</button></form><p role="status">Waiting</p>`)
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
const beforeText = typeof before === "string" ? before : JSON.stringify(before);
if (beforeText.includes("Submitted")) throw new Error("form was submitted before the key event");
await browser.browser_press_key({ key: "Enter" });
const snapshot = await browser.browser_snapshot({});
console.log("SNAPSHOT " + JSON.stringify(snapshot));`, page.URL)
	out, err := e.try("exec", "--session", "browser-press-key", script)
	if err != nil {
		t.Fatalf("press Enter in the real page form: %v\n%s", err, out)
	}
	if !strings.Contains(out, "Submitted") {
		t.Fatalf("browser snapshot did not observe form submission after the key event:\n%s", out)
	}
}
