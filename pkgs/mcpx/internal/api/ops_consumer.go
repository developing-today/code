package api

// consumerOps are the operations behind the things mcpx asks for itself:
// a deterministic explanation of a failing script, the recipes that make a
// repeated request free, and the one endpoint that turns a request in words
// into a script.
//
// They are declared here, in their own file, for the same reason every other
// operation is declared in this package: a route, an MCP tool and an OpenAPI
// entry that are written separately drift, and the drift is invisible until
// somebody asks for the thing that was forgotten.
func consumerOps() []Op {
	return []Op{
		{
			Name: "diagnose", Method: "POST", Path: "/v1/diagnose",
			Permission: PermissionRead,
			Command:    "diagnose",
			Summary:    "Explain what is wrong with a script, deterministically",
			Description: "Compares every tool call in the source against the schemas the " +
				"configured servers publish now, and against what those schemas " +
				"used to be. The answer names the tool, the argument at fault, " +
				"what changed in that tool's schema and when, the line as written " +
				"and the minimum that works. No model is involved: the facts are " +
				"ones mcpx already holds.",
			Params: []Param{
				{Name: "source", In: InBody, Type: "string", Required: true,
					Desc: "the script to check"},
				{Name: "session", In: InBody, Type: "string",
					Desc: "the caller's session id, for the record"},
				{Name: "repair", In: InBody, Type: "boolean",
					Desc: "attempt automatic script repair if errors are detected"},
			},
		},
		{
			Name: "catalog_history", Method: "GET", Path: "/v1/catalog/history",
			Permission: PermissionRead,
			CLI:        "history",
			Summary:    "What changed in the tool schemas, and when",
			Description: "mcpx records every tool's schema each time it reads one, so a " +
				"diagnostic can say `options became required on the twentieth` " +
				"rather than `the arguments are wrong`. This is that record.",
			Params: []Param{
				{Name: "tool", In: InQuery, Type: "string",
					Desc: "restrict to one namespace.tool"},
			},
		},
		{
			Name: "recipes_list", Method: "GET", Path: "/v1/recipes",
			Permission: PermissionRead,
			Command:    "recipes list",
			Summary:    "Saved scripts, with the placeholders each takes",
			Description: "A recipe is a saved script that declares its own holes with " +
				"`// @param name:type = default`. With q set, the list is ranked " +
				"against the request by a deterministic score over the name, the " +
				"description, the placeholder names and the tools it calls.",
			Params: []Param{
				{Name: "q", In: InQuery, Type: "string",
					Desc: "rank against this request instead of listing everything"},
				{Name: "limit", In: InQuery, Type: "integer", Desc: "how many ranked candidates"},
			},
		},
		{
			Name: "recipe_get", Method: "GET", Path: "/v1/recipes/{name}",
			Permission:  PermissionRead,
			Command:     "recipes show",
			Summary:     "One recipe, with its source",
			Description: "Everything the listing carries, plus the script itself.",
			Params: []Param{
				{Name: "name", In: InPath, Type: "string", Required: true, Desc: "the recipe's name"},
			},
		},
		{
			Name: "recipe_save", Method: "POST", Path: "/v1/recipes/{name}",
			Permission: PermissionRun,
			Command:    "recipes save",
			Summary:    "Save a script as a recipe",
			Description: "Writes the source into the nearest project scripts directory, " +
				"where `mcpx run <name>` and every recipe route will find it. This " +
				"is how a generated script that worked stops being generated.",
			Mutating: true,
			Params: []Param{
				{Name: "name", In: InPath, Type: "string", Required: true, Desc: "the recipe's name; saving over an existing one replaces it"},
				{Name: "source", In: InBody, Type: "string", Required: true, Desc: "the recipe's source, as TypeScript"},
				{Name: "overwrite", In: InBody, Type: "boolean",
					Desc: "replace an existing recipe of this name"},
			},
		},
		{
			Name: "recipe_remove", Method: "DELETE", Path: "/v1/recipes/{name}",
			// Not Idempotent: each remove can expose a same-name recipe
			// shadowed in a farther directory, so repeating the identical
			// request deletes that one too (#21338). A client must not
			// retry it without asking.
			Permission: PermissionAdmin,
			Command:    "recipes remove",
			Summary:    "Remove a saved recipe",
			Description: "Deletes the visible recipe file from the directory that " +
				"defines it. If a same-name recipe is shadowed in a farther directory, " +
				"that recipe becomes visible after removal.",
			Admin: true, Mutating: true, Destructive: true,
			Params: []Param{
				{Name: "name", In: InPath, Type: "string", Required: true, Desc: "the recipe to remove"},
			},
		},
		{
			Name: "recipe_run", Method: "POST", Path: "/v1/recipes/{name}/run",
			Permission: PermissionRun,
			Command:    "recipes run",
			Summary:    "Run a recipe with its placeholders filled in",
			Description: "Placeholders that are not supplied and have no default are " +
				"asked for as one form through the question broker, with a " +
				"deadline. With autonomy=propose the rendered source comes back " +
				"without running, which is the safer thing to do first.",
			Mutating: true,
			Params: []Param{
				{Name: "name", In: InPath, Type: "string", Required: true, Desc: "the recipe to run"},
				{Name: "placeholders", In: InBody, Type: "object",
					Desc:   "values by placeholder name",
					Schema: `{"type":"object","additionalProperties":true}`},
				{Name: "autonomy", In: InBody, Type: "string", Enum: []string{"propose", "run"},
					Desc: "propose renders and returns the script; run executes it (the default here)"},
				{Name: "session", In: InBody, Type: "string", Desc: "the session to run it in, so it reaches that session's servers"},
			},
		},
		{
			Name: "intent", Method: "POST", Path: "/v1/intent",
			Permission: PermissionRun,
			Command:    "prompt",
			Summary:    "A request in words, a script back",
			Description: "By default, matches a recipe first, deterministically and for nothing. " +
				"With scope=ops, returns a typed plan for a declared operation without executing it. Only " +
				"when nothing matches does it ask the configured model or the " +
				"caller-supplied provider/model to write a script. With no answerer, it " +
				"returns the ranked recipes and says plainly that no model is " +
				"available. By default it proposes -- returns the script rather than running " +
				"it, because generated code runs with your credentials. " +
				"`mcpx prompt` is this operation; the name differs because " +
				"POST /v1/prompt already renders an upstream server's prompt.",
			Mutating: true,
			Params: []Param{
				{Name: "prompt", In: InBody, Type: "string", Required: true,
					Desc: "what you want done, in words"},
				{Name: "scope", In: InBody, Type: "string", Enum: []string{"recipes", "ops"},
					Desc: "recipes (default) matches saved scripts; ops returns a plan for a declared operation without executing it"},
				{Name: "autonomy", In: InBody, Type: "string", Enum: []string{"propose", "run"},
					Desc: "propose returns the program; run executes it; absent means the caller's prompt.autonomy"},
				{Name: "placeholders", In: InBody, Type: "object",
					Desc:   "values for a matched recipe's placeholders",
					Schema: `{"type":"object","additionalProperties":true}`},
				{Name: "session", In: InBody, Type: "string", Desc: "the session the intent belongs to, so its servers and history are the session's"},
				{Name: "provider", In: InBody, Type: "string", Desc: "provider slug for caller-supplied generation; omit to use the configured provider"},
				{Name: "model", In: InBody, Type: "string", Desc: "model identifier for caller-supplied generation; omit to use the configured default"},
			},
		},
	}
}
