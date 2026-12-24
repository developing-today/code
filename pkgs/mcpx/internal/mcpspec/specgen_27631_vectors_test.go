package mcpspec

// Spec-gen conformance vectors for #27631 (parent epic #27622), Series 3
// of 3: tool input-required and content-passthrough serialization
// boundary vectors.
//
// Oracles: docs/compare/input-required.md (the 2026-07-28 MRTR pattern:
// inputRequests may carry only elicitation/create, sampling/createMessage
// and roots/list; requestState is an opaque string handed back unchanged)
// and docs/compare/content-passthrough.md with the per-type rows of
// docs/compare/matrix-revisions.md (audio arrived in 2025-03-26,
// resource_link and structuredContent in 2025-06-18, structuredContent is
// object-only until 2026-07-28 allows any JSON value).
//
// The content rows run at the CallToolResult definition for the legacy
// revisions; 2026-07-28 has no bare CallToolResult frame (every result
// carries resultType), so its rows run through the tools/call envelope.

import (
	"strings"
	"testing"
)

var specGen27631LegacyRevisions = []string{"2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"}

// want is per revision, in Revisions() order: true means the block
// validates as a CallToolResult (legacy) / complete tools/call result
// (2026-07-28).
func TestSpecGen27631ContentPassthroughBoundaries(t *testing.T) {
	cases := []struct {
		name string
		body string // a content array element, or a full result suffix
		full bool   // body is a whole result object, not one content block
		want [5]bool
	}{
		{"text", `{"type":"text","text":"hi"}`, false, [5]bool{true, true, true, true, true}},
		{"image", `{"type":"image","data":"aGk=","mimeType":"image/png"}`, false, [5]bool{true, true, true, true, true}},
		{"audio", `{"type":"audio","data":"aGk=","mimeType":"audio/wav"}`, false, [5]bool{false, true, true, true, true}},
		{"resource_link", `{"type":"resource_link","uri":"file:///x","name":"x"}`, false, [5]bool{false, false, true, true, true}},
		{"embedded resource", `{"type":"resource","resource":{"uri":"file:///x","mimeType":"text/plain","text":"hi"}}`, false, [5]bool{true, true, true, true, true}},
		{"unknown type video", `{"type":"video","data":"aGk="}`, false, [5]bool{false, false, false, false, false}},
		{"image data not base64", `{"type":"image","data":"!!","mimeType":"image/png"}`, false, [5]bool{false, false, false, false, false}},
		{"audio without mimeType", `{"type":"audio","data":"aGk="}`, false, [5]bool{false, false, false, false, false}},
		{"resource_link without uri", `{"type":"resource_link","name":"x"}`, false, [5]bool{false, false, false, false, false}},
		{"text without text", `{"type":"text"}`, false, [5]bool{false, false, false, false, false}},
		{"structuredContent object", `{"content":[{"type":"text","text":"hi"}],"structuredContent":{"a":1}}`, true, [5]bool{false, false, true, true, true}},
		{"structuredContent number", `{"content":[{"type":"text","text":"hi"}],"structuredContent":5}`, true, [5]bool{false, false, false, false, true}},
		{"isError string", `{"content":[{"type":"text","text":"x"}],"isError":"yes"}`, true, [5]bool{false, false, false, false, false}},
	}
	for _, c := range cases {
		for i, rev := range Revisions() {
			t.Run(c.name+"/"+rev, func(t *testing.T) {
				var err error
				if rev == "2026-07-28" {
					frame := c.body
					if !c.full {
						frame = `{"content":[` + c.body + `]}`
					}
					err = ValidateServerMessage(rev, []byte(frame2026(frame)), "tools/call")
				} else {
					frame := c.body
					if !c.full {
						frame = `{"content":[` + c.body + `]}`
					}
					err = validateCallToolResult(t, rev, frame)
				}
				if got := err == nil; got != c.want[i] {
					t.Fatalf("valid = %v, want %v (err = %v)", got, c.want[i], err)
				}
			})
		}
	}
}

