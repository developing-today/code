package mcpclient_test

import (
	"context"
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
)

// reinitUpstream is a fake legacy Streamable HTTP upstream whose sessions
// can be dropped mid-life, as a restart drops them: a request carrying a
// session id the upstream no longer holds is answered 404.
type reinitUpstream struct {
	version string

	mu              sync.Mutex
	seq             int
	live            map[string]bool
	stateless       bool // never issue a session id
	call404         bool // answer every tools/call 404, session or not
	rpc404          bool // return a matching JSON-RPC error body for a dead session
	unrelatedRPC404 bool // use an unrelated application error in that body
	rejectStatus    int  // reject one tools/call with this status before accepting it
	rejected        bool
	logging         bool
	inits           int
	blockRecovery   bool
	recoveryStart   chan struct{}
	recoveryGo      chan struct{}
	recoveryOnce    sync.Once
	blockFirst404   bool
	heldFirst404    bool
	call404Start    chan struct{}
	call404Go       chan struct{}
	initSids        []string // session header each initialize carried
	callSids        []string // session header each tools/call carried
	initVersions    []string // MCP-Protocol-Version header each initialize carried
	callVersions    []string // MCP-Protocol-Version header each tools/call carried
	rejectVersion   string   // reject an initialize carrying this version header
	logLevels       []string // session and level from logging/setLevel
	events          []string // ordered requests that matter to recovery tests
}

func (u *reinitUpstream) dropSessions() {
	u.mu.Lock()
	defer u.mu.Unlock()
	u.live = map[string]bool{}
}

// restartWithVersion drops every session, as a restart does, and comes
// back supporting only the given version: an initialize that still
// carries the version negotiated before the restart is rejected.
func (u *reinitUpstream) restartWithVersion(version string) {
	u.mu.Lock()
	defer u.mu.Unlock()
	u.rejectVersion = u.version
	u.version = version
	u.live = map[string]bool{}
}

func (u *reinitUpstream) versions() (initVersions, callVersions []string) {
	u.mu.Lock()
	defer u.mu.Unlock()
	return append([]string(nil), u.initVersions...), append([]string(nil), u.callVersions...)
}

func (u *reinitUpstream) counts() (inits int, initSids, callSids []string) {
	u.mu.Lock()
	defer u.mu.Unlock()
	return u.inits, append([]string(nil), u.initSids...), append([]string(nil), u.callSids...)
}

