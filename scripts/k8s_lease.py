"""coordination.k8s.io/v1 Lease checks (#27151).

Leader-election expiry is renewTime + leaseDurationSeconds; a lease
with no renewTime never proves liveness. API-server identity leases
(apiserver.kubernetes.io/identity) become GC-eligible one hour after
they stop renewing. Times are epoch seconds.
"""


APISERVER_IDENTITY_LABEL = "apiserver.kubernetes.io/identity"
IDENTITY_GC_WINDOW_SECONDS = 3600


class Lease:
    def __init__(self, holder="", duration_seconds=15, acquire_time=None,
                 renew_time=None, transitions=0, labels=None):
        self.holder = holder
        self.duration_seconds = duration_seconds
        self.acquire_time = acquire_time
        self.renew_time = renew_time
        self.transitions = transitions
        self.labels = labels

    def copy(self, **changes):
        state = dict(holder=self.holder,
                     duration_seconds=self.duration_seconds,
                     acquire_time=self.acquire_time,
                     renew_time=self.renew_time,
                     transitions=self.transitions,
                     labels=self.labels)
        state.update(changes)
        return Lease(**state)


def expiry(lease):
    if lease.renew_time is None:
        return None
    return lease.renew_time + lease.duration_seconds


def is_expired(lease, now):
    exp = expiry(lease)
    return exp is None or exp <= now


def heartbeat_stale(lease, now, *, max_age_seconds):
    return lease.renew_time is None or (now - lease.renew_time) > max_age_seconds


def can_acquire(lease, candidate, now):
    if not candidate:
        return False
    return (
        not lease.holder
        or lease.holder == candidate
        or is_expired(lease, now)
    )


def acquire(lease, candidate, now):
    """Return the post-acquire lease, or None if acquisition is refused."""
    if not can_acquire(lease, candidate, now):
        return None
    takeover = bool(lease.holder) and lease.holder != candidate
    return lease.copy(
        holder=candidate,
        acquire_time=now if takeover or not lease.holder else lease.acquire_time,
        renew_time=now,
        transitions=lease.transitions + (1 if takeover else 0),
    )


def release_on_exit(lease, holder):
    """Graceful leader release (ControllerManagerReleaseLeaderElectionLockOnExit).

    The holder is cleared and the duration shortened to 1s so a
    successor does not wait out the full lease term. A non-holder
    cannot release someone else's lease.
    """
    if lease.holder != holder:
        return None
    return lease.copy( holder="", duration_seconds=1)


def identity_gc_eligible(lease, now):
    """Expired apiserver identity leases are collected after 1 hour."""
    if not lease.labels or APISERVER_IDENTITY_LABEL not in lease.labels:
        return False
    if lease.renew_time is None:
        return True
    return now - lease.renew_time > IDENTITY_GC_WINDOW_SECONDS