// frame2026 wraps a legacy-shaped result object in the 2026-07-28
// envelope: resultType "complete" plus the object's own fields.
func frame2026(resultObj string) string {
	inner := resultObj[1 : len(resultObj)-1]
	return `{"jsonrpc":"2.0","id":1,"result":{"resultType":"complete",` + inner + `}}`
}

// validateCallToolResult validates a result object against CallToolResult.
// Before 2025-06-18 structuredContent is not a defined field, so for the
// structured rows the strict verdict is the boundary: lenient validation
// ignores the undefined field in every revision. The helper therefore
// reports the strict verdict for a result carrying structuredContent and
// the plain verdict otherwise.
func validateCallToolResult(t *testing.T, rev, frame string) error {
	t.Helper()
	if !strings.Contains(frame, "structuredContent") {
		return Validate(rev, "CallToolResult", []byte(frame))
	}
	s, err := Get(rev)
	if err != nil {
		t.Fatal(err)
	}
	doc, err := decode([]byte(frame))
	if err != nil {
		t.Fatal(err)
	}
	return s.validateAt("CallToolResult", doc, "$", true)
}

func TestSpecGen27631InputRequiredBoundaries(t *testing.T) {
	const modern = "2026-07-28"
	cases := []struct {
		name, frame, method string
		wantOK              bool
	}{
		{"elicitation request", `{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required","inputRequests":{"q1":{"method":"elicitation/create","params":{"message":"m","requestedSchema":{"type":"object","properties":{}}}}},"requestState":"s"}}`, "tools/call", true},
		{"sampling request", `{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required","inputRequests":{"q1":{"method":"sampling/createMessage","params":{"messages":[],"maxTokens":10}}},"requestState":"s"}}`, "tools/call", true},
		{"roots request on prompts/get", `{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required","inputRequests":{"q1":{"method":"roots/list","params":{}}},"requestState":"s"}}`, "prompts/get", true},
		{"requestState only means retry when ready", `{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required","requestState":"s"}}`, "resources/read", true},
		{"inputRequests only", `{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required","inputRequests":{"q1":{"method":"roots/list","params":{}}}}}`, "tools/call", true},
		// The at-least-one-of rule in input-required.md binds the retry
		// request's inputResponses/requestState; the result-side schema
		// requires neither, and this row records that.
		{"neither field, result side", `{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required"}}`, "tools/call", true},
		// Only the three MRTR kinds may be asked for; a fourth method in
		// inputRequests matches no InputRequest branch.
		{"disallowed inputRequest method", `{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required","inputRequests":{"q1":{"method":"tools/call","params":{}}},"requestState":"s"}}`, "tools/call", false},
		{"elicitation without params", `{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required","inputRequests":{"q1":{"method":"elicitation/create"}},"requestState":"s"}}`, "tools/call", false},
		{"requestState not a string", `{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required","requestState":5}}`, "tools/call", false},
		// Recorded gap: input-required.md says MRTR applies to exactly
		// tools/call, prompts/get and resources/read, but the published
		// 2026-07-28 envelope union admits InputRequiredResult as the
		// answer to any method, tools/list included. Asserted as the
		// schema behaves today so a schema refresh that narrows the
		// union is a noticed change.
		{"input_required answering tools/list", `{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required","requestState":"s"}}`, "tools/list", true},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			err := ValidateServerMessage(modern, []byte(c.frame), c.method)
			if got := err == nil; got != c.wantOK {
				t.Fatalf("valid = %v, want %v (err = %v)", got, c.wantOK, err)
			}
			// The whole pattern is 2026-07-28 only: in 2025-11-25 the
			// same frame is rejected, because that revision has no
			// InputRequiredResult to discriminate to.
			if err := ValidateServerMessage("2025-11-25", []byte(c.frame), c.method); err == nil {
				t.Fatalf("2025-11-25 accepted an input_required frame: %s", c.name)
			}
		})
	}
}
