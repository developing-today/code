// Package intent matches natural-language requests to declared mcpx
// operations without interpreting them as executable instructions.
package intent

import (
	"encoding/json"

	"github.com/developing-today/code/pkgs/mcpx/internal/api"
	"github.com/developing-today/code/pkgs/mcpx/internal/recipes"
)

// Argument describes one declared operation argument. Values are deliberately
// not inferred from free text in this first plan-only slice.
type Argument struct {
	Name        string          `json:"name"`
	Type        string          `json:"type"`
	In          api.In          `json:"in"`
	Required    bool            `json:"required"`
	Description string          `json:"description,omitempty"`
	Enum        []string        `json:"enum,omitempty"`
	Schema      json.RawMessage `json:"schema,omitempty"`
}

// OperationPlan is a typed description of the declared operation that best
// matches a request. It never invokes the operation.
type OperationPlan struct {
	Operation string     `json:"operation"`
	Method    string     `json:"method"`
	Path      string     `json:"path"`
	Arguments []Argument `json:"arguments"`
	Effect    string     `json:"effect"`
}

// Candidate is a declared operation and its deterministic recipe-scorer
// evidence.
type Candidate struct {
	Operation string   `json:"operation"`
	Score     int      `json:"score"`
	Why       []string `json:"why,omitempty"`
}

// Match ranks operations using the same deterministic scorer used for saved
// recipes. The caller applies the same floor and margin policy before making
// a plan.
func Match(ops []api.Op, text string, limit int) []Candidate {
	byName := make(map[string]api.Op, len(ops))
	searchable := make([]recipes.Recipe, 0, len(ops))
	for _, op := range ops {
		byName[op.Name] = op
		placeholders := make([]recipes.Placeholder, 0, len(op.Params))
		for _, param := range op.Params {
			placeholders = append(placeholders, recipes.Placeholder{
				Name: param.Name, Description: param.Desc,
			})
		}
		searchable = append(searchable, recipes.Recipe{
			Name:         op.Name,
			Summary:      op.Summary + " " + op.Description,
			Placeholders: placeholders,
			Tools:        []string{op.Method, op.Path},
		})
	}

	ranked := recipes.Match(searchable, text, limit)
	out := make([]Candidate, 0, len(ranked))
	for _, candidate := range ranked {
		if _, ok := byName[candidate.Recipe.Name]; !ok {
			continue
		}
		out = append(out, Candidate{
			Operation: candidate.Recipe.Name,
			Score:     candidate.Score,
			Why:       candidate.Why,
		})
	}
	return out
}

// Decide returns a plan only when the scorer has a clear, sufficiently strong
// winner. The plan reports declared argument types and effect metadata; it
// does not guess argument values or execute the operation.
func Decide(ops []api.Op, candidates []Candidate, floor, marginPercent int) (*OperationPlan, bool) {
	if len(candidates) == 0 || candidates[0].Score < floor {
		return nil, false
	}
	if len(candidates) > 1 && candidates[0].Score*100 < candidates[1].Score*marginPercent {
		return nil, false
	}
	var selected api.Op
	for _, op := range ops {
		if op.Name == candidates[0].Operation {
			selected = op
			break
		}
	}
	if selected.Name == "" {
		return nil, false
	}
	args := make([]Argument, 0, len(selected.Params))
	for _, param := range selected.Params {
		args = append(args, Argument{
			Name:        param.Name,
			Type:        param.Type,
			In:          param.In,
			Required:    param.Required,
			Description: param.Desc,
			Enum:        append([]string(nil), param.Enum...),
			Schema:      json.RawMessage(param.Schema),
		})
	}
	effect := "read"
	if selected.Destructive {
		effect = "destructive"
	} else if selected.Mutating || selected.Admin {
		effect = "mutates"
	}
	return &OperationPlan{
		Operation: selected.Name,
		Method:    selected.Method,
		Path:      selected.Path,
		Arguments: args,
		Effect:    effect,
	}, true
}
