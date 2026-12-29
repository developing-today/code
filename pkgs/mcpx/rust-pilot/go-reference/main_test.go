package main

import "testing"

func TestPilotPolicyIsClientScoped(t *testing.T) {
	b := &backend{clients: map[string]map[string]bool{
		"full":    {"fanout": true, "resource": true},
		"limited": {"echo": true, "resource": true},
	}}
	if !b.allowedClient("full", "fanout") {
		t.Fatal("full client should be allowed to fan out")
	}
	if b.allowedClient("limited", "fanout") {
		t.Fatal("limited client must not be allowed to fan out")
	}
}
