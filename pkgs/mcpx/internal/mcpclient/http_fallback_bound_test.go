package mcpclient_test

import (
	"context"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
)

// sendFrame POSTs one frame and returns the next queued reply frame, failing
// the test if none arrives.
func sendFrame(t *testing.T, tr *mcpclient.HTTPTransport, msg string) []byte {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := tr.Send(ctx, []byte(msg)); err != nil {
		t.Fatalf("Send: %v", err)
	}
	type result struct {
		b   []byte
		err error
	}
	done := make(chan result, 1)
	go func() {
		b, err := tr.Recv()
		done <- result{b, err}
	}()
	select {
	case r := <-done:
		if r.err != nil {
			t.Fatalf("Recv: %v", r.err)
		}
		return r.b
	case <-time.After(5 * time.Second):
		t.Fatal("timed out waiting for the reply frame")
		return nil
	}
}

func plainServer(t *testing.T, contentType, body string) *httptest.Server {
	t.Helper()
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", contentType)
		w.WriteHeader(http.StatusOK)
		_, _ = io.WriteString(w, body)
	}))
	t.Cleanup(srv.Close)
	return srv
}

func dialTestTransport(t *testing.T, url string) *mcpclient.HTTPTransport {
	t.Helper()
	tr, err := mcpclient.NewHTTP(mcpclient.HTTPOptions{URL: url})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = tr.Close() })
	return tr
}

const fallbackPing = `{"jsonrpc":"2.0","id":1,"method":"ping"}`

// TestSendNonJSONFallbackIsBounded is the regression test for #4282: a
// non-JSON 200 body at or under the cap passes through byte-for-byte, as
// before, and one over the cap makes Send refuse it — error, nothing pushed
// (design #4375 decision 2: never truncate, never buffer whole).
func TestSendNonJSONFallbackIsBounded(t *testing.T) {
	limit := int64(defaults.HTTPBodyLimit)
	for _, size := range []int64{16, limit - 1, limit, limit + 1, limit*4 + 123} {
		t.Run(fmt.Sprintf("bytes-%d", size), func(t *testing.T) {
			body := strings.Repeat("A", int(size)) // never valid JSON
			tr := dialTestTransport(t, plainServer(t, "text/html", body).URL)
			if size <= limit {
				if got := sendFrame(t, tr, fallbackPing); string(got) != body {
					t.Fatalf("small non-JSON body changed: got %d bytes, want %d whole", len(got), len(body))
				}
				return
			}
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			defer cancel()
			err := tr.Send(ctx, []byte(fallbackPing))
			if err == nil {
				t.Fatalf("oversized non-JSON body accepted: want an error naming the %d-byte limit", limit)
			}
			if !strings.Contains(err.Error(), "non-JSON body") || !strings.Contains(err.Error(), fmt.Sprintf("%d-byte limit", limit)) {
				t.Fatalf("oversized non-JSON body error does not name the surface and the cap: %v", err)
			}
			select {
			case got := <-recvChan(t, tr):
				t.Fatalf("oversized non-JSON body pushed %d bytes after refusal (limit %d)", len(got), limit)
			case <-time.After(200 * time.Millisecond):
			}
		})
	}
}

// TestSendEmptyNonJSONPushesNothing covers the empty-body corner of the same
// fallback: nothing to judge, nothing queued.
func TestSendEmptyNonJSONPushesNothing(t *testing.T) {
	tr := dialTestTransport(t, plainServer(t, "text/plain", "").URL)
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := tr.Send(ctx, []byte(fallbackPing)); err != nil {
		t.Fatalf("Send: %v", err)
	}
	select {
	case b := <-recvChan(t, tr):
		t.Fatalf("empty body queued a frame: %q", b)
	case <-time.After(200 * time.Millisecond):
	}
}

func recvChan(t *testing.T, tr *mcpclient.HTTPTransport) <-chan []byte {
	t.Helper()
	ch := make(chan []byte, 1)
	go func() {
		b, err := tr.Recv()
		if err == nil {
			ch <- b
		}
	}()
	return ch
}

// TestSendValidJSONUnchanged guards ordinary JSON replies under the response
// body limit.
func TestSendValidJSONUnchanged(t *testing.T) {
	for _, reply := range []string{`{"jsonrpc":"2.0","id":1,"result":{"ok":true}}`} {
		tr := dialTestTransport(t, plainServer(t, "application/json", reply).URL)
		if got := sendFrame(t, tr, fallbackPing); string(got) != reply {
			t.Fatalf("valid JSON changed: got %d bytes, want %d", len(got), len(reply))
		}
	}
}

