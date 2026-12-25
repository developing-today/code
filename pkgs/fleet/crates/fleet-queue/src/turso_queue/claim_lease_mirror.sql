CREATE TRIGGER IF NOT EXISTS claim_lease_mirror
AFTER UPDATE OF status, worker_id, claimed_at, lease_until ON tasks
WHEN NEW.status = 'claimed' AND NEW.worker_id IS NOT NULL
 AND NEW.lease_until IS NOT NULL
 AND (OLD.status <> 'claimed'
      OR NEW.worker_id IS NOT OLD.worker_id
      OR NEW.claimed_at IS NOT OLD.claimed_at)
BEGIN
    INSERT INTO leases (task_id, worker_id, lease_until, heartbeat_at)
    VALUES (NEW.id, NEW.worker_id, NEW.lease_until, NEW.updated_at)
    ON CONFLICT(task_id) DO UPDATE SET worker_id = excluded.worker_id,
        lease_until = excluded.lease_until, heartbeat_at = excluded.heartbeat_at;
END
