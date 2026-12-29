// Package textutil provides byte-budgeted text helpers for tool descriptions.
package textutil

import "unicode/utf8"

// PrefixBytes returns at most limit bytes without splitting a rune in valid
// UTF-8 input. It does not validate/repair invalid input or preserve graphemes.
func PrefixBytes(s string, limit int) string {
	if limit <= 0 {
		return ""
	}
	if len(s) <= limit {
		return s
	}
	for limit > 0 && !utf8.RuneStart(s[limit]) {
		limit--
	}
	return s[:limit]
}
