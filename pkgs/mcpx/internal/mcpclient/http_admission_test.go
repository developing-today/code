package mcpclient

import (
	"context"
	"io"
	"net/http"
	"net/http/httptrace"
	"strings"
	"testing"
)

type admissionRoundTripper func(*http.Request) (*http.Response, error)

func (f admissionRoundTripper) RoundTrip(req *http.Request) (*http.Response, error) {
	return f(req)
}

func TestLegacyAdmissionHoldsUntilRequestIsWritten(t *testing.T) {
	started := make(chan struct{})
	writeRequest := make(chan struct{})
	transport := &HTTPTransport{
		url: "http://example.test/mcp",
		hc: &http.Client{Transport: admissionRoundTripper(func(req *http.Request) (*http.Response, error) {
			close(started)
			<-writeRequest
			if trace := httptrace.ContextClientTrace(req.Context()); trace != nil && trace.WroteRequest != nil {
				trace.WroteRequest(httptrace.WroteRequestInfo{})
			}
			return &http.Response{
				StatusCode: http.StatusAccepted,
				Header:     make(http.Header),
				Body:       io.NopCloser(strings.NewReader("")),
				Request:    req,
			}, nil
		})},
		closed: make(chan struct{}),
	}
	gate := newLegacySessionGate()
	if err := gate.acquireRead(context.Background()); err != nil {
		t.Fatal(err)
	}
	gate.mu.Lock()
	changed := gate.changed
	gate.mu.Unlock()

	sendDone := make(chan error, 1)
	go func() {
		sendDone <- transport.sendAdmitted(context.Background(), []byte(`{"jsonrpc":"2.0","method":"notifications/initialized"}`), func(legacySessionIdentity) {
			gate.releaseRead()
		})
	}()
	<-started

	writerAcquired := make(chan struct{})
	finishRecovery := make(chan struct{})
	writerDone := make(chan error, 1)
	go func() {
		if err := gate.acquireWrite(context.Background()); err != nil {
			writerDone <- err
			return
		}
		close(writerAcquired)
		<-finishRecovery
		gate.releaseWrite()
		writerDone <- nil
	}()
	<-changed // acquireWrite has registered and either acquired or is waiting
	gate.mu.Lock()
	writer := gate.writer
	waitingWriters := gate.waitingWriters
	gate.mu.Unlock()
	if writer {
		t.Fatal("recovery acquired the gate before the request write")
	}
	if waitingWriters != 1 {
		t.Fatalf("waiting writers = %d, want 1", waitingWriters)
	}
	select {
	case <-writerAcquired:
		t.Fatal("recovery acquired the gate before the request write")
	default:
	}

	close(writeRequest)
	select {
	case <-writerAcquired:
	case err := <-writerDone:
		t.Fatalf("recovery returned without acquiring the gate (err=%v)", err)
	}
	close(finishRecovery)
	if err := <-writerDone; err != nil {
		t.Fatal(err)
	}
	if err := <-sendDone; err != nil {
		t.Fatal(err)
	}
}
