package e2e_test

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os/exec"
	"strings"
	"testing"
	"time"
)

// The stdio probe named by the Claude Code adapter record (#1861,
// docs/adapters/claude-code.md "Next implementation slice"): a harness
// that only supports MCP servers launches one `mcpx serve --transport
// stdio` process per session, so two concurrent harness sessions are two
// serve processes against one daemon. The record's expected baseline is
// that each process carries its own per-process identity (mcp-<pid>), so
// a session-scoped upstream is one instance per process and the sessions
// never see each other's state. This probe is the harness-free form of
// that check: no Claude Code, just two real serve processes over stdio
// pipes against the real binary and a session-scoped fakemcp, the same
// fixture and oracle (fakemcp's open/state) as the HTTP identity probe
// in conflicts2_test.go.
//
// Oracle: fakemcp's `state` reply names the upstream pid that answered
// and every value that instance has seen; isolation means each client
// sees only its own value, through a different upstream pid, while both
// serve processes are alive at once.

// stdioClient is one running `mcpx serve` process spoken to over its
// stdio pair, the way a harness's MCP client speaks to it.
type stdioClient struct {
	cmd     *exec.Cmd
	stdin   interface{ Write([]byte) (int, error) }
	replies chan map[string]any
}

func startStdioClient(t *testing.T, e *env) *stdioClient {
	t.Helper()
	cmd := exec.Command(e.mcpx, "serve")
	cmd.Dir = e.dir
	cmd.Env = e.envVars
	stdin, err := cmd.StdinPipe()
	if err != nil {
		t.Fatal(err)
	}
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	c := &stdioClient{cmd: cmd, stdin: stdin, replies: make(chan map[string]any, 64)}
	go func() {
		sc := bufio.NewScanner(stdout)
		sc.Buffer(make([]byte, 0, 64*1024), 4*1024*1024)
		for sc.Scan() {
			var f map[string]any
			if json.Unmarshal(sc.Bytes(), &f) == nil {
				c.replies <- f
			}
		}
		close(c.replies)
	}()
	t.Cleanup(func() {
		_ = cmd.Process.Kill()
		_ = cmd.Wait()
	})
	return c
}

// call sends one request frame and waits for its reply by id. Server
// notifications and requests (elicitation and friends) are not expected
// on this path and fail the probe loudly rather than being swallowed.
func (c *stdioClient) call(t *testing.T, frame map[string]any) map[string]any {
	t.Helper()
	b, _ := json.Marshal(frame)
	if _, err := c.stdin.Write(append(b, '\n')); err != nil {
		t.Fatalf("write to serve pid %d: %v", c.cmd.Process.Pid, err)
	}
	want := fmt.Sprint(frame["id"])
	deadline := time.After(60 * time.Second)
	for {
		select {
		case f, ok := <-c.replies:
			if !ok {
				t.Fatalf("serve pid %d closed stdout waiting for id %s", c.cmd.Process.Pid, want)
			}
			if f["method"] != nil {
				t.Fatalf("serve pid %d sent an unexpected request/notification while waiting for id %s: %s",
					c.cmd.Process.Pid, want, dumpJSON(t, f))
			}
			if fmt.Sprint(f["id"]) == want {
				if f["error"] != nil {
					t.Fatalf("serve pid %d answered id %s with an error: %s", c.cmd.Process.Pid, want, dumpJSON(t, f))
				}
				return f
			}
		case <-deadline:
			t.Fatalf("serve pid %d never answered id %s", c.cmd.Process.Pid, want)
		}
	}
}

// discover runs the handshake a harness performs on connect and returns
// the tool names the server offers.
func (c *stdioClient) discover(t *testing.T) []string {
	t.Helper()
	c.call(t, stdioInit)
	res := c.call(t, rpc(2, "tools/list", map[string]any{}))
	result, _ := res["result"].(map[string]any)
	tools, _ := result["tools"].([]any)
	names := make([]string, 0, len(tools))
	for _, tl := range tools {
		m, _ := tl.(map[string]any)
		if n, _ := m["name"].(string); n != "" {
			names = append(names, n)
		}
	}
	return names
}

func (c *stdioClient) callDemo(t *testing.T, id int, tool string, args map[string]any) string {
	t.Helper()
	res := c.call(t, mcpCall(id, tool, args, nil))
	result, _ := res["result"].(map[string]any)
	content, _ := result["content"].([]any)
	if len(content) == 0 {
		t.Fatalf("serve pid %d: no content calling %s:\n%s", c.cmd.Process.Pid, tool, dumpJSON(t, res))
	}
	first, _ := content[0].(map[string]any)
	text, _ := first["text"].(string)
	return text
}

func TestStdioProbeTwoSessionsDoNotShareScopedInstances(t *testing.T) {
	// https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#stdio
	t.Run("2025-11-25/transport/stdio-clients-do-not-share-scoped-instances", func(t *testing.T) {
		e := newEnv(t, `{"mcpServers":{"demo":{"command":"FAKE",
			"mcpx":{"sharing":"exclusive","scope":"session","max":16}}}}`)
		e.run("refresh")

		// Two harness sessions, launched the way Claude Code launches a
		// stdio server: one process each, both alive at once.
		a := startStdioClient(t, e)
		b := startStdioClient(t, e)
		if a.cmd.Process.Pid == b.cmd.Process.Pid {
			t.Fatal("the two sessions are one process")
		}

		for _, c := range []*stdioClient{a, b} {
			names := c.discover(t)
			if !strings.Contains(strings.Join(names, ","), "mcpx_call") {
				t.Fatalf("serve pid %d offered no mcpx_call: %v", c.cmd.Process.Pid, names)
			}
		}

		// Interleaved calls while both processes are up: each session
		// writes to the session-scoped upstream, then reads its state.
		a.callDemo(t, 3, "open", map[string]any{"value": "from-A"})
		b.callDemo(t, 3, "open", map[string]any{"value": "from-B"})
		pidA, seenA := seenBy(t, a.callDemo(t, 4, "state", nil))
		pidB, seenB := seenBy(t, b.callDemo(t, 4, "state", nil))

		if strings.Join(seenA, ",") != "from-A" || strings.Join(seenB, ",") != "from-B" {
			t.Fatalf("two stdio sessions shared one instance: A saw %v, B saw %v", seenA, seenB)
		}
		if pidA == pidB {
			t.Fatalf("both stdio sessions reached upstream pid %d", pidA)
		}

		// The identity each serve process presents is its own
		// per-process session, mcp-<pid>: the daemon's pool shows one
		// instance keyed to each serve pid, and no shared key.
		st := e.run("--json", "status")
		for _, c := range []*stdioClient{a, b} {
			key := fmt.Sprintf("session:mcp-%d", c.cmd.Process.Pid)
			if !strings.Contains(st, key) {
				t.Fatalf("status has no instance keyed to %s:\n%s", key, st)
			}
		}
	})
}
