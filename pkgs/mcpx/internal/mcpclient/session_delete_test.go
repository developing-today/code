package mcpclient

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

// #290: a transport must not share http.DefaultTransport with any other
// transport. Abandon closes the idle connections of the client's pool, and
// on the process-wide default pool that reaches every other mcpx upstream
// and stream; a connection canceled that way can be handed to another
// transport's request, which net/http then fails as context.Canceled
// without writing it.
func TestEachHTTPTransportOwnsItsConnectionPool(t *testing.T) {
	a, err := NewHTTP(HTTPOptions{URL: "http://127.0.0.1:1/mcp"})
	if err != nil {
		t.Fatal(err)
	}
	b, err := NewHTTP(HTTPOptions{URL: "http://127.0.0.1:1/mcp"})
	if err != nil {
		t.Fatal(err)
	}
	for name, client := range map[string]*http.Client{"request": a.hc, "stream": a.streamHC} {
		if client.Transport == http.DefaultTransport {
			t.Fatalf("the %s client uses http.DefaultTransport; its connections are shared with every other transport", name)
		}
	}
	if a.hc.Transport == b.hc.Transport {
		t.Fatal("two transports share one connection pool")
	}
	if a.hc.Transport == a.streamHC.Transport {
		t.Fatal("a transport's request and stream clients share one connection pool; an abandoned stream can cancel a request queued on it")
	}
}

// countingRT answers with fn and counts the requests it saw.
type countingRT struct {
	n  atomic.Int32
	fn func(*http.Request) (*http.Response, error)
}

func (c *countingRT) RoundTrip(req *http.Request) (*http.Response, error) {
	c.n.Add(1)
	return c.fn(req)
}

func okResponse(req *http.Request) (*http.Response, error) {
	return &http.Response{StatusCode: http.StatusOK, Body: http.NoBody, Request: req}, nil
}

// closeSessionOn builds a transport whose session is resumed and whose
// request client is rt.
func closeSessionOn(t *testing.T, rt http.RoundTripper) *HTTPTransport {
	t.Helper()
	tr, err := NewHTTP(HTTPOptions{URL: "http://127.0.0.1:1/mcp"})
	if err != nil {
		t.Fatal(err)
	}
	tr.hc = &http.Client{Transport: rt}
	tr.Resume(HTTPHandoff{SessionID: "sess-1"})
	return tr
}

// cancelFirstTransport fails the first DELETE with context.Canceled, the way
// net/http reports a request whose pooled connection was torn down by
// another request's cancellation, and answers the reissue normally.
func cancelFirstTransport(t *testing.T) *countingRT {
	t.Helper()
	return &countingRT{fn: func(req *http.Request) (*http.Response, error) {
		if req.Method == http.MethodDelete {
			return nil, context.Canceled
		}
		return okResponse(req)
	}}
}

func TestCloseSessionReissuesADeleteTheTransportCancels(t *testing.T) {
	first := cancelFirstTransport(t)
	var deletes atomic.Int32
	rt := &countingRT{fn: func(req *http.Request) (*http.Response, error) {
		if req.Method == http.MethodDelete && deletes.Add(1) > 1 {
			return okResponse(req)
		}
		return first.fn(req)
	}}
	tr := closeSessionOn(t, rt)

	if err := tr.closeSession(); err != nil {
		t.Fatalf("closeSession: %v", err)
	}
	if got := deletes.Load(); got != 2 {
		t.Fatalf("the DELETE was issued %d time(s), want 2: the reissue is what ends the session after a transport cancellation", got)
	}
}

// A cancel that outlives the reissue is still reported, not retried forever.
func TestCloseSessionReportsAPersistentCancel(t *testing.T) {
	rt := &countingRT{fn: func(req *http.Request) (*http.Response, error) {
		return nil, context.Canceled
	}}
	tr := closeSessionOn(t, rt)

	err := tr.closeSession()
	if !errors.Is(err, context.Canceled) {
		t.Fatalf("closeSession = %v, want context.Canceled", err)
	}
	if n := rt.n.Load(); n != deleteSessionAttempts {
		t.Fatalf("the DELETE was attempted %d time(s), want %d: a persistent cancel must not loop", n, deleteSessionAttempts)
	}
}

