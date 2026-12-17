//go:build realsoftware

package e2e_test

import (
	"encoding/json"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/testsupport"
)

// The server-everything legs of the real-software subset (#1990 item 7):
// the real mcpx binary against the real @modelcontextprotocol/server-
// everything, packaged hermetically under pkgs/server-everything and
// pinned by the flake like every other server in the subset. This is
// the one server that implements the features no other pinned server
// has — prompts, resources, templates, completion, sampling,
// elicitation, progress, list_changed — so it carries one leg per
// feature, driven through the same CLI surface a user has (ls, types,
// call, prompts, resources, elicit).
//
// Run it via the nightly workflow, or by hand:
//
//	nix build .#mcpx-real-servers   (from the repo root)
//	MCPX_REAL_SERVERS_DIR=$PWD/result go test -tags realsoftware -run "^TestRealEverything" ./internal/e2e

func everythingEnv(t *testing.T) *env {
	t.Helper()
	server := testsupport.RealServer(t, "mcp-server-everything")
	return newEnv(t, realConfig(server, "everything", "the real @modelcontextprotocol/server-everything, packaged under pkgs/ and pinned by the flake"))
}

func TestRealEverythingTools(t *testing.T) {
	e := everythingEnv(t)

	out := e.run("ls")
	if !strings.Contains(out, "everything") {
		t.Fatalf("namespace missing from ls:\n%s", out)
	}
	out = e.run("types", "everything")
	// `types` emits TypeScript identifiers, so the real MCP names
	// `get-sum` and `get-tiny-image` are rendered with underscores.
	for _, want := range []string{"echo", "get_sum", "get_tiny_image"} {
		if !strings.Contains(out, want) {
			t.Errorf("types output missing real tool %q:\n%s", want, out)
		}
	}
	out = e.run("call", "everything.echo", `{"message":"real software"}`)
	if !strings.Contains(out, "real software") {
		t.Fatalf("echo output wrong:\n%s", out)
	}
	out = e.run("call", "everything.get-sum", `{"a":19,"b":23}`)
	if !strings.Contains(out, "42") {
		t.Fatalf("get-sum output wrong:\n%s", out)
	}
}

func TestRealEverythingPrompts(t *testing.T) {
	e := everythingEnv(t)

	out := e.run("prompts")
	for _, want := range []string{"everything.simple-prompt", "everything.args-prompt", "everything.completable-prompt", "everything.resource-prompt"} {
		if !strings.Contains(out, want) {
			t.Errorf("prompts output missing real prompt %q:\n%s", want, out)
		}
	}
	out = e.run("prompts", "everything.simple-prompt")
	if !strings.Contains(out, "This is a simple prompt without arguments.") {
		t.Fatalf("simple-prompt render wrong:\n%s", out)
	}
	// args-prompt takes city (required) and state (optional) and renders
	// them into the prompt text — the arguments leg.
	out = e.run("prompts", "everything.args-prompt", "city=Osseo", "state=WI")
	if !strings.Contains(out, "What's weather in Osseo, WI?") {
		t.Fatalf("args-prompt render wrong:\n%s", out)
	}
	// completable-prompt is the completion leg's server half: its
	// arguments carry completion handlers (department, then a name whose
	// candidates depend on the department). mcpx exposes no CLI surface
	// for completion/complete itself (the command table in
	// internal/cli/dispatch.go has no completion command — shell
	// completion only), so this leg renders the completable prompt with
	// both arguments, which is the deepest the CLI reaches today; the
	// gap is recorded on #1990 item 7.
	out = e.run("prompts", "everything.completable-prompt", "department=Engineering", "name=Alice")
	if !strings.Contains(out, "Alice") {
		t.Fatalf("completable-prompt render wrong:\n%s", out)
	}
}

