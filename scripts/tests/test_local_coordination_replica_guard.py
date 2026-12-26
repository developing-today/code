import importlib.util, pathlib, unittest

spec = importlib.util.spec_from_file_location(
    "local_coordination_replica_guard",
    pathlib.Path(__file__).parent.parent.joinpath(
        "local_coordination_replica_guard.py"
    ),
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class T(unittest.TestCase):
    def test_0(self):
        ok = {
            "db_down": True,
            "replica_available": True,
            "replica_age_s": 10,
            "checksum_verified": True,
            "schema_version": 3,
            "db_schema_version": 3,
        }
        assert m.audit(ok) == []

    def test_1(self):
        ok = {
            "db_down": True,
            "replica_available": True,
            "replica_age_s": 10,
            "checksum_verified": True,
            "schema_version": 3,
            "db_schema_version": 3,
        }
        assert any("no local replica" in x for x in m.audit({"db_down": True}))

    def test_2(self):
        ok = {
            "db_down": True,
            "replica_available": True,
            "replica_age_s": 10,
            "checksum_verified": True,
            "schema_version": 3,
            "db_schema_version": 3,
        }
        assert any("stale" in x for x in m.audit(dict(ok, replica_age_s=301)))

    def test_3(self):
        ok = {
            "db_down": True,
            "replica_available": True,
            "replica_age_s": 10,
            "checksum_verified": True,
            "schema_version": 3,
            "db_schema_version": 3,
        }
        assert any(
            "idempotency" in x for x in m.audit(dict(ok, writes_queued_offline=True))
        )

    def test_4(self):
        ok = {
            "db_down": True,
            "replica_available": True,
            "replica_age_s": 10,
            "checksum_verified": True,
            "schema_version": 3,
            "db_schema_version": 3,
        }
        assert any(
            "unresolved conflicts" in x
            for x in m.audit(dict(ok, replay_done=True, conflicts_unresolved=1))
        )

    def test_5(self):
        ok = {
            "db_down": True,
            "replica_available": True,
            "replica_age_s": 10,
            "checksum_verified": True,
            "schema_version": 3,
            "db_schema_version": 3,
        }
        assert any("checksum" in x for x in m.audit(dict(ok, checksum_verified=False)))

    def test_6(self):
        ok = {
            "db_down": True,
            "replica_available": True,
            "replica_age_s": 10,
            "checksum_verified": True,
            "schema_version": 3,
            "db_schema_version": 3,
        }
        assert any("fencing" in x for x in m.audit(dict(ok, claims_made_offline=True)))

    def test_7(self):
        ok = {
            "db_down": True,
            "replica_available": True,
            "replica_age_s": 10,
            "checksum_verified": True,
            "schema_version": 3,
            "db_schema_version": 3,
        }
        assert any(
            "destructive" in x for x in m.audit(dict(ok, destructive_ops_allowed=True))
        )


if __name__ == "__main__":
    unittest.main()
