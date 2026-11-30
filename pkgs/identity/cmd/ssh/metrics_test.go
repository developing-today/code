package ssh

import (
	"testing"

	"charm.land/ssh"
	"github.com/prometheus/client_golang/prometheus"
)

// fakeSession implements only what sshMetricsMiddleware touches: Command().
// The embedded nil ssh.Session satisfies the rest of the interface; calling
// any other method would panic, which is the point — the middleware must not.
type fakeSession struct {
	ssh.Session
	command []string
}

func (f fakeSession) Command() []string { return f.command }

// TestSshMetricsMiddlewareCountsSessions is the oracle for the promwish
// replacement: one wrapped session must increment, under the const label
// app=ssh and the command label from the session's first command word, the
// same counters promwish v0.8.0 registered (wish_sessions_created_total,
// wish_sessions_finished_total, wish_sessions_duration_seconds).
func TestSshMetricsMiddlewareCountsSessions(t *testing.T) {
	registry := prometheus.NewRegistry()
	mw := sshMetricsMiddleware(registry, prometheus.Labels{"app": "ssh"})
	called := false
	handler := mw(func(s ssh.Session) { called = true })
	handler(fakeSession{command: []string{"scp", "-t", "."}})
	if !called {
		t.Fatal("middleware did not call the next handler")
	}
	families, err := registry.Gather()
	if err != nil {
		t.Fatal(err)
	}
	got := map[string]float64{}
	for _, fam := range families {
		for _, m := range fam.GetMetric() {
			labels := map[string]string{}
			for _, lp := range m.GetLabel() {
				labels[lp.GetName()] = lp.GetValue()
			}
			if labels["app"] != "ssh" || labels["command"] != "scp" {
				t.Fatalf("metric %s has labels %v, want app=ssh command=scp", fam.GetName(), labels)
			}
			got[fam.GetName()] = m.GetCounter().GetValue()
		}
	}
	for _, name := range []string{"wish_sessions_created_total", "wish_sessions_finished_total", "wish_sessions_duration_seconds"} {
		v, ok := got[name]
		if !ok {
			t.Fatalf("metric %s not gathered; got %v", name, got)
		}
		if name != "wish_sessions_duration_seconds" && v != 1 {
			t.Fatalf("metric %s = %v, want 1", name, v)
		}
	}
}

// TestSshMetricsCommand pins DefaultCommandFn parity: first command word,
// empty string for an interactive (command-less) session.
func TestSshMetricsCommand(t *testing.T) {
	if got := sshMetricsCommand(fakeSession{command: []string{"git-upload-pack", "x"}}); got != "git-upload-pack" {
		t.Fatalf("got %q", got)
	}
	if got := sshMetricsCommand(fakeSession{}); got != "" {
		t.Fatalf("got %q, want empty", got)
	}
}
