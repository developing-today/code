package mcpclient

import (
	"context"
	"sync"
	"testing"
)

// TestAnswerNegotiatedSnapshotRace guards sampling-era reads while a legacy
// recovery publishes replacement metadata. Run with -race: answer must take
// the version and era from the same synchronized handshake snapshot.
func TestAnswerNegotiatedSnapshotRace(t *testing.T) {
	c := &Client{}
	versions := []string{"2025-06-18", "2025-11-25"}
	var wg sync.WaitGroup
	wg.Add(2)
	go func() {
		defer wg.Done()
		for i := 0; i < 200; i++ {
			v := versions[i%len(versions)]
			c.publishMetadata(ClientMetadata{Era: EraLegacy, Negotiated: v})
		}
	}()
	go func() {
		defer wg.Done()
		for i := 0; i < 200; i++ {
			if _, rerr := c.answer(context.Background(), "ping", nil); rerr != nil {
				t.Errorf("answer ping: %v", rerr)
				return
			}
		}
	}()
	wg.Wait()
	if got := c.Metadata().Negotiated; got != "2025-06-18" && got != "2025-11-25" {
		t.Errorf("metadata negotiated version = %q, want a published version", got)
	}
}
