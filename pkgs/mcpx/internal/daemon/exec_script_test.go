package daemon

import (
	"context"
	"encoding/json"
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/runner"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

func execScriptTestServer(t *testing.T) *Server {
	t.Helper()
	if _, err := runner.Resolve("node", "", runner.Setup{}); err != nil {
		t.Skip("node runtime unavailable:", err)
	}
	schema, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatal(err)
	}
	set := settings.NewSet(schema)
	for key, value := range map[string]string{
		"script.runtime":        "node",
		"script.language":       "javascript",
		"exec.timeout":          "10s",
		"artifacts.enabled":     "false",
		"transport.bearerToken": "test-bearer",
	} {
		if err := set.SetRuntime(key, value); err != nil {
			t.Fatalf("set %s: %v", key, err)
		}
	}
	s := &Server{
		reg:      &Registry{},
		consumer: &consumerState{policy: defaultConsumerPolicy()},
		paths: Paths{
			State: t.TempDir(),
			Cache: t.TempDir(),
		},
		endpoint: "http://127.0.0.1:12345",
		set:      set,
		execSet:  set,
	}
	s.execSetOnce.Do(func() {})
	return s
}

func TestExecScriptUsesExecServiceAndPreservesCallerSessionAndResult(t *testing.T) {
	s := execScriptTestServer(t)
	script := `process.stdout.write(JSON.stringify({
	  session: process.env.MCPX_SESSION,
	  sessionId: process.env.MCPX_SESSION_ID,
	  runId: process.env.MCPX_RUN,
	  endpoint: process.env.MCPX_ENDPOINT,
	  bearer: process.env.MCPX_TRANSPORT_BEARER_TOKEN,
	  ephemeral: process.env.MCPX_EPHEMERAL,
	})); process.stderr.write("stderr-sentinel");`

	got, err := s.execScript(context.Background(), script, "caller-session")
	if err != nil {
		t.Fatalf("execScript: %v", err)
	}
	if got.ExitCode != 0 || got.Error != "" {
		t.Fatalf("execScript result = %+v", got)
	}
	if got.Stderr != "stderr-sentinel" {
		t.Fatalf("stderr = %q, want raw stderr", got.Stderr)
	}
	var env struct {
		Session   string `json:"session"`
		SessionID string `json:"sessionId"`
		RunID     string `json:"runId"`
		Endpoint  string `json:"endpoint"`
		Bearer    string `json:"bearer"`
		Ephemeral string `json:"ephemeral"`
	}
	if err := json.Unmarshal([]byte(got.Stdout), &env); err != nil {
		t.Fatalf("stdout %q is not the expected JSON result: %v", got.Stdout, err)
	}
	if env.Session != "caller-session" || env.SessionID != "caller-session" {
		t.Fatalf("caller session was not preserved: %+v", env)
	}
	if env.RunID == "" {
		t.Fatalf("MCPX_RUN is missing; execScript did not traverse ExecService: %+v", env)
	}
	if env.Endpoint != s.endpoint || env.Bearer != "test-bearer" || env.Ephemeral != "false" {
		t.Fatalf("ExecService context was not preserved: %+v", env)
	}
}

func TestExecScriptPreservesNonzeroExitAndStderr(t *testing.T) {
	s := execScriptTestServer(t)
	got, err := s.execScript(context.Background(), `process.stderr.write("script-failed"); process.exitCode = 7;`, "caller-session")
	if err != nil {
		t.Fatalf("execScript: %v", err)
	}
	if got.ExitCode != 7 {
		t.Fatalf("exit code = %d, want 7", got.ExitCode)
	}
	if !strings.Contains(got.Stderr, "script-failed") {
		t.Fatalf("stderr = %q, want script diagnostic", got.Stderr)
	}
	if got.Error != "" {
		t.Fatalf("non-zero script exit is carried by ExitCode/Stderr, not Error: %+v", got)
	}
}
