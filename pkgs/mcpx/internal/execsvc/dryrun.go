package execsvc

import (
	"encoding/json"
	"sort"
	"strings"
)

// SyntheticResult builds the result a dry run returns for a call it
// intercepted (#1927): an MCP tool result whose structured content is
// synthesised from the tool's declared outputSchema, so a script
// written against the real shape keeps running and the caller can
// see what would have been called. A tool that declares no
// outputSchema gets a marked placeholder object rather than an
// invented shape: any value is valid where no schema constrains it,
// and the marker says plainly that the value is synthetic.
//
// Synthesis is deterministic: the same schema always produces the
// same value (zero values per type, the first enum member, object
// properties in sorted order), so two dry runs of one script are
// comparable byte for byte.
func SyntheticResult(outputSchema json.RawMessage) json.RawMessage {
	var structured any
	if len(outputSchema) > 0 {
		var schema map[string]any
		if json.Unmarshal(outputSchema, &schema) == nil {
			structured = synthValue(schema, schema)
		}
	}
	if len(outputSchema) == 0 {
		structured = map[string]any{"dryRun": true}
	}
	text, err := json.Marshal(structured)
	if err != nil {
		text = []byte(`{"dryRun":true}`)
	}
	out, err := json.Marshal(map[string]any{
		"content":           []any{map[string]any{"type": "text", "text": string(text)}},
		"structuredContent": structured,
		"isError":           false,
		"dryRun":            true,
	})
	if err != nil {
		return json.RawMessage(`{"content":[{"type":"text","text":"dry run"}],"isError":false,"dryRun":true}`)
	}
	return out
}

// synthValue is the deterministic zero value of one JSON Schema.
func synthValue(schema, document map[string]any) any {
	if schema == nil {
		return nil
	}
	if ref, ok := schema["$ref"].(string); ok && strings.HasPrefix(ref, "#/") {
		resolved := document
		for _, part := range strings.Split(strings.TrimPrefix(ref, "#/"), "/") {
			part = strings.ReplaceAll(strings.ReplaceAll(part, "~1", "/"), "~0", "~")
			next, ok := resolved[part].(map[string]any)
			if !ok {
				resolved = nil
				break
			}
			resolved = next
		}
		if resolved != nil {
			return synthValue(resolved, document)
		}
	}
	if enum, ok := schema["enum"].([]any); ok && len(enum) > 0 {
		return enum[0]
	}
	for _, key := range []string{"anyOf", "oneOf"} {
		if branches, ok := schema[key].([]any); ok && len(branches) > 0 {
			for _, branch := range branches {
				if candidate, ok := branch.(map[string]any); ok {
					return synthValue(candidate, document)
				}
			}
		}
	}
	if branches, ok := schema["allOf"].([]any); ok && len(branches) > 0 {
		merged := map[string]any{}
		for _, branch := range branches {
			if part, ok := branch.(map[string]any); ok {
				merged = mergeSchemas(merged, part)
			}
		}
		merged = mergeSchemas(merged, schema)
		delete(merged, "allOf")
		return synthValue(merged, document)
	}
	typ, _ := schema["type"].(string)
	if types, ok := schema["type"].([]any); ok && len(types) > 0 {
		// Union schemas use their first declared type, keeping synthesis deterministic.
		typ, _ = types[0].(string)
	}
	switch typ {
	case "object":
		props, _ := schema["properties"].(map[string]any)
		out := make(map[string]any, len(props))
		names := make([]string, 0, len(props))
		for name := range props {
			names = append(names, name)
		}
		sort.Strings(names)
		for _, name := range names {
			sub, _ := props[name].(map[string]any)
			out[name] = synthValue(sub, document)
		}
		return out
	case "array":
		return []any{}
	case "string":
		return ""
	case "integer", "number":
		return 0
	case "boolean":
		return false
	case "null":
		return nil
	}
	// No type: a schema with properties is an object in practice.
	if props, ok := schema["properties"].(map[string]any); ok && len(props) > 0 {
		return synthValue(map[string]any{"type": "object", "properties": props}, document)
	}
	return map[string]any{"dryRun": true}
}

// mergeSchemas combines the object constraints commonly used by allOf.
func mergeSchemas(a, b map[string]any) map[string]any {
	out := make(map[string]any, len(a)+len(b))
	for k, v := range a {
		out[k] = v
	}
	for k, v := range b {
		if k == "properties" {
			left, _ := out[k].(map[string]any)
			right, _ := v.(map[string]any)
			props := make(map[string]any, len(left)+len(right))
			for name, schema := range left {
				props[name] = schema
			}
			for name, schema := range right {
				props[name] = schema
			}
			out[k] = props
		} else if k == "required" {
			left, _ := out[k].([]any)
			right, _ := v.([]any)
			seen := map[string]bool{}
			values := []any{}
			for _, item := range append(left, right...) {
				if name, ok := item.(string); ok && !seen[name] {
					seen[name] = true
					values = append(values, name)
				}
			}
			out[k] = values
		} else if _, exists := out[k]; !exists {
			out[k] = v
		}
	}
	return out
}
