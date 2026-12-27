package daemon

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/pool"
	"github.com/developing-today/code/pkgs/mcpx/internal/testsupport"
)

// Session control is bound to the key that created the session (#21056).
// Oracles: a per-user key releases, kills and resumes only its own
// sessions and sees only its own instances; the daemon owner (no identity,
// as with auth off or the owner's socket, or the legacy shared token)
// controls and sees everything, as before.

// asKey makes a request carry a per-user key's identity the way
// requireBearer does: the identity plus the validated credential.
func asKey(r *http.Request, keyID string) *http.Request {
	ctx := WithKeyIdentity(r.Context(), KeyIdentity{KeyID: keyID, User: keyID, Label: keyID, Ceiling: CeilingFull})
	return r.WithContext(WithKeyCredential(ctx, KeyPrefix+"test-"+keyID))
}

// asLegacy makes a request carry the legacy shared token's identity, which
// requireBearer stamps without a credential.
func asLegacy(r *http.Request) *http.Request {
	return r.WithContext(WithKeyIdentity(r.Context(), legacyIdentity()))
}

func controlReq(path, session string, as func(*http.Request) *http.Request) *http.Request {
	r := httptest.NewRequest(http.MethodPost, path, strings.NewReader(`{"session":"`+session+`"}`))
	if as != nil {
		r = as(r)
	}
	return r
}

func ownedLeases() *Registry {
	return &Registry{leases: map[string]*leaseState{
		"a-sess":     {lastSeen: time.Now(), owned: map[string]string{}, owner: "key-a"},
		"b-sess":     {lastSeen: time.Now(), owned: map[string]string{}, owner: "key-b"},
		"owner-sess": {lastSeen: time.Now(), owned: map[string]string{}},
	}}
}

func TestKeyOwnerNamesOnlyPerUserKeys(t *testing.T) {
	base := httptest.NewRequest(http.MethodGet, "/", nil)
	if got := keyOwner(base.Context()); got != "" {
		t.Fatalf("no identity must be the daemon owner, got %q", got)
	}
	if got := keyOwner(asLegacy(base).Context()); got != "" {
		t.Fatalf("the legacy shared token must be the daemon owner, got %q", got)
	}
	if got := keyOwner(asKey(base, "key-a").Context()); got != "key-a" {
		t.Fatalf("a per-user key must name itself, got %q", got)
	}
}

func TestCallContextOwnerComesFromTheRequestNotTheBody(t *testing.T) {
	r := asKey(httptest.NewRequest(http.MethodPost, "/v1/call", nil), "key-a")
	cc := callContext(r, config.CallContext{Owner: "key-b"}, "s")
	if cc.Owner != "key-a" {
		t.Fatalf("owner = %q, want the authenticated key-a", cc.Owner)
	}
	var body config.CallContext
	if err := json.Unmarshal([]byte(`{"sessionId":"s","Owner":"key-b","owner":"key-b"}`), &body); err != nil {
		t.Fatal(err)
	}
	if body.Owner != "" {
		t.Fatalf("a body must not be able to set the owner, got %q", body.Owner)
	}
	if rs := config.ScopeSession.Resolve(cc); rs.Owner != "key-a" {
		t.Fatalf("resolved scope owner = %q, want key-a", rs.Owner)
	}
}

func TestAKeyCannotKillOrReleaseAnotherKeysSession(t *testing.T) {
	for _, route := range []struct {
		name string
		path string
		call func(*Server, http.ResponseWriter, *http.Request)
	}{
		{"kill", "/v1/session/kill", (*Server).handleKill},
		{"release", "/v1/session/release", (*Server).handleRelease},
	} {
		t.Run(route.name, func(t *testing.T) {
			s := &Server{reg: ownedLeases()}
			for _, foreign := range []string{"b-sess", "owner-sess"} {
				rec := httptest.NewRecorder()
				route.call(s, rec, controlReq(route.path, foreign, func(r *http.Request) *http.Request { return asKey(r, "key-a") }))
				if rec.Code != http.StatusForbidden {
					t.Fatalf("key-a on %s: status %d, want 403; body %s", foreign, rec.Code, rec.Body)
				}
				var doc map[string]string
				if err := json.Unmarshal(rec.Body.Bytes(), &doc); err != nil {
					t.Fatal(err)
				}
				if !strings.Contains(doc["error"], foreign) || strings.Contains(doc["error"], "key-b") {
					t.Fatalf("refusal must name the handle and not its owner, got %s", rec.Body)
				}
				if _, found := s.reg.LeaseOwner(foreign); !found {
					t.Fatalf("a refused %s must leave lease %s in place", route.name, foreign)
				}
			}
			// Its own session it controls.
			rec := httptest.NewRecorder()
			route.call(s, rec, controlReq(route.path, "a-sess", func(r *http.Request) *http.Request { return asKey(r, "key-a") }))
			if rec.Code != http.StatusOK {
				t.Fatalf("key-a on its own session: status %d; body %s", rec.Code, rec.Body)
			}
			if _, found := s.reg.LeaseOwner("a-sess"); found {
				t.Fatal("key-a's own lease should be detached")
			}
			// The daemon owner, and the legacy token, control any session.
			for _, tc := range []struct {
				session string
				as      func(*http.Request) *http.Request
			}{{"b-sess", nil}, {"owner-sess", asLegacy}} {
				rec := httptest.NewRecorder()
				route.call(s, rec, controlReq(route.path, tc.session, tc.as))
				if rec.Code != http.StatusOK {
					t.Fatalf("daemon owner on %s: status %d; body %s", tc.session, rec.Code, rec.Body)
				}
			}
		})
	}
}

