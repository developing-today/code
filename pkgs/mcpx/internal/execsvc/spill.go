package execsvc

// script.resultBudget (#21058): an opt-in bound on the values a script
// hands back through emit() or as its final expression.
//
// Code Mode's promise is that only what a script returns reaches the
// caller's context. A script that returns a whole large tool result
// still spends that context in full. With a budget set, a value whose
// JSON is larger than the budget is written once to the artifact store
// -- the same store artifact() uses, so the run's artifact list,
// delivery and TTL cleanup apply to it unchanged -- and the caller gets
// a small envelope naming it instead. Nothing is cut silently: the
// envelope says it spilled, how big the value was and where it is.
//
// Printed output (console.log) is not projected here; the author asked
// for it, and exec.maxOutputBytes already bounds it.

import (
	"bytes"
	"encoding/json"
	"fmt"
	"unicode/utf8"

	"github.com/developing-today/code/pkgs/mcpx/internal/artifacts"
)

// ResultPreviewBytes is the most of a spilled value's JSON the envelope
// carries as its preview. The preview is also never longer than the
// budget, so it is always shorter than the value it describes.
const ResultPreviewBytes = 256

// SpilledResult is what replaces a value over script.resultBudget.
type SpilledResult struct {
	Spilled bool `json:"spilled"`
	// Artifact is the store's handle for the full value.
	Artifact string `json:"artifact"`
	// URI is the artifact's mcpx:// address, for callers that fetch by URI.
	URI string `json:"uri,omitempty"`
	// Bytes is the full serialized size of the value that spilled.
	Bytes int `json:"bytes"`
	// Preview is the start of the value's JSON, cut on a rune boundary.
	Preview string `json:"preview"`
}

// spillResult applies the budget to one value. It returns the value to
// hand back and, when the value spilled, the artifact that now holds it.
// A value at or under the budget, a budget <= 0, or a value that is not
// JSON is returned unchanged with no artifact. A failure to store is an
// error, and the caller keeps the value whole rather than lose it.
func spillResult(store *artifacts.Store, budget int64, v json.RawMessage, name, runID, session string) (json.RawMessage, *artifacts.Meta, error) {
	if budget <= 0 || int64(len(v)) <= budget {
		return v, nil, nil
	}
	if !json.Valid(v) {
		return v, nil, nil
	}
	if store == nil {
		return v, nil, fmt.Errorf("script.resultBudget: a %d-byte value is over the %d-byte budget, but there is no artifact store to spill it to; it is returned whole", len(v), budget)
	}
	meta, err := store.Put(bytes.NewReader(v), artifacts.PutOptions{
		Name: name, Mime: "application/json", Run: runID, Session: session,
	})
	if err != nil {
		return v, nil, fmt.Errorf("script.resultBudget: spilling a %d-byte value failed, so it is returned whole: %w", len(v), err)
	}
	env, err := json.Marshal(SpilledResult{
		Spilled:  true,
		Artifact: meta.ID,
		URI:      meta.URI,
		Bytes:    len(v),
		Preview:  previewOf(v, budget),
	})
	if err != nil {
		return v, nil, err
	}
	return env, &meta, nil
}

// previewOf is the first bytes of v, at most ResultPreviewBytes and at
// most budget, ending on a whole rune so the preview is valid text.
func previewOf(v []byte, budget int64) string {
	n := int64(ResultPreviewBytes)
	if budget < n {
		n = budget
	}
	if n >= int64(len(v)) {
		n = int64(len(v)) - 1
	}
	if n <= 0 {
		return ""
	}
	cut := v[:n]
	for len(cut) > 0 && !utf8.Valid(cut) {
		cut = cut[:len(cut)-1]
	}
	return string(cut)
}
