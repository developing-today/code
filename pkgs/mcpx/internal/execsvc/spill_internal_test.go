package execsvc

import (
	"encoding/json"
	"strings"
	"testing"
	"time"
	"unicode/utf8"

	"github.com/developing-today/code/pkgs/mcpx/internal/artifacts"
)

func budgetStore(t *testing.T) *artifacts.Store {
	t.Helper()
	s, err := artifacts.Open(artifacts.Options{Dir: t.TempDir(), TTL: time.Hour})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = s.Close() })
	return s
}

// jsonOfSize is a JSON string value whose serialized form is exactly n bytes.
func jsonOfSize(t *testing.T, n int) json.RawMessage {
	t.Helper()
	if n < 2 {
		t.Fatalf("a JSON string needs at least 2 bytes, asked for %d", n)
	}
	v := json.RawMessage(`"` + strings.Repeat("x", n-2) + `"`)
	if len(v) != n || !json.Valid(v) {
		t.Fatalf("fixture is %d bytes, valid=%v", len(v), json.Valid(v))
	}
	return v
}

// The boundary oracle from #21058: a value exactly at the budget passes
// through untouched, and one byte more spills.
func TestResultBudgetBoundary(t *testing.T) {
	st := budgetStore(t)
	const budget = 100

	at := jsonOfSize(t, budget)
	out, meta, err := spillResult(st, budget, at, "result.json", "run-1", "s")
	if err != nil || meta != nil || string(out) != string(at) {
		t.Fatalf("a value at the budget must pass through: out=%s meta=%v err=%v", out, meta, err)
	}

	over := jsonOfSize(t, budget+1)
	out, meta, err = spillResult(st, budget, over, "result.json", "run-1", "s")
	if err != nil || meta == nil {
		t.Fatalf("budget+1 must spill: meta=%v err=%v", meta, err)
	}
	var env SpilledResult
	if err := json.Unmarshal(out, &env); err != nil {
		t.Fatalf("the replacement is not an envelope: %v: %s", err, out)
	}
	if !env.Spilled || env.Artifact != meta.ID || env.URI != meta.URI {
		t.Fatalf("envelope does not name its artifact: %+v vs %+v", env, meta)
	}
	if env.Bytes != len(over) {
		t.Fatalf("envelope bytes = %d, want the real serialized size %d", env.Bytes, len(over))
	}
	if len(env.Preview) == 0 || len(env.Preview) > budget || len(env.Preview) >= len(over) {
		t.Fatalf("preview is %d bytes; want non-empty, within the budget and shorter than the value", len(env.Preview))
	}
	if !strings.HasPrefix(string(over), env.Preview) {
		t.Fatalf("preview %q is not the start of the value", env.Preview)
	}
	// The artifact holds the whole value, under this run, readable through
	// the store like any artifact() upload.
	got, m, err := st.Bytes(meta.ID)
	if err != nil || string(got) != string(over) {
		t.Fatalf("stored bytes differ from the value: err=%v", err)
	}
	if m.Run != "run-1" || m.Mime != "application/json" {
		t.Fatalf("stored meta = %+v", m)
	}
}

// A preview stays bounded for large values and is cut on a rune boundary.
func TestResultBudgetPreviewIsBoundedAndValidText(t *testing.T) {
	st := budgetStore(t)
	big := json.RawMessage(`"` + strings.Repeat("é", 100_000) + `"`)
	out, meta, err := spillResult(st, 1000, big, "result.json", "r", "s")
	if err != nil || meta == nil {
		t.Fatalf("spill: meta=%v err=%v", meta, err)
	}
	var env SpilledResult
	if err := json.Unmarshal(out, &env); err != nil {
		t.Fatal(err)
	}
	if len(env.Preview) > ResultPreviewBytes || !utf8.ValidString(env.Preview) {
		t.Fatalf("preview is %d bytes, valid=%v", len(env.Preview), utf8.ValidString(env.Preview))
	}
	if len(out) > 1024 {
		t.Fatalf("the envelope for a %d-byte value is %d bytes", len(big), len(out))
	}
}

// Off by default: a zero or negative budget leaves every value as it is.
func TestResultBudgetOffLeavesValuesAlone(t *testing.T) {
	st := budgetStore(t)
	v := jsonOfSize(t, 10_000)
	for _, b := range []int64{0, -1} {
		out, meta, err := spillResult(st, b, v, "result.json", "r", "s")
		if err != nil || meta != nil || string(out) != string(v) {
			t.Fatalf("budget %d changed the value: meta=%v err=%v", b, meta, err)
		}
	}
	if list, err := st.List(artifacts.Filter{Run: "r"}); err != nil || len(list) != 0 {
		t.Fatalf("an off budget stored something: %v %v", list, err)
	}
}

// Without a store the value is never cut: it comes back whole, with an
// error the run reports as a warning.
func TestResultBudgetWithoutAStoreKeepsTheValue(t *testing.T) {
	v := jsonOfSize(t, 500)
	out, meta, err := spillResult(nil, 100, v, "result.json", "r", "s")
	if err == nil || meta != nil || string(out) != string(v) {
		t.Fatalf("no store: out changed=%v meta=%v err=%v", string(out) != string(v), meta, err)
	}
}
