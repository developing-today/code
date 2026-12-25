package pool_test

import (
	"context"
	"testing"
	"testing/quick"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/pool"
	"github.com/developing-today/code/pkgs/mcpx/internal/testsupport"
)

// Session kill (#1931 slice 2): release detaches the caller without ending
// the instance, kill ends it. The difference only shows while the instance
// is held: ReleaseKey leaves a busy instance alone, KillKey ends it anyway.
// sessions_read observes the difference as the instance leaving the pool's
// Status (live 1 -> 0).
// ResumeKey is reattachment, not resurrection or acquisition: only the exact
// live session key is eligible, and holders remain unchanged. Oracle: the pool's
// status snapshot is the reference live-set and holder-count model.
func TestResumeKeyOnlyRenewsAnExistingSessionInstance(t *testing.T) {
	bin := testsupport.FakeMCPBinary(t)
	p := pool.New(resolved(t, bin, &config.Extras{Sharing: config.SharingShared, Scope: config.ScopeSession, Max: 2}))
	defer p.Close()
	lease, err := p.Acquire(context.Background(), config.ResolvedScope{Key: "session:s1"})
	if err != nil {
		t.Fatal(err)
	}
	before := p.Status()
	// Property oracle: only membership of the current live-key set affects
	// the result; arbitrary identities never change that set or its holders.
	if err := quick.Check(func(key string, useLive bool) bool {
		if useLive {
			key = "session:s1"
		}
		want := 0
		if key == "session:s1" {
			want = 1
		}
		n := p.ResumeKey(key)
		st := p.Status()
		return n == want && st.Live == 1 && st.Instances[0].ID == lease.InstanceID() && st.Instances[0].Holders == 1
	}, &quick.Config{MaxCount: 100}); err != nil {
		t.Fatal(err)
	}
	if p.ResumeKey("session:s1") != 1 {
		t.Fatal("live session key did not resume")
	}
	after := p.Status()
	if after.Live != before.Live || after.Instances[0].ID != before.Instances[0].ID || after.Instances[0].Holders != before.Instances[0].Holders {
		t.Fatalf("resume changed live set, instance identity, or holders: before=%+v after=%+v", before, after)
	}
	if p.ResumeKey("session:missing") != 0 || p.ResumeKey("global") != 0 {
		t.Fatal("resume accepted a missing or non-session key")
	}
	lease.Release()
	if n := p.ReleaseKey("session:s1"); n != 1 {
		t.Fatalf("release after return = %d, want 1", n)
	}
	if p.ResumeKey("session:s1") != 0 || p.Status().Live != 0 {
		t.Fatal("resume resurrected a released instance")
	}
}

// Oracle: idle reaping at the old deadline must retain a resumed instance,
// while the new deadline must still expire it. No wall-clock sleeps are needed.
func TestResumeKeyRenewsIdleLifetime(t *testing.T) {
	bin := testsupport.FakeMCPBinary(t)
	p := pool.New(resolved(t, bin, &config.Extras{Scope: config.ScopeSession, IdleTimeout: "1h"}))
	defer p.Close()
	lease, err := p.Acquire(context.Background(), config.ResolvedScope{Key: "session:s1"})
	if err != nil {
		t.Fatal(err)
	}
	lease.Release()
	oldDeadline := time.Now().Add(time.Hour)
	if p.ResumeKey("session:s1") != 1 {
		t.Fatal("idle instance was not resumed")
	}
	if p.ReapIdle(oldDeadline) != 0 {
		t.Fatal("resumed instance expired at its old deadline")
	}
	if p.ReapIdle(time.Now().Add(2*time.Hour)) != 1 {
		t.Fatal("resume permanently exempted instance from idle reaping")
	}
}

// Oracle: the live set and holder count are invariant for shared and exclusive
// busy instances. Closing the underlying client must make resume a refusal.
func TestResumeKeyPreservesBusyHoldersAndRefusesDeadClients(t *testing.T) {
	bin := testsupport.FakeMCPBinary(t)
	for _, sharing := range []config.Sharing{config.SharingShared, config.SharingExclusive} {
		t.Run(string(sharing), func(t *testing.T) {
			p := pool.New(resolved(t, bin, &config.Extras{Sharing: sharing, Scope: config.ScopeSession}))
			defer p.Close()
			lease, err := p.Acquire(context.Background(), config.ResolvedScope{Key: "session:s1"})
			if err != nil {
				t.Fatal(err)
			}
			defer lease.Release()
			for i := 0; i < 10; i++ {
				if p.ResumeKey("session:s1") != 1 {
					t.Fatal("busy instance refused")
				}
				st := p.Status()
				if st.Live != 1 || st.Instances[0].ID != lease.InstanceID() || st.Instances[0].Holders != 1 {
					t.Fatalf("resume changed live-set/holder model: %+v", st)
				}
			}
			_ = lease.Client().Close()
			if p.ResumeKey("session:s1") != 0 {
				t.Fatal("dead client resumed")
			}
		})
	}
}

// Oracle: each protocol lane is a separate instance, even at the same key.
func TestResumeKeyCountsBothProtocolLanes(t *testing.T) {
	s := newEraServer(t, "dual", nil)
	s.cfg.Protocol = "follow"
	s.cfg.Max = 4
	p := followPool(s, nil)
	defer p.Close()
	for _, version := range []string{"2026-07-28", "2025-11-25"} {
		lease, err := p.Acquire(mcpclient.WithCallerVersion(context.Background(), version), config.ResolvedScope{Key: "session:s1"})
		if err != nil {
			t.Fatal(err)
		}
		lease.Release()
	}
	if n := p.ResumeKey("session:s1"); n != 2 {
		t.Fatalf("resumed %d instances, want both protocol lanes", n)
	}
}

func TestKillKeyEndsAHeldInstanceWhileReleaseKeyDoesNot(t *testing.T) {
	bin := testsupport.FakeMCPBinary(t)
	p := pool.New(resolved(t, bin, &config.Extras{Sharing: config.SharingExclusive, Scope: config.ScopeSession, Max: 2}))
	defer p.Close()

	ctx := context.Background()
	lease, err := p.Acquire(ctx, config.ResolvedScope{Key: "s1"})
	if err != nil {
		t.Fatalf("acquire: %v", err)
	}
	if st := p.Status(); st.Live != 1 {
		t.Fatalf("want 1 live, got %d", st.Live)
	}

	// Release does not kill: the held instance stays live and stays listed.
	if n := p.ReleaseKey("s1"); n != 0 {
		t.Fatalf("ReleaseKey on a held instance must end nothing, ended %d", n)
	}
	if st := p.Status(); st.Live != 1 {
		t.Fatalf("release ended a held instance: %d live, want 1", st.Live)
	}

	// Kill ends it even though it is held, and it leaves the inventory.
	if n := p.KillKey("s1"); n != 1 {
		t.Fatalf("KillKey on a held instance must end 1, ended %d", n)
	}
	if st := p.Status(); st.Live != 0 {
		t.Fatalf("killed instance still listed: %d live, want 0", st.Live)
	}

	// Returning the stale lease after its instance was killed is a no-op,
	// not a panic and not a resurrection.
	lease.Release()
	if st := p.Status(); st.Live != 0 {
		t.Fatalf("lease return resurrected the instance: %d live", st.Live)
	}

	// An unknown key ends nothing.
	if n := p.KillKey("nope"); n != 0 {
		t.Fatalf("KillKey on an unknown key must end 0, ended %d", n)
	}
}