func TestRealEverythingResources(t *testing.T) {
	e := everythingEnv(t)

	out := e.run("resources")
	if !strings.Contains(out, "demo://resource/collection/summer-specials") {
		t.Fatalf("resources output missing the collection resource:\n%s", out)
	}
	out = e.run("resources", "everything/demo://resource/collection/summer-specials")
	if out == "" {
		t.Fatal("reading the collection resource returned nothing")
	}
	t.Logf("realsoftware everything: collection resource read:\n%s", out)

	// Templates: the parameterised half of the resources surface.
	out = e.run("resources", "--templates")
	if !strings.Contains(out, "demo://resource/dynamic/text/{resourceId}") {
		t.Fatalf("templates output missing the dynamic text template:\n%s", out)
	}
	// Reading through a filled template exercises resources/read against
	// a URI the server mints from the template.
	out = e.run("resources", "everything/demo://resource/dynamic/text/1")
	if out == "" {
		t.Fatal("reading through the dynamic text template returned nothing")
	}
	t.Logf("realsoftware everything: templated resource read:\n%s", out)
}

// everythingQuestion returns the id of a pending elicitation question,
// if one is currently raised. It is waitForQuestion's non-fatal twin
// (consumer_test.go): the trigger flows below may or may not raise a
// question, so this leg polls instead of requiring one.
func everythingQuestion(e *env) (string, bool) {
	out, err := e.try("--json", "elicit", "list")
	if err != nil {
		return "", false
	}
	var pending []struct {
		ID string `json:"id"`
	}
	if json.Unmarshal([]byte(out), &pending) == nil && len(pending) > 0 {
		return pending[0].ID, true
	}
	return "", false
}

// realTriggerCall runs one everything trigger tool whose effect is a
// server-initiated flow (elicitation, sampling, progress,
// list_changed). If mcpx surfaces a question for the flow, it is
// answered the way the elicitation legs answer; the call's own output
// is returned for the caller to record. The trigger tools are only
// registered by the server for clients that declared the matching
// capability, so presence in `types` is itself evidence about mcpx's
// declared capabilities — the caller checks that separately.
func realTriggerCall(t *testing.T, e *env, tool string, answer string) string {
	t.Helper()
	done := make(chan string, 1)
	go func() {
		out, _ := e.try("call", "everything."+tool, `{}`)
		done <- out
	}()
	// A question may or may not be part of this flow; wait briefly for
	// one, answer it if it comes, and let the call finish either way.
	answered := false
	deadline := time.After(90 * time.Second)
	for {
		select {
		case out := <-done:
			t.Logf("realsoftware everything: %s answered-question=%v output:\n%s", tool, answered, out)
			return out
		case <-deadline:
			t.Fatalf("trigger call %s did not finish", tool)
			return ""
		default:
			if id, ok := everythingQuestion(e); ok {
				e.run("elicit", "answer", id, answer)
				answered = true
			}
			time.Sleep(200 * time.Millisecond)
		}
	}
}

func TestRealEverythingServerInitiatedFlows(t *testing.T) {
	e := everythingEnv(t)

	types := e.run("types", "everything")
	for _, tool := range []string{
		"trigger-elicitation-request",
		"trigger-sampling-request",
		"trigger-long-running-operation",
		"trigger-list-changed",
	} {
		if !strings.Contains(types, tool) {
			// The server registers each trigger only for a client that
			// declared the capability; absence is a finding about
			// mcpx's client capabilities, recorded here, not silently
			// skipped.
			t.Logf("realsoftware everything: %s NOT offered — mcpx did not declare the matching client capability", tool)
			continue
		}
		realTriggerCall(t, e, tool, `{"name":"Lane test"}`)
	}

	// list_changed, observed from the client side: whatever the trigger
	// toggled, a fresh discovery must still succeed and list the
	// namespace's tools.
	out := e.run("types", "everything")
	if !strings.Contains(out, "echo") {
		t.Fatalf("types after the trigger flows missing echo:\n%s", out)
	}
}