func TestAKeyStillGetsTheUsualAnswerForAnUnknownHandle(t *testing.T) {
	s := &Server{reg: ownedLeases()}
	rec := postKillAs(s, "ghost", "key-a")
	if rec.Code != http.StatusNotFound {
		t.Fatalf("unknown handle: status %d, want 404; body %s", rec.Code, rec.Body)
	}
}

func postKillAs(s *Server, session, key string) *httptest.ResponseRecorder {
	rec := httptest.NewRecorder()
	s.handleKill(rec, controlReq("/v1/session/kill", session, func(r *http.Request) *http.Request { return asKey(r, key) }))
	return rec
}

func TestLeaseOwnerSurvivesTheLeaseTable(t *testing.T) {
	reg := ownedLeases()
	fresh := &Registry{leases: map[string]*leaseState{}}
	b, err := json.Marshal(sessionsFile{Version: sessionsVersion, Leases: reg.snapshotLeases()})
	if err != nil {
		t.Fatal(err)
	}
	var f sessionsFile
	if err := json.Unmarshal(b, &f); err != nil {
		t.Fatal(err)
	}
	fresh.adoptLeases(f.Leases)
	if owner, found := fresh.LeaseOwner("b-sess"); !found || owner != "key-b" {
		t.Fatalf("adopted owner = %q (found %v), want key-b", owner, found)
	}
	if owner, found := fresh.LeaseOwner("owner-sess"); !found || owner != "" {
		t.Fatalf("adopted daemon-owner lease = %q (found %v)", owner, found)
	}
	if strings.Contains(string(b), `"owner":""`) {
		t.Fatalf("a daemon-owner lease must omit the owner field: %s", b)
	}
}

func TestResolvedForRecordsTheCreatingKeyOnly(t *testing.T) {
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
	reg := &Registry{pools: map[string]*pool.Pool{"fake": p}, leases: map[string]*leaseState{}}
	reg.resolvedFor(p, config.CallContext{CallID: "c1", SessionID: "s1", Owner: "key-a"})
	reg.resolvedFor(p, config.CallContext{CallID: "c1", SessionID: "s1", Owner: "key-b"})
	if owner, _ := reg.LeaseOwner("c1"); owner != "key-a" {
		t.Fatalf("lease owner = %q, want the creating key-a (a later key joins, it does not take)", owner)
	}
}

// Resume and the inventory run against real instances: key-b's session
// instance is invisible to key-a and cannot be renewed by it.
func TestAKeyCannotResumeOrListAnotherKeysInstances(t *testing.T) {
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
	for _, tc := range []struct{ session, owner string }{
		{"b-host", "key-b"}, {"a-host", "key-a"}, {"o-host", ""},
	} {
		lease, err := p.Acquire(context.Background(), config.ResolvedScope{Key: "session:" + tc.session, Owner: tc.owner})
		if err != nil {
			t.Fatal(err)
		}
		lease.Release()
	}
	s := &Server{reg: &Registry{
		pools:  map[string]*pool.Pool{"fake": p},
		views:  map[string]*config.Resolved{"fake": resolved},
		order:  []string{"fake"},
		leases: map[string]*leaseState{},
	}}
	mux := http.NewServeMux()
	s.routesSessions(mux)
	resume := func(session string, as func(*http.Request) *http.Request) *httptest.ResponseRecorder {
		rec := httptest.NewRecorder()
		mux.ServeHTTP(rec, controlReq("/v1/session/resume", session, as))
		return rec
	}
	keyA := func(r *http.Request) *http.Request { return asKey(r, "key-a") }

	for _, foreign := range []string{"b-host", "o-host"} {
		if rec := resume(foreign, keyA); rec.Code != http.StatusNotFound {
			t.Fatalf("key-a resumed %s: status %d; body %s", foreign, rec.Code, rec.Body)
		}
	}
	if rec := resume("a-host", keyA); rec.Code != http.StatusOK {
		t.Fatalf("key-a could not resume its own session: %d %s", rec.Code, rec.Body)
	}
	for _, as := range []func(*http.Request) *http.Request{nil, asLegacy} {
		if rec := resume("b-host", as); rec.Code != http.StatusOK {
			t.Fatalf("daemon owner could not resume key-b's session: %d %s", rec.Code, rec.Body)
		}
	}

	list := func(as func(*http.Request) *http.Request) []pool.InstanceStatus {
		r := httptest.NewRequest(http.MethodGet, "/v1/sessions", nil)
		if as != nil {
			r = as(r)
		}
		rec := httptest.NewRecorder()
		mux.ServeHTTP(rec, r)
		var doc struct {
			Sessions []pool.InstanceStatus `json:"sessions"`
		}
		if err := json.Unmarshal(rec.Body.Bytes(), &doc); err != nil {
			t.Fatal(errors.Join(err, errors.New(rec.Body.String())))
		}
		return doc.Sessions
	}
	mine := list(keyA)
	if len(mine) != 1 || mine[0].Key != "session:a-host" || mine[0].Owner != "key-a" {
		t.Fatalf("key-a inventory = %+v, want only its own instance", mine)
	}
	if all := list(nil); len(all) != 3 {
		t.Fatalf("daemon owner inventory = %+v, want all three instances", all)
	}
	if all := list(asLegacy); len(all) != 3 {
		t.Fatalf("legacy token inventory = %+v, want all three instances", all)
	}
}

func TestOwnedInventoryIsNeverNil(t *testing.T) {
	if got := ownedInventory(nil, "key-a"); got == nil || len(got) != 0 {
		t.Fatalf("got %#v, want an empty list", got)
	}
}
