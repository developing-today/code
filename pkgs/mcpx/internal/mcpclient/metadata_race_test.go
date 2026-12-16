package mcpclient

import (
	"context"
	"encoding/json"
	"fmt"
	"sync"
	"testing"
)

type metadataRaceTransport struct{}

func (metadataRaceTransport) Send(context.Context, []byte) error { return nil }
func (metadataRaceTransport) Recv() ([]byte, error)              { return nil, nil }
func (metadataRaceTransport) Close() error                       { return nil }
func (metadataRaceTransport) Info() string                       { return "metadata-race" }

// TestLegacyRecoveryPublishesCoherentMetadata guards the recovery-time
// handshake publication contract. Each metadata snapshot must come from one
// complete initialize result while finishLegacy repeatedly replaces it; run
// with -race to catch readers that bypass the shared publication lock.
func TestLegacyRecoveryPublishesCoherentMetadata(t *testing.T) {
	c := &Client{t: metadataRaceTransport{}}
	versions := []string{"2025-03-26", "2025-11-25"}
	want := map[string]struct {
		name, instructions, capability string
	}{
		"2025-03-26": {name: "first", instructions: "first handshake", capability: "first"},
		"2025-11-25": {name: "second", instructions: "second handshake", capability: "second"},
	}

	var wg sync.WaitGroup
	start := make(chan struct{})
	wg.Add(2)
	go func() {
		defer wg.Done()
		<-start
		for i := 0; i < 500; i++ {
			version := versions[i%len(versions)]
			w := want[version]
			ir := initResult{
				ProtocolVersion: version,
				ServerInfo:      ServerInfo{Name: w.name, Version: version},
				Capabilities:    map[string]json.RawMessage{w.capability: json.RawMessage(`{}`)},
				Instructions:    w.instructions,
			}
			if err := c.finishLegacy(context.Background(), ir); err != nil {
				t.Errorf("finishLegacy: %v", err)
				return
			}
		}
	}()
	go func() {
		defer wg.Done()
		<-start
		for i := 0; i < 1000; i++ {
			m := c.Metadata()
			w, ok := want[m.Negotiated]
			if !ok {
				if m.Negotiated == "" {
					continue // before the first settled handshake
				}
				t.Errorf("unexpected negotiated version %q", m.Negotiated)
				return
			}
			_, hasCapability := m.Capabilities[w.capability]
			if m.Era != EraLegacy || m.ServerInfo.Name != w.name || m.ServerInfo.Version != m.Negotiated || m.Instructions != w.instructions || !hasCapability || len(m.Capabilities) != 1 {
				t.Errorf("metadata mixed across handshakes: version=%q era=%q server=%+v instructions=%q capabilities=%v", m.Negotiated, m.Era, m.ServerInfo, m.Instructions, m.Capabilities)
				return
			}
			// Exercise the capability reader concurrently; its individual
			// result may belong to the immediately preceding or following
			// snapshot as recovery advances.
			_ = c.Supports(w.capability)
			if got := fmt.Sprint(m.Capabilities[w.capability]); got != "{}" {
				t.Errorf("capability payload = %s", got)
				return
			}
		}
	}()
	close(start)
	wg.Wait()
}