// A server status is a conclusive answer: never reissued.
func TestCloseSessionDoesNotReissueAServerStatus(t *testing.T) {
	rt := &countingRT{fn: func(req *http.Request) (*http.Response, error) {
		return &http.Response{StatusCode: http.StatusInternalServerError, Body: http.NoBody, Request: req}, nil
	}}
	tr := closeSessionOn(t, rt)

	err := tr.closeSession()
	if err == nil || !strings.Contains(err.Error(), "http 500") {
		t.Fatalf("closeSession = %v, want the 500 reported", err)
	}
	if n := rt.n.Load(); n != 1 {
		t.Fatalf("the DELETE was issued %d time(s), want 1", n)
	}
}

// #1414, ruling shutdown-delete-1414: a restart-intent graceful shutdown
// leaves the upstream session alive so the persisted record still resumes
// after the cold restart. No DELETE may be sent.
func TestCloseSessionRestartIntentSkipsTheDelete(t *testing.T) {
	rt := &countingRT{fn: okResponse}
	tr := closeSessionOn(t, rt)
	tr.MarkRestartIntent()

	if err := tr.closeSession(); err != nil {
		t.Fatalf("closeSession: %v", err)
	}
	if n := rt.n.Load(); n != 0 {
		t.Fatalf("the DELETE was issued %d time(s) for a restart-intent close, want 0: the session must survive for the next daemon process", n)
	}
	if got := tr.Handoff().SessionID; got != "sess-1" {
		t.Fatalf("the closed transport reports session %q, want sess-1 kept for the persisted record", got)
	}
}

// Oracle: when Close or Abandon returns, the standalone GET's server-side
// request context has ended. That proves the active response body was closed
// and the listener exited rather than leaving an idle stream behind.
func TestTransportTeardownStopsStandaloneGET(t *testing.T) {
	for _, teardown := range []struct {
		name string
		call func(*HTTPTransport)
	}{
		{name: "Close", call: func(tr *HTTPTransport) { _ = tr.Close() }},
		{name: "Abandon", call: func(tr *HTTPTransport) { tr.Abandon() }},
	} {
		t.Run(teardown.name, func(t *testing.T) {
			started := make(chan struct{})
			serverClosed := make(chan struct{})
			srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				switch r.Method {
				case http.MethodGet:
					w.Header().Set("Content-Type", "text/event-stream")
					w.(http.Flusher).Flush()
					close(started)
					<-r.Context().Done()
					close(serverClosed)
				case http.MethodDelete:
					w.WriteHeader(http.StatusOK)
				default:
					w.WriteHeader(http.StatusMethodNotAllowed)
				}
			}))
			defer srv.Close()

			tr, err := NewHTTP(HTTPOptions{URL: srv.URL})
			if err != nil {
				t.Fatal(err)
			}
			tr.Resume(HTTPHandoff{SessionID: "sess-1"})
			tr.listen()
			select {
			case <-started:
			case <-time.After(time.Second):
				t.Fatal("standalone GET did not start")
			}

			teardown.call(tr)
			select {
			case <-serverClosed:
			default:
				t.Fatal("transport teardown returned before the standalone GET body closed")
			}
		})
	}
}

// The other half of #1414: an explicit session end still sends the DELETE,
// even after a transport was told nothing about a restart.
func TestCloseSessionExplicitEndSendsTheDelete(t *testing.T) {
	var deletes atomic.Int32
	rt := &countingRT{fn: func(req *http.Request) (*http.Response, error) {
		if req.Method == http.MethodDelete {
			deletes.Add(1)
		}
		return okResponse(req)
	}}
	tr := closeSessionOn(t, rt)

	if err := tr.closeSession(); err != nil {
		t.Fatalf("closeSession: %v", err)
	}
	if got := deletes.Load(); got != 1 {
		t.Fatalf("an explicit close sent %d DELETE(s), want 1", got)
	}
}
