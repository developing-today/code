import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_ingress_portability_lint import audit, DEPRECATED


def ing(paths=None, **spec):
    s = {
        "ingressClassName": "nginx",
        "rules": [
            {
                "host": "example.com",
                "paths": paths or [{"path": "/api", "pathType": "Prefix"}],
            }
        ],
    }
    s.update(spec)
    return {"name": "web", "annotations": {}, "spec": s}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual([], audit([ing()]))

    def test_deprecated_annotation(self):
        i = ing()
        i["annotations"] = {DEPRECATED: "nginx"}
        self.assertTrue(any("deprecated" in x for x in audit([i])))

    def test_class_disagreement_and_missing(self):
        i = ing()
        i["annotations"] = {DEPRECATED: "traefik"}
        self.assertTrue(any("disagrees" in x for x in audit([i])))
        self.assertTrue(
            any("cluster default" in x for x in audit([ing(ingressClassName=None)]))
        )

    def test_implementation_specific(self):
        f = audit([ing([{"path": "/api", "pathType": "ImplementationSpecific"}])])
        self.assertTrue(any("not portable" in x for x in f))

    def test_missing_and_invalid_path_type(self):
        self.assertTrue(
            any("without explicit" in x for x in audit([ing([{"path": "/api"}])]))
        )
        self.assertTrue(
            any(
                "not one of" in x
                for x in audit([ing([{"path": "/api", "pathType": "Glob"}])])
            )
        )

    def test_path_must_start_slash(self):
        f = audit([ing([{"path": "api", "pathType": "Exact"}])])
        self.assertTrue(any("start with /" in x for x in f))

    def test_ambiguous_and_duplicate(self):
        f = audit(
            [
                ing(
                    [
                        {"path": "/api", "pathType": "Prefix"},
                        {"path": "/api", "pathType": "Exact"},
                    ]
                )
            ]
        )
        self.assertTrue(any("ambiguous" in x for x in f))
        f = audit(
            [
                ing(
                    [
                        {"path": "/api", "pathType": "Prefix"},
                        {"path": "/api", "pathType": "Prefix"},
                    ]
                )
            ]
        )
        self.assertTrue(any("duplicate" in x for x in f))

    def test_backend_and_empty(self):
        f = audit([ing(defaultBackend={"service": {"name": "svc"}})])
        self.assertTrue(any("defaultBackend" in x for x in f))
        f = audit([{"name": "x", "spec": {"ingressClassName": "nginx"}}])
        self.assertTrue(any("no rules" in x for x in f))
        self.assertTrue(audit([]))


if __name__ == "__main__":
    unittest.main()
