import sys, unittest

sys.path.insert(0, "scripts")
from org_run_dispatch_receipt_guard import Receipt, validate


def base(**kw):
    d = dict(
        run_id=1,
        producer="fleet-queue-placement",
        command="make check",
        head_sha="abc",
        receipt_recorded=True,
        success_claimed=True,
        exit_code_known=True,
    )
    d.update(kw)
    return Receipt(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_duplicate(self):
        self.assertTrue(any("duplicate" in x for x in validate([base(), base()])))

    def test_no_producer(self):
        self.assertTrue(any("producer" in x for x in validate([base(producer="")])))

    def test_empty_command(self):
        self.assertTrue(
            any("empty dispatch command" in x for x in validate([base(command="  ")]))
        )

    def test_no_head(self):
        self.assertTrue(any("head SHA" in x for x in validate([base(head_sha="")])))

    def test_success_no_receipt(self):
        self.assertTrue(
            any(
                "without a dispatch receipt" in x
                for x in validate([base(receipt_recorded=False)])
            )
        )

    def test_success_no_exit(self):
        self.assertTrue(
            any("exit code" in x for x in validate([base(exit_code_known=False)]))
        )

    def test_failure_no_success(self):
        self.assertEqual(
            validate(
                [
                    base(
                        success_claimed=False,
                        receipt_recorded=False,
                        exit_code_known=False,
                    )
                ]
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
