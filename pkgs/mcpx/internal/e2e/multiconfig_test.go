package e2e_test

import (
	"encoding/json"
	"fmt"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// TestSeparateConfigsGetSeparateDaemons is the multi-repo case: two projects
// with different .mcpx.json files must not end up sharing one daemon, or the
// first project to run a command would decide which servers exist for both.
func TestSeparateConfigsGetSeparateDaemons(t *testing.T) {
	shared := t.TempDir()
	fake := newEnv(t, oneServer).fake

	mk := func(name, serverName string) *env {
		dir := filepath.Join(shared, name)
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		cfg := strings.ReplaceAll(`{"mcpServers":{"`+serverName+`":{"command":"FAKE"}}}`, "FAKE", fake)
		if err := os.WriteFile(filepath.Join(dir, ".mcpx.json"), []byte(cfg), 0o644); err != nil {
			t.Fatal(err)
		}
		e := newEnv(t, oneServer) // reuse the built binary and state layout
		e.dir = dir
		e.envVars = append(e.envVars, "MCPX_CONFIG="+filepath.Join(dir, ".mcpx.json"))
		return e
	}

	a := mk("proj-a", "alpha")
	b := mk("proj-b", "beta")

	outA := a.run("--json", "ls")
	outB := b.run("--json", "ls")

	nsOf := func(out string) []string {
		var v []struct {
			Namespace string `json:"namespace"`
		}
		if err := json.Unmarshal([]byte(out), &v); err != nil {
			t.Fatalf("bad json: %v\n%s", err, out)
		}
		var names []string
		for _, n := range v {
			names = append(names, n.Namespace)
		}
		return names
	}

	na, nb := nsOf(outA), nsOf(outB)
	if len(na) != 1 || na[0] != "alpha" {
		t.Fatalf("project a saw %v, want [alpha]", na)
	}
	if len(nb) != 1 || nb[0] != "beta" {
		t.Fatalf("project b saw %v, want [beta]: the two projects shared a daemon", nb)
	}
}

// Oracle: two config-keyed daemons must coexist even when a shared file
// reserves a fixed port for a managed daemon. Discovery and echo calls must
// stay isolated, and starting the second must not replace the first (#22020).
func TestAutostartConfigsDoNotCompeteForConfiguredPort(t *testing.T) {
	for _, shared := range []bool{false, true} {
		t.Run(fmt.Sprintf("shared-user-config=%t", shared), func(t *testing.T) {
			reserved, err := net.Listen("tcp", "127.0.0.1:0")
			if err != nil {
				t.Fatal(err)
			}
			reservedClosed := false
			defer func() {
				if !reservedClosed {
					if err := reserved.Close(); err != nil {
						t.Errorf("close reserved listener: %v", err)
					}
				}
			}()
			port := reserved.Addr().(*net.TCPAddr).Port
			a := newEnv(t, oneServer)
			b := newEnv(t, strings.ReplaceAll(oneServer, "demo", "other"))
			// Share the registry/state root just like sibling worktrees on a
			// real seat; cleanup remains confined to this test's state root.
			b.setenv("MCPX_STATE_DIR="+filepath.Join(a.dir, "state"), "MCPX_CACHE_DIR="+filepath.Join(a.dir, "cache"))
			for _, e := range []*env{a, b} {
				if shared {
					// Exercise real upward/user discovery, not MCPX_CONFIG's
					// deliberate single-file bypass.
					e.setenv("MCPX_CONFIG=", "HOME="+filepath.Join(a.dir, "home"))
				} else {
					e.writeConfig(t, fmt.Sprintf(`{"daemon":{"port":%d},"mcpServers":{"demo":{"command":"%s"}}}`, port, e.fake))
				}
			}
			if !shared {
				b.writeConfig(t, fmt.Sprintf(`{"daemon":{"port":%d},"mcpServers":{"other":{"command":"%s"}}}`, port, b.fake))
			} else {
				path := filepath.Join(a.dir, "home", ".config", "mcpx", "config.json")
				if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(path, []byte(fmt.Sprintf(`{"daemon":{"port":%d}}`, port)), 0o644); err != nil {
					t.Fatal(err)
				}
			}
			check := func(e *env, own, other string) {
				t.Helper()
				out := e.run("--json", "ls")
				if !strings.Contains(out, `"`+own+`"`) || strings.Contains(out, `"`+other+`"`) {
					t.Fatalf("discovery crossed config identities: %s", out)
				}
				if out := e.run("call", own+".echo", `{"message":"isolated"}`); !strings.Contains(out, "isolated") {
					t.Fatalf("echo failed: %s", out)
				}
			}
			if shared {
				// The first daemon owns the managed fixed port. Only its
				// sibling's inherited file setting should become ephemeral.
				if err := reserved.Close(); err != nil {
					t.Fatalf("close reserved listener before managed daemon starts: %v", err)
				}
				reservedClosed = true
				a.setenv(fmt.Sprintf("MCPX_DAEMON_PORT=%d", port))
			}
			check(a, "demo", "other")
			first := liveDaemons(a.dir)
			if len(first) != 1 {
				t.Fatalf("want one first daemon, got %v", first)
			}
			check(b, "other", "demo")
			check(a, "demo", "other")
			now := liveDaemons(a.dir)
			if len(now) != 2 {
				t.Fatalf("want two live config-keyed daemon records: %v", now)
			}
			found := false
			for _, info := range now {
				found = found || info.PID == first[0].PID
			}
			if !found || now[0].PID == now[1].PID || now[0].Socket == now[1].Socket {
				t.Fatalf("second config replaced or shared the first daemon: before %v, after %v", first, now)
			}
			if endpointOf(t, a) == endpointOf(t, b) {
				t.Fatal("config-keyed daemons share an endpoint")
			}
		})
	}
}

// Oracle: an explicitly requested environment port is strict, not a hint.
// An occupied port must fail without stopping or stealing its listener.
func TestAutostartExplicitPortCollisionIsStrict(t *testing.T) {
	server := newEnv(t, oneServer)
	server.run("ls")
	endpoint := endpointOf(t, server)
	port := strings.TrimPrefix(endpoint, "http://127.0.0.1:")
	tests := []struct {
		name string
		env  string
		args []string
	}{
		{"environment", "MCPX_DAEMON_PORT=" + port, []string{"ls"}},
		{"foreground-file", "", []string{"daemon"}},
	}
	for _, flag := range []string{"--port", "-port", "--daemon-port", "-daemon-port"} {
		for _, separator := range []string{",", "="} {
			tests = append(tests, struct {
				name string
				env  string
				args []string
			}{flag + separator, "MCPX_AUTOSTART_ARGS=daemon,--detached," + flag + separator + port, []string{"ls"}})
		}
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			e := newEnv(t, oneServer)
			e.writeConfig(t, fmt.Sprintf(`{"daemon":{"port":%s},"mcpServers":{"demo":{"command":"%s"}}}`, port, e.fake))
			if tt.env != "" {
				e.setenv(tt.env)
			}
			if out, err := e.try(tt.args...); err == nil || !strings.Contains(out, "address already in use") {
				t.Fatalf("explicit occupied port must fail, got %v: %s", err, out)
			}
		})
	}
	resp, err := http.Get(endpoint + "/v1/health")
	if err != nil {
		t.Fatal(err)
	}
	defer func() {
		if err := resp.Body.Close(); err != nil {
			t.Errorf("close daemon health response body: %v", err)
		}
	}()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("first daemon no longer healthy: %s", resp.Status)
	}
}

