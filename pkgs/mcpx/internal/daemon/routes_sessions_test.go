package daemon

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"reflect"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/pool"
	"github.com/developing-today/code/pkgs/mcpx/internal/testsupport"
)

// The session inventory (#1931 slice 1): an empty inventory is an empty
// list, and a populated one carries the pools' InstanceStatus values
// unchanged — no parallel struct, no dropped fields.

func TestSessionInventoryEmptyIsAnEmptyList(t *testing.T) {
	got := sessionInventory(nil)
	if got == nil {
		t.Fatal("empty inventory must be an empty list, not nil (which JSON renders as null)")
	}
	if len(got) != 0 {
		t.Fatalf("expected no sessions, got %+v", got)
	}
	got = sessionInventory([]pool.Status{{Name: "a"}, {Name: "b"}})
	if len(got) != 0 {
		t.Fatalf("pools with no instances contribute none, got %+v", got)
	}
}

func TestSessionInventoryFlattensEveryPool(t *testing.T) {
	statuses := []pool.Status{
		{Name: "a", Instances: []pool.InstanceStatus{
			{ID: "i1", PID: 111, Holders: 2, Key: "k1", Calls: 5, UptimeSec: 60, IdleSec: 3},
		}},
		{Name: "b", Instances: []pool.InstanceStatus{
			{ID: "i2", PID: 222, Holders: 1, Key: "k2", Calls: 9, UptimeSec: 30, IdleSec: 0},
			{ID: "i3", PID: 333, Holders: 0, Key: "k3", Calls: 1, UptimeSec: 10, IdleSec: 8},
		}},
	}
	got := sessionInventory(statuses)
	if len(got) != 3 {
		t.Fatalf("expected 3 sessions across 2 pools, got %+v", got)
	}
	if got[0].ID != "i1" || got[1].ID != "i2" || got[2].ID != "i3" {
		t.Fatalf("order or content changed: %+v", got)
	}
	if got[0].PID != 111 || got[0].Holders != 2 || got[0].Key != "k1" ||
		got[0].Calls != 5 || got[0].UptimeSec != 60 || got[0].IdleSec != 3 {
		t.Fatalf("InstanceStatus fields must pass through unchanged: %+v", got[0])
	}
}

// Oracle: the resume HTTP contract refuses absent/unknown identities without
// creating a lease or a process. Exercise the registered route, so the red
// test on main is a missing-route failure, not a missing-symbol compile error.
func TestSessionResumeRouteRefusesMissingAndUnknownSessions(t *testing.T) {
	for _, tc := range []struct {
		body string
		want int
	}{
		{`{}`, http.StatusBadRequest},
		{`{"session":"ghost"}`, http.StatusNotFound},
		{`{"session":`, http.StatusBadRequest},
		{`{} {}`, http.StatusBadRequest},
		{`{} trailing`, http.StatusBadRequest},
		{`{"session":3}`, http.StatusBadRequest},
	} {
		t.Run(tc.body, func(t *testing.T) {
			s := &Server{reg: &Registry{leases: map[string]*leaseState{}}}
			mux := http.NewServeMux()
			s.routesSessions(mux)
			rec := httptest.NewRecorder()
			mux.ServeHTTP(rec, httptest.NewRequest(http.MethodPost, "/v1/session/resume", strings.NewReader(tc.body)))
			if rec.Code != tc.want {
				t.Fatalf("status = %d, want %d; body %s", rec.Code, tc.want, rec.Body)
			}
			if len(s.reg.snapshotLeases()) != 0 {
				t.Fatal("refused resume created a lease")
			}
		})
	}
}

// Oracle: resume preserves the instance/holder and caller-ownership model,
// counts a pool alias only once, and never revives a killed or released key.
func TestSessionResumeRouteReattachesWarmScopeWithoutChangingLeases(t *testing.T) {
	bin := testsupport.FakeMCPBinary(t)
	cfg := &config.Config{MCPServers: map[string]*config.Server{
		"fake": {Name: "fake", Command: bin, Mcpx: &config.Extras{Scope: config.ScopeSession}},
	}}
	resolved, err := cfg.Resolve("fake")
	if err != nil {
		t.Fatal(err)
	}
	p := pool.New(resolved)
	defer p.Close()
	lease, err := p.Acquire(context.Background(), config.ResolvedScope{Key: "session:host-session"})
	if err != nil {
		t.Fatal(err)
	}
	reg := &Registry{pools: map[string]*pool.Pool{"fake": p, "alias": p}, leases: map[string]*leaseState{
		"caller-id": {lastSeen: time.Now(), owned: map[string]string{"fake": "call:caller-id"}},
	}}
	s := &Server{reg: reg}
	mux := http.NewServeMux()
	s.routesSessions(mux)
	before := reg.snapshotLeases()
	post := func(body, header string) *httptest.ResponseRecorder {
		req := httptest.NewRequest(http.MethodPost, "/v1/session/resume", strings.NewReader(body))
		req.Header.Set("X-Mcpx-Session", header)
		rec := httptest.NewRecorder()
		mux.ServeHTTP(rec, req)
		return rec
	}
	for _, tc := range []struct{ body, header string }{
		{`{"session":"host-session"}`, "ignored"},
		{`{}`, "host-session"},
		{"", "host-session"},
	} {
		rec := post(tc.body, tc.header)
		if rec.Code != http.StatusOK {
			t.Fatalf("resume status %d: %s", rec.Code, rec.Body)
		}
		var got struct {
			Session string `json:"session"`
			Key     string `json:"key"`
			Resumed int    `json:"resumed"`
		}
		if err := json.Unmarshal(rec.Body.Bytes(), &got); err != nil {
			t.Fatal(err)
		}
		if got.Session != "host-session" || got.Key != "session:host-session" || got.Resumed != 1 {
			t.Fatalf("wrong reattachment response: %s", rec.Body)
		}
		st := p.Status()
		if st.Live != 1 || st.Instances[0].ID != lease.InstanceID() || st.Instances[0].Holders != 1 {
			t.Fatalf("reattach acquired/replaced a holder: %+v", st)
		}
	}
	if !reflect.DeepEqual(before, reg.snapshotLeases()) {
		t.Fatal("host SessionID must not create or alter a caller CallID lease")
	}
	lease.Release()
	// Ordinary calls with the returned session identity use the same warm child.
	next, err := p.Acquire(context.Background(), config.ResolvedScope{Key: "session:host-session"})
	if err != nil {
		t.Fatal(err)
	}
	if next.InstanceID() != lease.InstanceID() {
		t.Fatal("next call did not rejoin the warm instance")
	}
	p.KillKey("session:host-session")
	next.Release()
	if rec := post(`{"session":"host-session"}`, ""); rec.Code != http.StatusNotFound || p.Status().Live != 0 {
		t.Fatalf("resume resurrected killed child: %d %s", rec.Code, rec.Body)
	}
}

func TestHandleSessionsEmptyRegistryRendersEmptyList(t *testing.T) {
	s := &Server{reg: &Registry{}}
	rec := httptest.NewRecorder()
	s.handleSessions(rec, httptest.NewRequest(http.MethodGet, "/v1/sessions", nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("status = %d, want 200; body %s", rec.Code, rec.Body)
	}
	var body struct {
		Sessions []pool.InstanceStatus `json:"sessions"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &body); err != nil {
		t.Fatal(err)
	}
	if body.Sessions == nil || len(body.Sessions) != 0 {
		t.Fatalf("empty inventory must render as [], got %s", rec.Body)
	}
}
