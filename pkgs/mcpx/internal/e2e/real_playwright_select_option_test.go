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

// TestRealPlaywrightSelectOption proves that the pinned browser tool can
// select a dropdown option and that the resulting page state is visible in a
// subsequent accessibility snapshot. The page's change-event output is the
// oracle; the test does not trust the tool response as evidence of selection.
func TestRealPlaywrightSelectOption(t *testing.T) {
	playwright := testsupport.RealServer(t, "playwright-mcp")
	page := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		fmt.Fprint(w, `<!doctype html>
<label for="color">Color</label>
<select id="color">
  <option value="red">Red</option>
  <option value="blue">Blue</option>
</select>
<p id="selection">Selected color: red</p>
<script>
document.querySelector('#color').addEventListener('change', event => {
  document.querySelector('#selection').textContent = 'Selected color: ' + event.target.value;
});
</script>`)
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
const beforeSnapshot = typeof before === "string" ? before : JSON.stringify(before);
if (!beforeSnapshot.includes("Selected color: red")) {
  throw new Error("fixture did not start with the red option selected: " + beforeSnapshot);
}
const target = beforeSnapshot.match(/combobox \\?"Color\\?".*?\[ref=(e\d+)\]/);
if (!target) throw new Error("Color dropdown missing from accessibility snapshot: " + beforeSnapshot);
await browser.browser_select_option({ element: "Color dropdown", target: target[1], values: ["blue"] });
const after = await browser.browser_snapshot({});
const afterSnapshot = typeof after === "string" ? after : JSON.stringify(after);
if (!afterSnapshot.includes("Selected color: blue")) {
  throw new Error("page did not observe the selected blue option: " + afterSnapshot);
}
console.log("SNAPSHOT " + JSON.stringify(after));`, page.URL)
	out, err := e.try("exec", "--session", "browser-select-option", script)
	if err != nil {
		t.Fatalf("select an option with the real browser tool: %v\n%s", err, out)
	}
	if !strings.Contains(out, "Selected color: blue") {
		t.Fatalf("browser snapshot did not observe the change-event result:\n%s", out)
	}
}
