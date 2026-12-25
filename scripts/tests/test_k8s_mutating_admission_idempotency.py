import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from k8s_mutating_admission_idempotency import *

OBJ = {
    "metadata": {"labels": {"app": "web"}, "annotations": {"example.com/a~b": "1"}},
    "spec": {"replicas": 1, "args": ["--serve"]},
}


class T(unittest.TestCase):
    def test_escape_key_order(self):
        self.assertEqual(escape_key("a/b~c"), "a~1b~0c")
        self.assertEqual(escape_key("~/"), "~0~1")
        self.assertEqual(unescape_key("~01"), "~1")

    def test_jsonpatch_escaped_annotation_key(self):
        out = apply_json_patch(
            OBJ,
            [
                {
                    "op": "replace",
                    "path": "/metadata/annotations/example.com~1a~0b",
                    "value": "2",
                }
            ],
        )
        self.assertEqual(out["metadata"]["annotations"]["example.com/a~b"], "2")
        self.assertEqual(OBJ["metadata"]["annotations"]["example.com/a~b"], "1")

    def test_apply_configuration_merges_maps_replaces_lists(self):
        out = apply_configuration(
            OBJ, {"metadata": {"labels": {"team": "c"}}, "spec": {"args": ["--x"]}}
        )
        self.assertEqual(out["metadata"]["labels"], {"app": "web", "team": "c"})
        self.assertEqual(out["spec"]["args"], ["--x"])
        self.assertEqual(out["spec"]["replicas"], 1)

    def test_idempotent_set_passes_three_rounds(self):
        mutations = [
            {"apply": {"metadata": {"labels": {"team": "core"}}}},
            {"jsonpatch": [{"op": "add", "path": "/spec/replicas", "value": 3}]},
        ]
        self.assertEqual(check_idempotent(OBJ, mutations, rounds=3), [])

    def test_append_mutation_is_not_idempotent(self):
        mutations = [
            {"jsonpatch": [{"op": "add", "path": "/spec/args/-", "value": "--flag"}]}
        ]
        errors = check_idempotent(OBJ, mutations)
        self.assertTrue(any("not idempotent" in e for e in errors))

    def test_remove_then_readd_is_idempotent_after_first_pass(self):
        mutations = [
            {
                "jsonpatch": [
                    {"op": "add", "path": "/metadata/labels/team", "value": "core"},
                ]
            }
        ]
        self.assertEqual(check_idempotent(OBJ, mutations), [])

    def test_reinvocation_semantics(self):
        if_needed = {"reinvocationPolicy": "IfNeeded"}
        never = {"reinvocationPolicy": "Never"}
        self.assertTrue(reinvocation_needed(if_needed, True))
        self.assertFalse(reinvocation_needed(if_needed, False))
        self.assertFalse(reinvocation_needed(never, True))
        with self.assertRaises(ValueError):
            reinvocation_needed({"reinvocationPolicy": "Sometimes"}, True)

    def test_policy_requires_paired_validator(self):
        policy = {
            "reinvocationPolicy": "IfNeeded",
            "failurePolicy": "Fail",
            "resources": ["deployments"],
            "mutations": [],
        }
        self.assertTrue(validate_policy(policy, []))
        self.assertEqual(validate_policy(policy, [{"resources": ["deployments"]}]), [])
        self.assertTrue(validate_policy(policy, [{"resources": ["services"]}]))

    def test_ifneeded_with_ignore_failure_flagged(self):
        policy = {
            "reinvocationPolicy": "IfNeeded",
            "failurePolicy": "Ignore",
            "resources": ["pods"],
        }
        errors = validate_policy(policy, [{"resources": ["pods"]}])
        self.assertTrue(any("Ignore" in e for e in errors))

    def test_patch_errors(self):
        with self.assertRaises(ValueError):
            apply_json_patch(OBJ, [{"op": "replace", "path": "/nope", "value": 1}])
        with self.assertRaises(ValueError):
            apply_json_patch(OBJ, [{"op": "move", "path": "/spec", "value": 1}])
        with self.assertRaises(ValueError):
            apply_json_patch(
                OBJ, [{"op": "test", "path": "/spec/replicas", "value": 99}]
            )


if __name__ == "__main__":
    unittest.main()