func (u *reinitUpstream) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	if r.Method == http.MethodGet {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	if r.Method == http.MethodDelete {
		w.WriteHeader(http.StatusOK)
		return
	}
	if r.Method != http.MethodPost {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	s := decodePost(r)
	if len(s.id) == 0 {
		w.WriteHeader(http.StatusAccepted) // notification
		return
	}
	sid := s.header.Get("Mcp-Session-Id")
	versionHeader := s.header.Get("MCP-Protocol-Version")
	u.mu.Lock()
	switch s.method {
	case "initialize":
		u.inits++
		block := u.blockRecovery && u.inits > 1
		u.initSids = append(u.initSids, sid)
		u.initVersions = append(u.initVersions, versionHeader)
		if u.rejectVersion != "" && versionHeader == u.rejectVersion {
			u.mu.Unlock()
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		if !u.stateless {
			u.seq++
			newSid := fmt.Sprintf("sess-%d", u.seq)
			if u.live == nil {
				u.live = map[string]bool{}
			}
			u.live[newSid] = true
			w.Header().Set("Mcp-Session-Id", newSid)
		}
		u.events = append(u.events, "initialize:"+sid)
		caps := map[string]any{"tools": map[string]any{}}
		if u.logging {
			caps["logging"] = map[string]any{}
		}
		u.mu.Unlock()
		if block {
			u.recoveryOnce.Do(func() { close(u.recoveryStart) })
			<-u.recoveryGo
		}
		writeJSON(w, result(s.id, initResult(u.version, caps)))
	case "logging/setLevel":
		params, _ := s.body["params"].(map[string]any)
		level, _ := params["level"].(string)
		u.logLevels = append(u.logLevels, sid+":"+level)
		u.events = append(u.events, "logging/setLevel:"+sid+":"+level)
		u.mu.Unlock()
		writeJSON(w, result(s.id, map[string]any{}))
	case "tools/call":
		u.callSids = append(u.callSids, sid)
		u.events = append(u.events, "tools/call:"+sid)
		u.callVersions = append(u.callVersions, versionHeader)
		hold404 := false
		rejectStatus := 0
		if u.rejectStatus != 0 && !u.rejected {
			u.rejected = true
			rejectStatus = u.rejectStatus
		}
		dead := u.call404 || (!u.stateless && !u.live[sid])
		if dead && u.blockFirst404 && !u.heldFirst404 {
			u.heldFirst404 = true
			hold404 = true
		}
		u.mu.Unlock()
		if rejectStatus != 0 {
			w.WriteHeader(rejectStatus)
			return
		}
		if dead {
			if hold404 {
				close(u.call404Start)
				<-u.call404Go
			}
			if u.rpc404 {
				code := -32600
				message := "no such session; send initialize without Mcp-Session-Id to start one"
				if u.unrelatedRPC404 {
					code = -32601
					message = "no such tool"
				}
				w.WriteHeader(http.StatusNotFound)
				writeJSON(w, map[string]any{
					"jsonrpc": "2.0",
					"id":      s.id,
					"error": map[string]any{
						"code":    code,
						"message": message,
					},
				})
				return
			}
			w.WriteHeader(http.StatusNotFound)
			return
		}
		writeJSON(w, result(s.id, map[string]any{"content": []any{map[string]any{"type": "text", "text": "ok"}}}))
	default:
		u.mu.Unlock()
		writeJSON(w, result(s.id, map[string]any{"tools": []any{}}))
	}
}

func (u *reinitUpstream) loggingState() (levels, events []string) {
	u.mu.Lock()
	defer u.mu.Unlock()
	return append([]string(nil), u.logLevels...), append([]string(nil), u.events...)
}

func resumedClient(t *testing.T, srvURL string) *mcpclient.Client {
	t.Helper()
	old := dialURL(t, srvURL, mcpclient.ForceLegacy, mcpclient.Options{})
	h, ok := old.HTTPSession()
	if !ok || h.SessionID == "" {
		t.Fatal("initial client has no HTTP session")
	}
	session := old.SessionState()
	old.Abandon()
	tr, err := mcpclient.NewHTTP(mcpclient.HTTPOptions{URL: srvURL})
	if err != nil {
		t.Fatal(err)
	}
	tr.Resume(h)
	c := mcpclient.Resume(tr, session, mcpclient.Options{ClientName: "mcpx", ClientVersion: "test"})
	c.Activate()
	if err := c.Ping(ctx5()); err != nil {
		t.Fatalf("resume probe: %v", err)
	}
	c.MarkResumedSession()
	t.Cleanup(func() { _ = c.Close() })
	return c
}

func TestResumedLegacySessionFirstRequestRecoversOnce(t *testing.T) {
	for _, status := range []int{http.StatusNotFound, http.StatusUnauthorized, http.StatusForbidden} {
		t.Run(fmt.Sprint(status), func(t *testing.T) {
			u := &reinitUpstream{version: "2025-11-25", rejectStatus: status}
			srv := httptest.NewServer(u)
			t.Cleanup(srv.Close)
			c := resumedClient(t, srv.URL)
			if status == http.StatusNotFound {
				u.dropSessions()
			}
			if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
				t.Fatalf("first request on resumed session: %v", err)
			}
			if inits, initSids, _ := u.counts(); inits != 2 || initSids[1] != "" {
				t.Fatalf("initialize state = %d, %v; want one fresh initialize without a session id", inits, initSids)
			}
		})
	}
}

func TestResumedLegacySessionDoesNotRecoverMidSession404(t *testing.T) {
	u := &reinitUpstream{version: "2025-11-25"}
	srv := httptest.NewServer(u)
	t.Cleanup(srv.Close)
	c := resumedClient(t, srv.URL)
	if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
		t.Fatalf("first resumed request: %v", err)
	}
	u.dropSessions()
	_, err := c.CallTool(ctx5(), "x", nil)
	var he *mcpclient.HTTPStatusError
	if !errors.As(err, &he) || he.Status != http.StatusNotFound {
		t.Fatalf("mid-session err = %v, want HTTP 404 without recovery", err)
	}
	if inits, _, _ := u.counts(); inits != 1 {
		t.Fatalf("initializes = %d, want no recovery initialize", inits)
	}
}

