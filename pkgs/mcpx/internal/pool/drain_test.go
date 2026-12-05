package pool

import (
	"sync"
	"testing"
	"time"
)

func newTestDrainPool() *Pool {
	p := &Pool{}
	p.cond = sync.NewCond(&p.mu)
	return p
}

func TestDrainNonPositiveDurationReturnsImmediately(t *testing.T) {
	p := newTestDrainPool()
	for _, d := range []time.Duration{0, -time.Millisecond} {
		busy := &Instance{holders: 1}
		start := time.Now()
		if got := p.drain(busy, d); got {
			t.Fatalf("drain(holders=1, d=%v) = true, want false", d)
		}
		if elapsed := time.Since(start); elapsed > time.Second {
			t.Fatalf("drain(holders=1, d=%v) took %v, want immediate return", d, elapsed)
		}

		idle := &Instance{holders: 0}
		start = time.Now()
		if got := p.drain(idle, d); !got {
			t.Fatalf("drain(holders=0, d=%v) = false, want true", d)
		}
		if elapsed := time.Since(start); elapsed > time.Second {
			t.Fatalf("drain(holders=0, d=%v) took %v, want immediate return", d, elapsed)
		}
	}
}

func TestDrainReturnsFalseOnTimerExpiryWithSpuriousBroadcasts(t *testing.T) {
	p := newTestDrainPool()
	in := &Instance{holders: 1}

	stopBroadcast := make(chan struct{})
	broadcastDone := make(chan struct{})
	go func() {
		defer close(broadcastDone)
		ticker := time.NewTicker(5 * time.Millisecond)
		defer ticker.Stop()
		for {
			select {
			case <-stopBroadcast:
				return
			case <-ticker.C:
				p.mu.Lock()
				p.cond.Broadcast()
				p.mu.Unlock()
			}
		}
	}()

	resCh := make(chan bool, 1)
	go func() {
		resCh <- p.drain(in, 50*time.Millisecond)
	}()

	select {
	case got := <-resCh:
		close(stopBroadcast)
		<-broadcastDone
		if got {
			t.Fatalf("drain returned true while holders=%d; want false on expiry", in.holders)
		}
	case <-time.After(2 * time.Second):
		close(stopBroadcast)
		<-broadcastDone
		p.mu.Lock()
		in.holders = 0
		p.cond.Broadcast()
		p.mu.Unlock()
		<-resCh
		t.Fatal("drain missed its timer expiry wakeup and hung")
	}
}

func TestDrainReturnsTrueWhenHoldersDropBeforeTimerExpiry(t *testing.T) {
	p := newTestDrainPool()
	in := &Instance{holders: 1}

	resCh := make(chan bool, 1)
	go func() {
		resCh <- p.drain(in, 5*time.Second)
	}()

	// Allow drain to enter cond.Wait, then issue a spurious broadcast while
	// holders > 0 and verify it continues waiting.
	time.Sleep(15 * time.Millisecond)
	p.mu.Lock()
	p.cond.Broadcast()
	p.mu.Unlock()

	select {
	case got := <-resCh:
		t.Fatalf("drain returned early (%v) on spurious broadcast while holders=1", got)
	case <-time.After(25 * time.Millisecond):
	}

	// Now release the last holder and confirm drain returns true promptly.
	start := time.Now()
	p.mu.Lock()
	in.holders = 0
	p.cond.Broadcast()
	p.mu.Unlock()

	select {
	case got := <-resCh:
		if !got {
			t.Fatal("drain returned false after holders dropped to 0, want true")
		}
		if elapsed := time.Since(start); elapsed > 2*time.Second {
			t.Fatalf("drain took %v after holders reached 0, want prompt wakeup", elapsed)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("drain hung after holders dropped to 0")
	}
}

func TestDrainNeverExpiresBeforeDeadline(t *testing.T) {
	p := newTestDrainPool()
	const window = 50 * time.Millisecond
	// Allow up to 5ms for virtualized SMP cross-vCPU CLOCK_MONOTONIC (TSC) skew
	// between the test goroutine and the drain/timer goroutines.
	const clockSkewSlack = 5 * time.Millisecond
	const iterations = 10

	for i := 0; i < iterations; i++ {
		in := &Instance{holders: 1}
		start := time.Now()
		resCh := make(chan bool, 1)
		go func() {
			resCh <- p.drain(in, window)
		}()

		select {
		case got := <-resCh:
			elapsed := time.Since(start)
			if got {
				t.Fatalf("iter %d: drain returned true while holders=%d; want false", i, in.holders)
			}
			if elapsed < window-clockSkewSlack {
				t.Fatalf("iter %d: drain expired early after %v (< %v - %v)", i, elapsed, window, clockSkewSlack)
			}
		case <-time.After(2 * time.Second):
			p.mu.Lock()
			in.holders = 0
			p.cond.Broadcast()
			p.mu.Unlock()
			<-resCh
			t.Fatalf("iter %d: drain hung past deadline %v", i, window)
		}
	}
}
