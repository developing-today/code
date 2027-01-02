package mcpclient

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

// Regression tests for #2368: the SSE retry field is server-controlled
// input. It must be clamped at the pinned 60s ceiling before the
// millisecond-to-Duration conversion, so no value can stall
// resume()/listen() for years or wrap to microseconds/negative.
func TestParseSSERetry(t *testing.T) {
	cases := []struct {
		name  string
		value string
		want  time.Duration
		ok    bool
	}{
		{"normal value unchanged", "3000", 3 * time.Second, true},
		{"zero", "0", 0, true},
		{"at ceiling", "60000", 60 * time.Second, true},
		{"just over ceiling", "60001", 60 * time.Second, true},
		{"ten years clamps", "315360000000", 60 * time.Second, true},
		{"would wrap to ~219 years clamps", "8640000000000000", 60 * time.Second, true},
		{"would wrap negative clamps", "10000000000000", 60 * time.Second, true},
		{"would wrap to microseconds clamps", "18446744073710", 60 * time.Second, true},
		{"int64 max clamps", "9223372036854775807", 60 * time.Second, true},
		{"beyond int64 ignored", "99999999999999999999999999", 0, false},
		{"non-numeric ignored", "abc", 0, false},
		{"negative ignored", "-5", 0, false},
		{"empty ignored", "", 0, false},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			got, ok := parseSSERetry(c.value)
			if ok != c.ok || got != c.want {
				t.Errorf("parseSSERetry(%q) = (%v, %v), want (%v, %v)", c.value, got, ok, c.want, c.ok)
			}
		})
	}
}

// The stream-level state carries the clamped value: a retry line in an
// SSE stream lands in sseState.retry at the ceiling, and an ignored
// value leaves it at zero (the wait sites then use the operator
// default, exactly as before).
func TestReadSSERetryClamp(t *testing.T) {
	tr := &HTTPTransport{}
	st, err := tr.readSSE(context.TODO(), strings.NewReader("retry: 315360000000\n\n"), nil)
	if err != nil {
		t.Fatalf("readSSE: %v", err)
	}
	if st.retry != 60*time.Second {
		t.Errorf("readSSE retry = %v, want 60s (clamped)", st.retry)
	}
	st, err = tr.readSSE(context.TODO(), strings.NewReader("retry: 3000\n\n"), nil)
	if err != nil {
		t.Fatalf("readSSE: %v", err)
	}
	if st.retry != 3*time.Second {
		t.Errorf("readSSE retry = %v, want 3s", st.retry)
	}
	st, err = tr.readSSE(context.TODO(), strings.NewReader("retry: -5\n\n"), nil)
	if err != nil {
		t.Fatalf("readSSE: %v", err)
	}
	if st.retry != 0 {
		t.Errorf("readSSE retry = %v, want 0 (ignored, default applies)", st.retry)
	}
}

// Oracle: cancelling the request context must release the HTTP response body,
// which interrupts Scanner.Scan and returns the context's cancellation error.
func TestReadSSEStopsWhenOriginContextIsCancelled(t *testing.T) {
	flushed := make(chan struct{})
	serverClosed := make(chan struct{})
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/event-stream")
		_, _ = fmt.Fprint(w, "data: {\"jsonrpc\":\"2.0\",\"method\":\"notice\"}\n\n")
		w.(http.Flusher).Flush()
		close(flushed)
		<-r.Context().Done()
		close(serverClosed)
	}))
	defer srv.Close()

	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	tr, err := NewHTTP(HTTPOptions{URL: srv.URL})
	if err != nil {
		t.Fatal(err)
	}
	body, err := tr.get(context.Background(), "")
	if err != nil {
		t.Fatal(err)
	}

	readDone := make(chan error, 1)
	go func() {
		_, err := tr.readSSE(ctx, body, nil)
		readDone <- err
	}()
	select {
	case <-flushed:
	case <-time.After(time.Second):
		t.Fatal("server did not flush the first event")
	}
	cancel()

	select {
	case err := <-readDone:
		if err != context.Canceled {
			t.Fatalf("readSSE error = %v, want %v", err, context.Canceled)
		}
	case <-time.After(250 * time.Millisecond):
		if err := body.Close(); err != nil {
			t.Errorf("close response body: %v", err)
		}
		select {
		case err := <-readDone:
			if err != context.Canceled {
				t.Errorf("readSSE error after closing response body = %v, want %v", err, context.Canceled)
			}
		case <-time.After(time.Second):
			t.Fatal("readSSE remained blocked after the response body was closed")
		}
		t.Fatal("readSSE did not stop promptly after context cancellation")
	}
	select {
	case <-serverClosed:
	case <-time.After(time.Second):
		t.Fatal("cancelling readSSE did not close the HTTP response body")
	}
}
