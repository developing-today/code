package mcpclient_test

import (
	"context"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
)

// #1602: the client surfaces upstream ttlMs/cacheScope hints instead of
// discarding them, aggregating across pages.

func TestListToolsWithHintsAggregatesPages(t *testing.T) {
	var firstReceipt time.Time
	s := newScripted(func(method string, params map[string]any) any {
		switch method {
		case "server/discover":
			return modernDiscover(params)
		case "tools/list":
			if params["cursor"] == nil {
				firstReceipt = time.Now()
				return map[string]any{
					"resultType": "complete",
					"tools":      []any{map[string]any{"name": "a"}},
					"nextCursor": "p2",
					"ttlMs":      1000,
					"cacheScope": "public",
				}
			}
			time.Sleep(150 * time.Millisecond)
			return map[string]any{
				"resultType": "complete",
				"tools":      []any{map[string]any{"name": "b"}},
				"ttlMs":      5000,
				"cacheScope": "private",
			}
		}
		return nil
	})
	c := dialModern(t, s, mcpclient.Options{})
	tools, hints, err := c.ListToolsWithHints(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	if len(tools) != 2 {
		t.Fatalf("tools = %v, want both pages", tools)
	}
	// Minimum TTL across pages wins; private on any page marks the list.
	if !hints.HasTTL || hints.TTLMs != 1000 || !hints.Private {
		t.Fatalf("hints = %+v, want {TTLMs:1000 HasTTL:true Private:true}", hints)
	}
	// The earliest absolute deadline comes from the first page's receipt,
	// not from the end of the whole sequential list.
	if want := firstReceipt.Add(time.Second); hints.FreshUntil.Before(want) || hints.FreshUntil.After(want.Add(100*time.Millisecond)) {
		t.Fatalf("FreshUntil = %v, want first page receipt %v + 1s", hints.FreshUntil, firstReceipt)
	}

	// The wrapper keeps its old shape and result.
	wrapped, err := c.ListTools(context.Background())
	if err != nil || len(wrapped) != 2 {
		t.Fatalf("ListTools wrapper = %v, %v", wrapped, err)
	}
}

func TestListToolsWithHintsAbsentPageExpiresAggregate(t *testing.T) {
	s := newScripted(func(method string, params map[string]any) any {
		switch method {
		case "server/discover":
			return modernDiscover(params)
		case "tools/list":
			if params["cursor"] == nil {
				return map[string]any{"resultType": "complete", "tools": []any{map[string]any{"name": "a"}}, "nextCursor": "p2", "ttlMs": 5000}
			}
			return map[string]any{"resultType": "complete", "tools": []any{map[string]any{"name": "b"}}}
		}
		return nil
	})
	c := dialModern(t, s, mcpclient.Options{})
	_, hints, err := c.ListToolsWithHints(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	if !hints.HasTTL || hints.TTLMs != 0 || hints.FreshUntil.IsZero() {
		t.Fatalf("hints = %+v, want absent page to make aggregate immediately stale", hints)
	}
}

func TestListResourcesWithHintsPagesTemplates(t *testing.T) {
	s := newScripted(func(method string, params map[string]any) any {
		switch method {
		case "server/discover":
			return modernDiscover(params)
		case "resources/list":
			return map[string]any{
				"resultType": "complete",
				"resources":  []any{map[string]any{"uri": "demo://a", "name": "a"}},
				"ttlMs":      9000,
				"cacheScope": "public",
			}
		case "resources/templates/list":
			if params["cursor"] == nil {
				return map[string]any{
					"resultType":        "complete",
					"resourceTemplates": []any{map[string]any{"uriTemplate": "demo://t/{id}", "name": "t1"}},
					"nextCursor":        "t2",
					"ttlMs":             3000,
				}
			}
			return map[string]any{
				"resultType":        "complete",
				"resourceTemplates": []any{map[string]any{"uriTemplate": "demo://u/{id}", "name": "t2"}},
				"ttlMs":             2000,
			}
		}
		return nil
	})
	c := dialModern(t, s, mcpclient.Options{})
	res, hints, err := c.ListResourcesWithHints(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	// The template from page 2 must surface -- before #1602 templates were
	// fetched in a single unpaged call and page 2 was silently dropped.
	names := map[string]bool{}
	for _, r := range res {
		names[r.Name] = true
	}
	if !names["a"] || !names["t1"] || !names["t2"] {
		t.Fatalf("resources = %v, want a, t1 and page-2 template t2", res)
	}
	// Aggregation spans both lists: the smallest TTL across resources and
	// paginated templates is 2000.
	if !hints.HasTTL || hints.TTLMs != 2000 || hints.Private {
		t.Fatalf("hints = %+v, want {TTLMs:2000 HasTTL:true Private:false}", hints)
	}
}

func TestListPromptsWithHintsAbsent(t *testing.T) {
	s := newScripted(func(method string, params map[string]any) any {
		switch method {
		case "server/discover":
			return modernDiscover(params)
		case "prompts/list":
			return map[string]any{
				"resultType": "complete",
				"prompts":    []any{map[string]any{"name": "p1"}},
			}
		}
		return nil
	})
	c := dialModern(t, s, mcpclient.Options{})
	prompts, hints, err := c.ListPromptsWithHints(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	if len(prompts) != 1 {
		t.Fatalf("prompts = %v", prompts)
	}
	// An absent TTL is immediately stale, just like explicit zero/negative.
	if !hints.HasTTL || hints.TTLMs != 0 || hints.Private || hints.FreshUntil.IsZero() {
		t.Fatalf("hints = %+v, want an immediately stale absent-TTL hint", hints)
	}
}
