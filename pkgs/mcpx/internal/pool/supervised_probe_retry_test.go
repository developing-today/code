package pool_test

import (
	"context"
	"os"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/pool"
	"github.com/developing-today/code/pkgs/mcpx/internal/testsupport"
)

// Regression for #16561 / #3016 (TestTheEraIsProbedOnceAndRememberedAcrossDaemonRestarts):
// a supervised legacy stdio server that exits on server/discover
// (ErrClosedDuringProbe) must revive cleanly on the legacy retry instead of
// re-attaching to the exited child's report-grace supervisor and failing with
// "child already exited".
func TestSupervisedLegacyExitOnDiscoverRecoversOnRetry(t *testing.T) {
	bin := testsupport.EraMCPBinary(t)
	stateDir, err := os.MkdirTemp("/tmp", "mcpx-probe-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := testsupport.StopSupervisors(stateDir); err != nil {
			t.Errorf("StopSupervisors(%s): %v", stateDir, err)
		}
		_ = os.RemoveAll(stateDir)
	})

	sup := true
	for i, name := range []string{"era-probe-1", "era-probe-2", "era-probe-3"} {
		cfg := &config.Config{
			MCPServers: map[string]*config.Server{
				name: {
					Name:    name,
					Command: bin,
					Env:     map[string]string{"ERAMCP_MODE": "legacy-exit"},
					Mcpx:    &config.Extras{Supervised: &sup},
				},
			},
		}
		resolved, err := cfg.Resolve(name)
		if err != nil {
			t.Fatalf("iter %d Resolve: %v", i, err)
		}
		p := pool.New(resolved)
		p.StateDir = stateDir
		p.Hooks = &pool.Hooks{ProbeTimeout: 500 * time.Millisecond}

		ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
		lease, err := p.Acquire(ctx, config.ResolvedScope{})
		if err != nil {
			cancel()
			t.Fatalf("iter %d Acquire(supervised legacy-exit): %v", i, err)
		}
		raw, err := lease.Client().CallTool(ctx, "hello", map[string]any{})
		era := lease.Client().Era
		lease.Release()
		p.Close()
		cancel()
		if err != nil {
			t.Fatalf("iter %d CallTool(hello): %v", i, err)
		}
		if !strings.Contains(string(raw), "hello from legacy-exit") {
			t.Fatalf("iter %d CallTool(hello) = %q, want hello from legacy-exit", i, string(raw))
		}
		if era != "legacy" {
			t.Fatalf("iter %d Era = %q, want legacy", i, era)
		}
	}
}