// TestSendJSONBodyLimitRejectsOversize names the memory/resource-bound oracle:
// Send must refuse a JSON response after reading no more than the configured
// HTTPBodyLimit, instead of queuing a decoded value from an unbounded body.
func TestSendJSONBodyLimitRejectsOversize(t *testing.T) {
	limit := int(defaults.HTTPBodyLimit)
	prefix := `{"jsonrpc":"2.0","id":1,"result":{"blob":"`
	suffix := `"}}`
	reply := prefix + strings.Repeat("x", limit-len(prefix)-len(suffix)+1) + suffix
	tr := dialTestTransport(t, plainServer(t, "application/json", reply).URL)
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	err := tr.Send(ctx, []byte(fallbackPing))
	if err == nil || !strings.Contains(err.Error(), strconv.Itoa(limit)) {
		t.Fatalf("oversized JSON response error = %v, want an error naming the %d-byte limit", err, limit)
	}
}

// TestSendSSEUnchanged guards the SSE path the bound must not touch.
func TestSendSSEUnchanged(t *testing.T) {
	payload := `{"jsonrpc":"2.0","id":1,"result":{"ok":true}}`
	tr := dialTestTransport(t, plainServer(t, "text/event-stream", "data: "+payload+"\n\n").URL)
	if got := sendFrame(t, tr, fallbackPing); string(got) != payload {
		t.Fatalf("SSE payload changed: got %q, want %q", got, payload)
	}
}

// TestSendSSEEventLimitRejectsCombinedData names the resource-bound oracle:
// data lines below the scanner's line limit must still be rejected when their
// joined event payload exceeds HTTPBodyLimit, with no partial frame delivered.
func TestSendSSEEventLimitRejectsCombinedData(t *testing.T) {
	const valuesPerLine = 20000
	values := make([]string, 530000)
	for i := range values {
		values[i] = "0"
	}
	var lines []string
	for start := 0; start < len(values); start += valuesPerLine {
		end := start + valuesPerLine
		if end > len(values) {
			end = len(values)
		}
		line := strings.Join(values[start:end], ",")
		if start == 0 {
			line = `{"jsonrpc":"2.0","id":1,"result":{"values":[` + line
		}
		if end != len(values) {
			line += ","
		} else {
			line += "]}}"
		}
		lines = append(lines, "data: "+line)
	}
	tr := dialTestTransport(t, plainServer(t, "text/event-stream", strings.Join(lines, "\n")+"\n\n").URL)
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := tr.Send(ctx, []byte(fallbackPing)); err != nil {
		t.Fatalf("Send: %v", err)
	}
	type result struct {
		b   []byte
		err error
	}
	done := make(chan result, 1)
	go func() {
		b, err := tr.Recv()
		done <- result{b: b, err: err}
	}()
	select {
	case got := <-done:
		if got.err == nil || !strings.Contains(got.err.Error(), strconv.Itoa(int(defaults.HTTPBodyLimit))) {
			t.Fatalf("oversized SSE event result = (%d bytes, %v), want bounded error", len(got.b), got.err)
		}
		if len(got.b) != 0 {
			t.Fatalf("oversized SSE event emitted a partial %d-byte frame", len(got.b))
		}
	case <-ctx.Done():
		t.Fatal("timed out waiting for oversized SSE event rejection")
	}
}

// TestSendSSEEventLimitAcceptsBoundary names the resource-bound oracle:
// exactly HTTPBodyLimit bytes of event data must remain deliverable.
func TestSendSSEEventLimitAcceptsBoundary(t *testing.T) {
	limit := int(defaults.HTTPBodyLimit)
	prefix := `{"jsonrpc":"2.0","id":1,"result":{"blob":"`
	suffix := `"}}`
	payload := prefix + strings.Repeat("x", limit-len(prefix)-len(suffix)) + suffix
	tr := dialTestTransport(t, plainServer(t, "text/event-stream", "data: "+payload+"\n\n").URL)
	if got := sendFrame(t, tr, fallbackPing); string(got) != payload {
		t.Fatalf("boundary-sized SSE payload changed: got %d bytes, want %d", len(got), len(payload))
	}
}
