package daemon

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

// Oracle: decision 0002 permits returning a plan only at propose or above;
// the daemon ceiling clamps both request levels, and no level executes ops.
func TestHandleIntentOpsHonorsAutonomyCeiling(t *testing.T) {
	schema, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatal(err)
	}
	for _, ceiling := range []string{"off", "advise", "ask", "propose", "apply", "run"} {
		for _, requested := range []string{"propose", "run"} {
			t.Run(ceiling+"/"+requested, func(t *testing.T) {
				s := &Server{set: settings.NewSet(schema).WithOverrides(map[string]string{
					"autonomy.max": ceiling,
				}, "test")}
				req := httptest.NewRequest(http.MethodPost, "/v1/intent", strings.NewReader(
					`{"scope":"ops","prompt":"show status","autonomy":"`+requested+`"}`))
				w := httptest.NewRecorder()
				s.handleIntent(w, req)
				if w.Code != http.StatusOK {
					t.Fatalf("status = %d: %s", w.Code, w.Body.String())
				}
				var got resolution
				if err := json.Unmarshal(w.Body.Bytes(), &got); err != nil {
					t.Fatal(err)
				}
				wantPlan := settings.AutonomyAtLeast(ceiling, "propose")
				if (got.OperationPlan != nil) != wantPlan {
					t.Errorf("plan presence = %t, want %t at ceiling %s: %s", got.OperationPlan != nil, wantPlan, ceiling, w.Body.String())
				}
				if got.Result != nil || got.Generated || got.Source != "" {
					t.Errorf("ops scope executed or generated: %s", w.Body.String())
				}
				if !settings.AutonomyAtLeast(ceiling, requested) && (got.Autonomy != ceiling || got.ClampedBy != "autonomy.max (runtime:test)") {
					t.Errorf("missing ceiling evidence: %s", w.Body.String())
				}
			})
		}
	}
}