// TestEditingConfigTakesEffect guards against the stale-daemon trap: after
// changing .mcpx.json the next command must reflect the change.
func TestEditingConfigTakesEffect(t *testing.T) {
	e := newEnv(t, oneServer)
	if out := e.run("--json", "ls"); !strings.Contains(out, `"demo"`) {
		t.Fatalf("initial namespace missing:\n%s", out)
	}

	updated := strings.ReplaceAll(
		`{"mcpServers":{"renamed":{"command":"FAKE"}}}`, "FAKE", e.fake)
	if err := os.WriteFile(filepath.Join(e.dir, ".mcpx.json"), []byte(updated), 0o644); err != nil {
		t.Fatal(err)
	}

	out := e.run("--json", "ls")
	if !strings.Contains(out, `"renamed"`) {
		t.Fatalf("config edit was not picked up:\n%s", out)
	}
	if strings.Contains(out, `"demo"`) {
		t.Fatalf("stale daemon still serving the old config:\n%s", out)
	}
}

func TestDaemonsCommandListsRunningDaemons(t *testing.T) {
	e := newEnv(t, oneServer)
	e.run("ls")
	out := e.run("--json", "daemons")
	var rows []struct {
		Running bool   `json:"running"`
		Config  string `json:"config"`
	}
	if err := json.Unmarshal([]byte(out), &rows); err != nil {
		t.Fatalf("bad json: %v\n%s", err, out)
	}
	found := false
	for _, r := range rows {
		if r.Running && strings.HasSuffix(r.Config, ".mcpx.json") {
			found = true
		}
	}
	if !found {
		t.Fatalf("running daemon not listed:\n%s", out)
	}
}

func TestStopAllShutsEverythingDown(t *testing.T) {
	e := newEnv(t, oneServer)
	e.run("ls")
	out := e.run("stop", "--all")
	if !strings.Contains(out, "stopped daemon") {
		t.Fatalf("stop --all reported nothing:\n%s", out)
	}
	if got := e.run("status"); !strings.Contains(got, "not running") {
		t.Fatalf("daemon survived stop --all:\n%s", got)
	}
}
