package mcpserver_test

// Spec-gen conformance vectors for #27631 (parent epic #27622), Series 1 of 3:
// MCP protocol-revision negotiation and capability-gating matrix test vectors.
//
// Oracle: docs/compare/matrix-revisions.md (every method, capability field,
// content type and error code against the five published revisions), cross-
// checked against the vendored official schemas in internal/mcpspec. Where
// the hand-kept feature table in revisions.go and the schemas disagree, this
// file fails: the two are independent encodings of the same specification.
//
// TestWhichRevisionDefinesWhat (proto_test.go) already tables most features
// for a subset of revisions. This file completes the grid for the features
// it does not reach -- batching, ping, cacheable results, input-required,
// subscriptions/listen and the progress message field -- over all five
// revisions, tables Removed() (which had no coverage), and cross-checks the
// method rows against mcpspec.MethodDef.

import (
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/mcpserver"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpspec"
)

var specGen27631Revisions = []string{"2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25", "2026-07-28"}

func TestSpecGen27631FeatureMatrixCompletesTheGrid(t *testing.T) {
	// want is in specGen27631Revisions order.
	cases := []struct {
		feature mcpserver.Feature
		want    [5]bool
	}{
		// Batching lived for one revision: added in 2025-03-26, removed in
		// 2025-06-18 (matrix-revisions.md, "Batching lived for one revision").
		{mcpserver.FeatBatch, [5]bool{false, true, false, false, false}},
		// Ping is defined from 2024-11-05 until 2026-07-28 removes it; the
		// modern schema has no liveness probe.
		{mcpserver.FeatPing, [5]bool{true, true, true, true, false}},
		// ttlMs/cacheScope on cacheable results are 2026-07-28 only.
		{mcpserver.FeatCacheable, [5]bool{false, false, false, false, true}},
		// The input_required round trip replaces server-initiated requests
		// in 2026-07-28 only (docs/compare/input-required.md).
		{mcpserver.FeatInputRequired, [5]bool{false, false, false, false, true}},
		// subscriptions/listen is the 2026-07-28 replacement for
		// resources/subscribe.
		{mcpserver.FeatSubscriptionsListen, [5]bool{false, false, false, false, true}},
		// notifications/progress's message field arrived in 2025-03-26 and
		// was never removed.
		{mcpserver.FeatProgressMessage, [5]bool{false, true, true, true, true}},
	}
	for _, c := range cases {
		for i, rev := range specGen27631Revisions {
			if got := mcpserver.Defines(rev, c.feature); got != c.want[i] {
				t.Errorf("Defines(%s, %s) = %v, want %v (matrix-revisions.md)", rev, c.feature, got, c.want[i])
			}
		}
	}
}

func TestSpecGen27631RemovedMethods(t *testing.T) {
	// want is in specGen27631Revisions order. Removed is !Defines for the
	// method's feature, so a method also reports removed in revisions that
	// never defined it (notifications/elicitation/complete before
	// 2025-11-25): the gate's job is "do not serve this to that peer", and
	// that answer is the same whether the method is gone or not yet born.
	cases := []struct {
		method string
		want   [5]bool
	}{
		{"initialize", [5]bool{false, false, false, false, true}},
		{"ping", [5]bool{false, false, false, false, true}},
		{"logging/setLevel", [5]bool{false, false, false, false, true}},
		{"resources/subscribe", [5]bool{false, false, false, false, true}},
		{"resources/unsubscribe", [5]bool{false, false, false, false, true}},
		{"notifications/elicitation/complete", [5]bool{true, true, true, false, true}},
		// Never removed: served to every revision.
		{"tools/call", [5]bool{false, false, false, false, false}},
		{"tools/list", [5]bool{false, false, false, false, false}},
		// Not a method at all: not removed, just unknown.
		{"nope/nope", [5]bool{false, false, false, false, false}},
	}
	for _, c := range cases {
		for i, rev := range specGen27631Revisions {
			if got := mcpserver.Removed(rev, c.method); got != c.want[i] {
				t.Errorf("Removed(%s, %s) = %v, want %v", rev, c.method, got, c.want[i])
			}
		}
	}
}

// The feature table and the vendored schemas are two encodings of the same
// matrix. For every method that has both a Feature and a schema definition,
// they must agree in every revision.
func TestSpecGen27631MatrixMatchesVendoredSchemas(t *testing.T) {
	pairs := []struct {
		method  string
		feature mcpserver.Feature
	}{
		{"initialize", mcpserver.FeatInitialize},
		{"ping", mcpserver.FeatPing},
		{"logging/setLevel", mcpserver.FeatLoggingSetLevel},
		{"resources/subscribe", mcpserver.FeatResourceSubscribe},
		{"server/discover", mcpserver.FeatDiscover},
		{"subscriptions/listen", mcpserver.FeatSubscriptionsListen},
		{"notifications/elicitation/complete", mcpserver.FeatElicitationComplete},
		{"tasks/list", mcpserver.FeatTasks},
		{"elicitation/create", mcpserver.FeatElicitation},
	}
	for _, rev := range specGen27631Revisions {
		s, err := mcpspec.Get(rev)
		if err != nil {
			t.Fatal(err)
		}
		for _, p := range pairs {
			_, inSchema := s.MethodDef(p.method)
			if got := mcpserver.Defines(rev, p.feature); got != inSchema {
				t.Errorf("%s %s: Defines(feature %s) = %v, but schema MethodDef found = %v",
					rev, p.method, p.feature, got, inSchema)
			}
		}
	}
}

// 2026-07-28 adds required things to every exchange: _meta with the
// protocol version and client capabilities on every request
// (matrix-revisions.md). The same tools/call frame is a valid client
// request in every legacy revision, is rejected in 2026-07-28 without
// _meta, and is accepted there with the namespaced _meta keys.
func TestSpecGen27631ModernMetaRequirement(t *testing.T) {
	bare := `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"x","arguments":{}}}`
	meta := `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"x","arguments":{},` +
		`"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28",` +
		`"io.modelcontextprotocol/clientCapabilities":{}}}}`
	for _, rev := range specGen27631Revisions[:4] {
		if err := mcpspec.ValidateClientMessage(rev, []byte(bare)); err != nil {
			t.Errorf("%s: bare tools/call rejected: %v", rev, err)
		}
	}
	if err := mcpspec.ValidateClientMessage("2026-07-28", []byte(bare)); err == nil ||
		!strings.Contains(err.Error(), "_meta") {
		t.Errorf("2026-07-28: bare tools/call: err = %v, want a missing-_meta rejection", err)
	}
	if err := mcpspec.ValidateClientMessage("2026-07-28", []byte(meta)); err != nil {
		t.Errorf("2026-07-28: tools/call with _meta rejected: %v", err)
	}
}