// https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#session-management
// (#1637: a legacy upstream that forgets the session mid-life is recovered
// by exactly one re-initialize and one retry.)
func TestLegacySession404Recovery(t *testing.T) {
	for _, v := range []string{"2025-03-26", "2025-06-18", "2025-11-25"} {
		t.Run(v+"/transport/client-reinitializes-on-session-404-and-retries-once", func(t *testing.T) {
			u := &reinitUpstream{version: v}
			srv := httptest.NewServer(u)
			t.Cleanup(srv.Close)
			c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
			var changed []string
			var mu sync.Mutex
			c.Subscribe(mcpclient.Notifications{OnListChanged: func(kind string) {
				mu.Lock()
				changed = append(changed, kind)
				mu.Unlock()
			}})
			if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
				t.Fatal(err)
			}
			u.dropSessions() // the upstream restarted and forgot sess-1
			out, err := c.CallTool(ctx5(), "x", nil)
			if err != nil {
				t.Fatalf("call after session drop: %v", err)
			}
			if !strings.Contains(string(out), "ok") {
				t.Fatalf("out %s", out)
			}
			inits, initSids, callSids := u.counts()
			if inits != 2 {
				t.Fatalf("initializes = %d, want exactly 2 (connect + one recovery)", inits)
			}
			if initSids[1] != "" {
				t.Fatalf("recovery initialize carried session id %q, want none", initSids[1])
			}
			if len(callSids) != 3 || callSids[1] != "sess-1" || callSids[2] != "sess-2" {
				t.Fatalf("tools/call session ids %v, want [sess-1 sess-1 sess-2]", callSids)
			}
			mu.Lock()
			defer mu.Unlock()
			if len(changed) != 3 {
				t.Fatalf("list-changed invalidations %v, want tools/resources/prompts", changed)
			}
		})
	}

	t.Run("matching-json-rpc-404-recovers-once", func(t *testing.T) {
		u := &reinitUpstream{version: "2025-11-25", rpc404: true}
		srv := httptest.NewServer(u)
		t.Cleanup(srv.Close)
		c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
		if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
			t.Fatal(err)
		}
		u.dropSessions()
		if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
			t.Fatalf("call after JSON-RPC unknown-session 404: %v", err)
		}
		inits, initSids, callSids := u.counts()
		if inits != 2 || initSids[1] != "" {
			t.Fatalf("initializes = %d, session ids = %v; want one fresh initialize without a session id", inits, initSids)
		}
		if len(callSids) != 3 || callSids[1] != "sess-1" || callSids[2] != "sess-2" {
			t.Fatalf("tools/call session ids = %v; want [sess-1 sess-1 sess-2]", callSids)
		}
	})

	t.Run("unrelated-matching-json-rpc-404-does-not-recover", func(t *testing.T) {
		u := &reinitUpstream{version: "2025-11-25", rpc404: true, unrelatedRPC404: true}
		srv := httptest.NewServer(u)
		t.Cleanup(srv.Close)
		c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
		if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
			t.Fatal(err)
		}
		u.dropSessions()
		_, err := c.CallTool(ctx5(), "x", nil)
		if err == nil || !strings.Contains(err.Error(), "mcp error -32601: no such tool") {
			t.Fatalf("call after unrelated JSON-RPC 404 = %v; want the application error", err)
		}
		if inits, _, _ := u.counts(); inits != 1 {
			t.Fatalf("initializes = %d, want no recovery initialize", inits)
		}
	})

	t.Run("concurrent-calls-share-one-reinitialize", func(t *testing.T) {
		u := &reinitUpstream{version: "2025-11-25"}
		srv := httptest.NewServer(u)
		t.Cleanup(srv.Close)
		c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
		if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
			t.Fatal(err)
		}
		u.dropSessions()
		const n = 8
		errs := make([]error, n)
		var wg sync.WaitGroup
		for i := range n {
			wg.Add(1)
			go func() {
				defer wg.Done()
				_, errs[i] = c.CallTool(ctx5(), "x", nil)
			}()
		}
		wg.Wait()
		for i, err := range errs {
			if err != nil {
				t.Fatalf("call %d: %v", i, err)
			}
		}
		if inits, _, _ := u.counts(); inits != 2 {
			t.Fatalf("initializes = %d, want exactly 2 for %d concurrent 404s", inits, n)
		}
	})

	t.Run("late-404-retries-only-after-its-session-was-replaced", func(t *testing.T) {
		u := &reinitUpstream{
			version:       "2025-11-25",
			blockFirst404: true,
			call404Start:  make(chan struct{}),
			call404Go:     make(chan struct{}),
		}
		srv := httptest.NewServer(u)
		t.Cleanup(srv.Close)
		c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
		u.dropSessions()

		late := make(chan error, 1)
		go func() { _, err := c.CallTool(ctx5(), "x", nil); late <- err }()
		<-u.call404Start // this attempt used sess-1; its 404 response is delayed
		if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
			t.Fatalf("recovery call: %v", err)
		}
		close(u.call404Go)
		if err := <-late; err != nil {
			t.Fatalf("late request should retry against sess-2: %v", err)
		}
		if inits, _, calls := u.counts(); inits != 2 || len(calls) != 4 || calls[0] != "sess-1" || calls[1] != "sess-1" || calls[2] != "sess-2" || calls[3] != "sess-2" {
			t.Fatalf("initializes/call sessions = %d/%v, want 2/[sess-1 sess-1 sess-2 sess-2]", inits, calls)
		}
	})

	t.Run("ordinary-request-waits-for-recovery-and-cancellation-is-local", func(t *testing.T) {
		u := &reinitUpstream{
			version:       "2025-11-25",
			blockRecovery: true,
			recoveryStart: make(chan struct{}),
			recoveryGo:    make(chan struct{}),
		}
		srv := httptest.NewServer(u)
		t.Cleanup(srv.Close)
		c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
		u.dropSessions()
		first := make(chan error, 1)
		go func() { _, err := c.CallTool(ctx5(), "x", nil); first <- err }()
		<-u.recoveryStart

		ctx, cancel := context.WithCancel(context.Background())
		waitStarted := make(chan struct{})
		waitResult := make(chan error, 1)
		go func() {
			close(waitStarted)
			_, err := c.CallTool(ctx, "x", nil)
			waitResult <- err
		}()
		<-waitStarted
		cancel()
		err := <-waitResult
		if !errors.Is(err, context.Canceled) {
			t.Fatalf("waiting call err = %v, want context.Canceled", err)
		}
		if _, _, calls := u.counts(); len(calls) != 1 {
			t.Fatalf("tools/call session ids while recovery pending = %v, want only the failed old-session request", calls)
		}

		close(u.recoveryGo)
		if err := <-first; err != nil {
			t.Fatalf("recovery caller: %v", err)
		}
		if inits, _, calls := u.counts(); inits != 2 || len(calls) != 2 || calls[1] != "sess-2" {
			t.Fatalf("initializes/call sessions = %d/%v, want 2/[sess-1 sess-2]", inits, calls)
		}
	})

	t.Run("a-later-restart-gets-its-own-recovery", func(t *testing.T) {
		u := &reinitUpstream{version: "2025-11-25"}
		srv := httptest.NewServer(u)
		t.Cleanup(srv.Close)
		c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
		u.dropSessions()
		if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
			t.Fatalf("call after first restart: %v", err)
		}
		u.dropSessions()
		if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
			t.Fatalf("call after later restart: %v", err)
		}
		if inits, _, calls := u.counts(); inits != 3 || len(calls) != 4 || calls[1] != "sess-2" || calls[2] != "sess-2" || calls[3] != "sess-3" {
			t.Fatalf("initializes/call sessions = %d/%v, want 3/[sess-1 sess-2 sess-2 sess-3]", inits, calls)
		}
	})

	t.Run("stateless-404-is-an-ordinary-error", func(t *testing.T) {
		u := &reinitUpstream{version: "2025-11-25", stateless: true, call404: true, rpc404: true}
		srv := httptest.NewServer(u)
		t.Cleanup(srv.Close)
		c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
		_, err := c.CallTool(ctx5(), "x", nil)
		var he *mcpclient.HTTPStatusError
		if !errors.As(err, &he) || he.Status != http.StatusNotFound {
			t.Fatalf("err = %v, want HTTP 404 as today", err)
		}
		if inits, _, _ := u.counts(); inits != 1 {
			t.Fatalf("initializes = %d, want 1: no session held, no recovery", inits)
		}
	})

	t.Run("second-404-surfaces-without-another-reinitialize", func(t *testing.T) {
		u := &reinitUpstream{version: "2025-11-25", call404: true}
		srv := httptest.NewServer(u)
		t.Cleanup(srv.Close)
		c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
		_, err := c.CallTool(ctx5(), "x", nil)
		var he *mcpclient.HTTPStatusError
		if !errors.As(err, &he) || he.Status != http.StatusNotFound {
			t.Fatalf("err = %v, want HTTP 404", err)
		}
		if inits, _, _ := u.counts(); inits != 2 {
			t.Fatalf("initializes = %d, want 2 (connect + the single recovery attempt)", inits)
		}
	})

	t.Run("modern-404-is-not-recovered", func(t *testing.T) {
		rec := &recorder{}
		srv := modernHTTP(t, rec, func() []any { return []any{headerTool} }, func(s seen) (int, any) {
			return http.StatusNotFound, map[string]any{"detail": "no such tool"}
		})
		c := dialURL(t, srv.URL, mcpclient.ForceModern, mcpclient.Options{})
		_, err := c.CallTool(ctx5(), "sql", map[string]any{"query": "select 1"})
		var he *mcpclient.HTTPStatusError
		if !errors.As(err, &he) || he.Status != http.StatusNotFound {
			t.Fatalf("err = %v, want HTTP 404 as today", err)
		}
		if got := len(rec.all("tools/call")); got != 1 {
			t.Fatalf("tools/call posts = %d, want 1: a modern 404 is never retried", got)
		}
		if got := len(rec.all("initialize")); got != 0 {
			t.Fatalf("initialize posts = %d, want 0", got)
		}
	})
}

