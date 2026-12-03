//go:build realsoftware

package e2e_test

import (
	"fmt"
	"net"
	"net/http"
	"os/exec"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/testsupport"
)

// Real streamable-HTTP transport leg (#1990 item 5): the real mcpx
// binary talking to a real, flake-pinned stdio server — the real
// mcp-server-time — through the real mcp-proxy, which wraps the stdio
// server and serves it over Streamable HTTP. Every other real leg
// drives its server over stdio (mcpx spawns the process itself); this
// is the only leg where mcpx's upstream is a `url` config block, so
// the HTTP client transport — discovery, tools/list and a tool call
// over the wire — is what is under test, against real software at
// both ends.
//
// mcp-proxy (sparfenyuk, pinned by the flake at 0.13.0 in the current
// nixpkgs pin) serves the wrapped server at /mcp (Streamable HTTP)
// and /sse on one port; this leg uses /mcp only. The wrapped server
// needs no network, and the proxy binds loopback, so the leg needs
// no internet — it belongs in the existing nightly, not the isolated
// registry job (#65).
func TestRealHTTPTransportViaMCPProxy(t *testing.T) {
	proxy := testsupport.RealServer(t, "mcp-proxy")
	timeServer := testsupport.RealServer(t, "mcp-server-time")

	port := freeLoopbackPort(t)
	url := fmt.Sprintf("http://127.0.0.1:%d/mcp", port)

	// mcp-proxy's server mode: the stdio command follows `--`; its own
	// flags come first. --pass-environment is not passed, so the child
	// gets only what mcp-proxy gives it by default — mcp-server-time
	// needs nothing.
	cmd := exec.Command(proxy, "--host", "127.0.0.1", "--port", fmt.Sprint(port), "--", timeServer)
	var proxyLog strings.Builder
	cmd.Stdout = &proxyLog
	cmd.Stderr = &proxyLog
	if err := cmd.Start(); err != nil {
		t.Fatalf("start mcp-proxy: %v", err)
	}
	t.Cleanup(func() {
		_ = cmd.Process.Kill()
		_ = cmd.Wait()
	})

	waitForProxy(t, url, &proxyLog)

	cfg := fmt.Sprintf(`{
  "mcpServers": {
    "timehttp": { "url": %q, "mcpx": { "sharing": "shared", "scope": "global", "description": "the real mcp-server-time behind the real mcp-proxy over streamable HTTP, pinned by the flake" } }
  }
}`, url)
	e := newEnv(t, cfg)

	out := e.run("ls")
	if !strings.Contains(out, "timehttp") {
		t.Fatalf("namespace missing from ls:\n%s", out)
	}
	out = e.run("types", "timehttp")
	for _, want := range []string{"get_current_time", "convert_time"} {
		if !strings.Contains(out, want) {
			t.Errorf("types output missing real tool %q served over HTTP:\n%s", want, out)
		}
	}
	out = e.run("call", "timehttp.get_current_time", `{"timezone":"UTC"}`)
	if !strings.Contains(out, "datetime") {
		t.Fatalf("get_current_time over streamable HTTP output wrong:\n%s", out)
	}
	out = e.run("call", "timehttp.convert_time", `{"source_timezone":"UTC","time":"12:00","target_timezone":"America/Chicago"}`)
	if !strings.Contains(out, "datetime") {
		t.Fatalf("convert_time over streamable HTTP output wrong:\n%s", out)
	}
}

// freeLoopbackPort reserves an ephemeral loopback port and releases
// it for mcp-proxy to bind. The release/re-bind race is the standard
// one for test fixtures that must name a port in a config file
// before the server starts; a lost race fails loudly at proxy start
// (waitForProxy reports the proxy's own log), not silently.
func freeLoopbackPort(t *testing.T) int {
	t.Helper()
	l, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = l.Close() }()
	return l.Addr().(*net.TCPAddr).Port
}

// waitForProxy polls the proxy's streamable-HTTP endpoint until it
// answers at the HTTP level (any status — the MCP session manager
// refuses a bare GET, which still proves the server is up) or the
// proxy exits / the deadline passes.
func waitForProxy(t *testing.T, url string, log *strings.Builder) {
	t.Helper()
	client := &http.Client{Timeout: 2 * time.Second}
	deadline := time.Now().Add(60 * time.Second)
	for time.Now().Before(deadline) {
		resp, err := client.Get(url)
		if err == nil {
			_ = resp.Body.Close()
			return
		}
		time.Sleep(250 * time.Millisecond)
	}
	t.Fatalf("mcp-proxy did not answer at %s within 60s; proxy log:\n%s", url, log.String())
}
