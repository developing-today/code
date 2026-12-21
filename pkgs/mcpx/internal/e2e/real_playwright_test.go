//go:build realsoftware

package e2e_test

import (
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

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

// TestRealPlaywrightDragAndDrop proves a real Playwright MCP drag action
// changes page state. The oracle is the later browser accessibility snapshot,
// not the drag tool's response or text echoed by the test script.
func TestRealPlaywrightDragAndDrop(t *testing.T) {
	playwright := testsupport.RealServer(t, "playwright-mcp")
	pages := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		fmt.Fprint(w, `<!doctype html><title>Drag fixture</title>
<main>
  <div id="source" draggable="true">Move card</div>
  <div id="target">Awaiting drop</div>
</main>
<script>
const source = document.querySelector("#source");
const target = document.querySelector("#target");
source.addEventListener("dragstart", event => event.dataTransfer.setData("text/plain", source.id));
target.addEventListener("dragover", event => event.preventDefault());
target.addEventListener("drop", event => {
  event.preventDefault();
  target.textContent = "Dropped: " + event.dataTransfer.getData("text/plain");
});
</script>`)
	}))
	defer pages.Close()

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
const beforeText = typeof before === "string" ? before : (Array.isArray(before?.content) ? before.content.map(c => c.text ?? "").join("\n") : JSON.stringify(before));
console.log("BEFORE " + JSON.stringify(before));
const findRef = (label) => {
  for (const line of beforeText.split(/\r?\n|\\n/)) {
    if (!line.includes(label)) continue;
    const match = line.match(/\[ref=(e\d+)\]/);
    if (match) return match[1];
  }
  throw new Error(label + " missing from accessibility snapshot: " + beforeText);
};
const startRef = findRef("Move card");
const endRef = findRef("Awaiting drop");
await browser.browser_drag({ startElement: "Move card", startRef, endElement: "Drop target", endRef });
const after = await browser.browser_snapshot({});
console.log("AFTER " + JSON.stringify(after));`, pages.URL)
	out, err := e.try("exec", "--session", "browser-drag-drop", script)
	if err != nil {
		t.Fatalf("drag the source onto the target with the real Playwright server: %v\n%s", err, out)
	}
	if !strings.Contains(out, "Awaiting drop") {
		t.Fatalf("initial browser snapshot did not observe the drop target before the action:\n%s", out)
	}
	if !strings.Contains(out, "Dropped: source") {
		t.Fatalf("browser snapshot did not observe the real drag-and-drop result:\n%s", out)
	}
}

// TestRealPlaywrightBrowserProcessesDoNotSurviveStop records the real browser
// descendants owned by the Playwright MCP server, then proves mcpx stop reaps
// those exact processes. Looking only at the daemon or MCP server PID would
// miss a Chromium child that was orphaned during server teardown.
func TestRealPlaywrightBrowserProcessesDoNotSurviveStop(t *testing.T) {
	if _, err := os.Stat("/proc/self/stat"); err != nil {
		t.Skip("process-tree oracle requires Linux /proc")
	}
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
      "mcpx": {"sharing":"exclusive", "scope":"session", "max":1}
    }
  }
}`, playwright)
	e := newEnv(t, cfg)
	e.run("ls")
	const marker = "browser-process-lifetime"
	script := fmt.Sprintf(`await browser.browser_navigate({ url: %q });
const snapshot = await browser.browser_snapshot({});
console.log("SNAPSHOT " + JSON.stringify(snapshot));`, pages.URL+"/"+marker)
	out, err := e.try("exec", "--session", "browser-process-lifetime", script)
	if err != nil {
		t.Fatalf("open a real Chromium page: %v\n%s", err, out)
	}
	if !strings.Contains(out, marker) {
		t.Fatalf("browser snapshot did not observe the test page:\n%s", out)
	}

	serverPID := e.daemonState(t).childOf("browser")
	if serverPID <= 0 {
		t.Fatal("mcpx status reported no browser server PID; process-leak check would prove nothing")
	}
	observed, err := processDescendants(serverPID)
	if err != nil {
		t.Fatalf("snapshot browser server %d process tree: %v", serverPID, err)
	}
	var browserProcesses []processSnapshot
	for _, process := range observed {
		cmdline := strings.ToLower(process.cmdline)
		if strings.Contains(cmdline, "chrome") || strings.Contains(cmdline, "chromium") {
			browserProcesses = append(browserProcesses, process)
		}
	}
	if len(browserProcesses) == 0 {
		t.Fatalf("no Chromium process was observed under browser server %d; this test did not exercise the leak path (tree: %+v)", serverPID, observed)
	}
	// A failing assertion must not leave the browser running on the test
	// runner. Compare start times before cleanup so a recycled PID is untouched.
	t.Cleanup(func() {
		for _, process := range browserProcesses {
			if sameLiveProcess(process) {
				if p, err := os.FindProcess(process.pid); err == nil {
					_ = p.Kill()
				}
			}
		}
	})

	e.run("stop")
	deadline := time.Now().Add(10 * time.Second)
	for {
		var survivors []processSnapshot
		for _, process := range observed {
			if sameLiveProcess(process) {
				survivors = append(survivors, process)
			}
		}
		if len(survivors) == 0 {
			return
		}
		if time.Now().After(deadline) {
			t.Fatalf("Playwright server or browser processes survived `mcpx stop`: %+v", survivors)
		}
		time.Sleep(100 * time.Millisecond)
	}
}