func TestLegacySession404RecoveryReplaysAcceptedLogLevel(t *testing.T) {
	u := &reinitUpstream{version: "2025-11-25", logging: true}
	srv := httptest.NewServer(u)
	t.Cleanup(srv.Close)
	c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
	if err := c.SetLogLevel(ctx5(), "warning"); err != nil {
		t.Fatalf("set initial log level: %v", err)
	}
	u.dropSessions()
	if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
		t.Fatalf("call after session drop: %v", err)
	}

	levels, events := u.loggingState()
	if want := []string{"sess-1:warning", "sess-2:warning"}; fmt.Sprint(levels) != fmt.Sprint(want) {
		t.Fatalf("logging/setLevel requests = %v, want %v", levels, want)
	}
	if wantBefore, wantAfter := "logging/setLevel:sess-2:warning", "tools/call:sess-2"; eventIndex(events, wantBefore) < 0 || eventIndex(events, wantAfter) < 0 || eventIndex(events, wantBefore) > eventIndex(events, wantAfter) {
		t.Fatalf("replacement session events %v, want %q before %q", events, wantBefore, wantAfter)
	}
}

func TestLegacySession404RecoveryDoesNotReplayLogLevelWithoutCapability(t *testing.T) {
	u := &reinitUpstream{version: "2025-11-25"}
	srv := httptest.NewServer(u)
	t.Cleanup(srv.Close)
	c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
	if err := c.SetLogLevel(ctx5(), "warning"); err != nil {
		t.Fatalf("set log level without capability: %v", err)
	}
	u.dropSessions()
	if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
		t.Fatalf("call after session drop: %v", err)
	}

	levels, events := u.loggingState()
	if len(levels) != 0 {
		t.Fatalf("logging/setLevel requests = %v, want none", levels)
	}
	for _, event := range events {
		if strings.HasPrefix(event, "logging/setLevel:") {
			t.Fatalf("sent logging/setLevel without capability: %v", events)
		}
	}
}

