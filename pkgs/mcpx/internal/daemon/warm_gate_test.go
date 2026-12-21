package daemon

import (
	"context"
	"encoding/json"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

func warmGateSet(t *testing.T, warm string) *settings.Set {
	t.Helper()
	sch, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatal(err)
	}
	return settings.NewSet(sch).WithOverrides(map[string]string{"daemon.warm": warm}, "test")
}

// Oracle: daemon.warm=false means no unbidden schema reads -- the
// opportunistic warmIfCold behind the enumeration routes must leave every
// server unread, while daemon.warm=true keeps the cold-catalog rescue.
// Regression test for #13481 (TestDaemonWarmReadsTheServersAtStartupFromTheEnvironment).
func TestWarmIfColdRespectsDaemonWarm(t *testing.T) {
	upstream := newEchoUpstream(t, "fixture", []mcpclient.Tool{{Name: "echo", InputSchema: json.RawMessage(`{"type":"object"}`)}})
	r := scriptRegistry(t, map[string]*config.Server{"cold": {Name: "cold", URL: upstream.URL}})
	t.Cleanup(r.Close)
	pool, ok := r.Pool("cold")
	if !ok {
		t.Fatal("pool cold missing")
	}

	off := &Server{reg: r, set: warmGateSet(t, "false")}
	off.warmIfCold(context.Background())
	if _, _, at := pool.CachedSchemas(); !at.IsZero() {
		t.Fatal("daemon.warm=false: warmIfCold read schemas anyway")
	}

	on := &Server{reg: r, set: warmGateSet(t, "true")}
	on.warmIfCold(context.Background())
	if _, _, at := pool.CachedSchemas(); at.IsZero() {
		t.Fatal("daemon.warm=true: warmIfCold should read schemas when cold")
	}
}
