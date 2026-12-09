package execsvc_test

import (
	"context"
	"encoding/json"
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/codegen"
	"github.com/developing-today/code/pkgs/mcpx/internal/execsvc"
	"github.com/developing-today/code/pkgs/mcpx/internal/runner"
)

// #21058 through a real run: with script.resultBudget set, a large emit
// becomes the spill envelope in both the frame and the Result, its
// artifact is listed with the run's artifacts, and printed output is
// left exactly as it was.
func TestResultBudgetSpillsALargeEmitAndLeavesConsoleAlone(t *testing.T) {
	svc := service(t, store(t))
	svc.Limits.ResultBudget = 1000
	svc.Limits.StdoutLimit = 0
	res, frames := run(t, svc, `
import { emit, installGlobals } from "./mcpx-client.ts";
installGlobals();
emit({ small: true });
emit({ big: "y".repeat(5000) });
console.log("p".repeat(5000));
`, execsvc.Options{})

	if res.Error != "" {
		t.Fatalf("run failed: %s", res.Error)
	}
	if len(res.Emits) != 2 || string(res.Emits[0]) != `{"small":true}` {
		t.Fatalf("emits = %s", res.Emits)
	}
	var env execsvc.SpilledResult
	if err := json.Unmarshal(res.Emits[1], &env); err != nil || !env.Spilled {
		t.Fatalf("the large emit should be an envelope, got %s (%v)", res.Emits[1], err)
	}
	if env.Bytes != len(`{"big":""}`)+5000 {
		t.Fatalf("envelope bytes = %d", env.Bytes)
	}
	found := false
	for _, a := range res.Artifacts {
		if a.ID == env.Artifact {
			found = true
		}
	}
	if !found {
		t.Fatalf("the spilled artifact %s is not in the run's artifacts %+v", env.Artifact, res.Artifacts)
	}
	if strings.Count(res.Stdout, "p") < 5000 {
		t.Fatalf("console.log output must not be projected; stdout is %d bytes", len(res.Stdout))
	}
	var emitFrames []string
	for _, f := range frames {
		if f.Type == execsvc.FrameEmit {
			emitFrames = append(emitFrames, string(f.Value))
		}
	}
	if len(emitFrames) != 2 || emitFrames[1] != string(res.Emits[1]) {
		t.Fatalf("the emit frame must carry the envelope, got %v", emitFrames)
	}
}

// The final expression is projected too, and the token-cost note for the
// PR: the bytes a caller's context receives for a ~550KB result (under
// the generated client's 1 MiB final-value limit, past which a final
// crosses in inspected form), without and with a 256KiB budget.
func TestResultBudgetSpillsALargeFinalExpression(t *testing.T) {
	needRuntime(t)
	module := codegen.Module(nil, "http://127.0.0.1:1", "")
	runFinal := func(budget int64) *execsvc.Result {
		t.Helper()
		svc := service(t, store(t))
		svc.Limits.ResultBudget = budget
		res, err := svc.RunWith(context.Background(), runner.Options{
			Source:       `const rows = []; for (let i = 0; i < 10000; i++) rows.push({ id: i, name: "row-" + i, pad: "z".repeat(20) }); rows`,
			ClientSource: module, Permissions: "all",
		}, execsvc.Options{Output: execsvc.OutputStructured}, func(execsvc.Frame) error { return nil })
		if err != nil || res == nil || res.Error != "" {
			t.Fatalf("run: err=%v res=%+v", err, res)
		}
		return res
	}
	size := func(res *execsvc.Result) int {
		b, err := json.Marshal(res.Result)
		if err != nil {
			t.Fatal(err)
		}
		return len(b)
	}

	off := runFinal(0)
	if rows, ok := off.Result.([]any); !ok || len(rows) != 10000 {
		t.Fatalf("with the budget off the final value must come back whole, got %T", off.Result)
	}
	on := runFinal(256 * 1024)
	m, ok := on.Result.(map[string]any)
	if !ok || m["spilled"] != true || m["artifact"] == "" {
		t.Fatalf("over the budget the final value must be the envelope, got %T", on.Result)
	}
	if int(m["bytes"].(float64)) != size(off) {
		t.Fatalf("envelope bytes = %v, want the real size %d", m["bytes"], size(off))
	}
	t.Logf("TOKEN-COST #21058: result bytes in caller context: budget off = %d, script.resultBudget=256KiB = %d", size(off), size(on))
}