func eventIndex(events []string, event string) int {
	for i, got := range events {
		if got == event {
			return i
		}
	}
	return -1
}

// #26622: the negotiated version belongs to the session that settled it.
// A restarted upstream may support a different version and reject the
// stale MCP-Protocol-Version header, so the recovery initialize must go
// out without it, and the retried request must use the version the
// replacement server negotiated.
func TestLegacySession404RecoveryAcrossVersionChange(t *testing.T) {
	u := &reinitUpstream{version: "2025-11-25"}
	srv := httptest.NewServer(u)
	t.Cleanup(srv.Close)
	c := dialURL(t, srv.URL, mcpclient.ForceLegacy, mcpclient.Options{})
	if _, err := c.CallTool(ctx5(), "x", nil); err != nil {
		t.Fatal(err)
	}
	u.restartWithVersion("2025-06-18") // restart: sessions gone, old version rejected
	out, err := c.CallTool(ctx5(), "x", nil)
	if err != nil {
		t.Fatalf("call after restart with a new version: %v", err)
	}
	if !strings.Contains(string(out), "ok") {
		t.Fatalf("out %s", out)
	}
	inits, _, callSids := u.counts()
	if inits != 2 {
		t.Fatalf("initializes = %d, want exactly 2 (connect + one recovery)", inits)
	}
	initVersions, callVersions := u.versions()
	if len(initVersions) != 2 || initVersions[1] != "" {
		t.Fatalf("initialize version headers %v, want the recovery initialize to carry none", initVersions)
	}
	if len(callSids) != 3 || callSids[2] != "sess-2" {
		t.Fatalf("tools/call session ids %v, want [sess-1 sess-1 sess-2]", callSids)
	}
	if len(callVersions) != 3 || callVersions[0] != "2025-11-25" || callVersions[2] != "2025-06-18" {
		t.Fatalf("tools/call version headers %v, want the retry on the newly negotiated 2025-06-18", callVersions)
	}
}