type processSnapshot struct {
	pid     int
	started string
	state   string
	cmdline string
}

func processDescendants(root int) ([]processSnapshot, error) {
	entries, err := os.ReadDir("/proc")
	if err != nil {
		return nil, err
	}
	children := make(map[int][]processSnapshot)
	var rootProcess processSnapshot
	for _, entry := range entries {
		if !entry.IsDir() {
			continue
		}
		pid, err := strconv.Atoi(entry.Name())
		if err != nil {
			continue
		}
		process, parent, ok := readProcessSnapshot(pid)
		if !ok {
			continue
		}
		if pid == root {
			rootProcess = process
		}
		children[parent] = append(children[parent], process)
	}
	if rootProcess.pid == 0 {
		return nil, fmt.Errorf("root process %d is not present in /proc", root)
	}
	descendants := []processSnapshot{rootProcess}
	seen := map[int]bool{root: true}
	pending := []int{root}
	for len(pending) > 0 {
		parent := pending[0]
		pending = pending[1:]
		for _, child := range children[parent] {
			if seen[child.pid] {
				continue
			}
			seen[child.pid] = true
			descendants = append(descendants, child)
			pending = append(pending, child.pid)
		}
	}
	return descendants, nil
}

func readProcessSnapshot(pid int) (processSnapshot, int, bool) {
	stat, err := os.ReadFile(fmt.Sprintf("/proc/%d/stat", pid))
	if err != nil {
		return processSnapshot{}, 0, false
	}
	fields := strings.Fields(string(stat)[strings.LastIndexByte(string(stat), ')')+1:])
	if len(fields) <= 19 {
		return processSnapshot{}, 0, false
	}
	parent, err := strconv.Atoi(fields[1])
	if err != nil {
		return processSnapshot{}, 0, false
	}
	cmdline, _ := os.ReadFile(fmt.Sprintf("/proc/%d/cmdline", pid))
	return processSnapshot{
		pid:     pid,
		started: fields[19],
		state:   fields[0],
		cmdline: strings.ReplaceAll(string(cmdline), "\x00", " "),
	}, parent, true
}

func sameLiveProcess(want processSnapshot) bool {
	got, _, ok := readProcessSnapshot(want.pid)
	return ok && got.started == want.started && got.state != "Z"
}
