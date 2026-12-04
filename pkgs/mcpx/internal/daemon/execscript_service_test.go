package daemon

import (
	"context"
	"io"
	"log"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/runner"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

// #19608: Server.execScript must run daemon-owned recipes through the
// shared ExecService boundary (the one POST /v1/exec crosses) instead
// of calling the runner directly, while preserving the internal
// caller's session, endpoint, timeout and ExecResult contract.
//
// The oracle is what the script itself observes and what execScript
// hands back. MCPX_RUN is minted only by the exec service (scriptEnv
// in internal/execsvc); the direct runner call this replaced never
// set it, so a script that can see a run id crossed the service
// boundary. MCPX_SESSION is the caller's own session, which the
// daemon's assembly sets and the service must not override.
//
// The runtime is a real one, as in internal/execsvc's run tests:
// skipping rather than failing keeps the suite honest on a machine
// that has none.
func execScriptServer(t *testing.T, runTimeout time.Duration) *Server {
	t.Helper()
	if _, err := runner.Resolve("auto", "", runner.Setup{}); err != nil {
		t.Skip("no JavaScript runtime:", err)
	}
	sch, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatal(err)
	}
	state := t.TempDir()
	return &Server{
		logger:   log.New(io.Discard, "", 0),
		reg:      &Registry{},
		set:      settings.NewSet(sch),
		paths:    Paths{State: state, Cache: t.TempDir(), Socket: filepath.Join(state, "mcpx.sock")},
		endpoint: "http://127.0.0.1:0",
		consumer: &consumerState{policy: ConsumerPolicy{RunTimeout: runTimeout}},
	}
}

func TestExecScriptRunsThroughExecService(t *testing.T) {
	s := execScriptServer(t, time.Minute)
	src := `
const e = globalThis.process?.env ?? globalThis.Deno?.env;
const get = (k) => (typeof e?.get === "function" ? e.get(k) : e?.[k]) ?? "";
console.log("session=" + get("MCPX_SESSION") + " run=" + (get("MCPX_RUN") ? "set" : "unset") + " endpoint=" + (get("MCPX_ENDPOINT") ? "set" : "unset"));
`
	res, err := s.execScript(context.Background(), src, "sess-19608")
	if err != nil {
		t.Fatalf("execScript: %v", err)
	}
	if res.Error != "" || res.ExitCode != 0 {
		t.Fatalf("a clean recipe run must come back clean: %+v", res)
	}
	for _, want := range []string{"session=sess-19608", "run=set", "endpoint=set"} {
		if !strings.Contains(res.Stdout, want) {
			t.Errorf("script did not observe %q through the service; stdout: %q", want, res.Stdout)
		}
	}
}

func TestExecScriptFailureKeepsExecResultContract(t *testing.T) {
	s := execScriptServer(t, time.Minute)
	res, err := s.execScript(context.Background(),
		`console.error("recipe blew up"); throw new Error("boom");`, "sess-19608")
	if err != nil {
		t.Fatalf("a failed run is folded into the result, not a Go error: %v", err)
	}
	if res.ExitCode == 0 {
		t.Errorf("a throwing recipe must report a non-zero exit code: %+v", res)
	}
	if res.Error == "" {
		t.Errorf("a throwing recipe must report its error: %+v", res)
	}
	if !strings.Contains(res.Stderr, "recipe blew up") {
		t.Errorf("the script's plain stderr must survive in the result; stderr: %q", res.Stderr)
	}
}

func TestExecScriptHonoursConsumerRunTimeout(t *testing.T) {
	s := execScriptServer(t, 5*time.Second)
	start := time.Now()
	res, err := s.execScript(context.Background(),
		`await new Promise((r) => setTimeout(r, 120000));`, "sess-19608")
	if err != nil {
		t.Fatalf("a timed-out run is folded into the result, not a Go error: %v", err)
	}
	if elapsed := time.Since(start); elapsed > 60*time.Second {
		t.Fatalf("the consumer policy timeout did not bound the run: %s", elapsed)
	}
	if res.Error == "" {
		t.Errorf("a timed-out recipe must report its error: %+v", res)
	}
}
