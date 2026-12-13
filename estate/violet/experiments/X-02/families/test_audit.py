"""Checks that reuse of an equivalent held-out group is rejected."""
import unittest

from audit import claim_partition


class PartitionTest(unittest.TestCase):
    def test_registering_an_existing_group_on_another_side_fails(self):
        group = ("rotor", 2, ("coast", "turn"), (2, 0, 1))
        registry = {}
        claim_partition(registry, group, "train")
        claim_partition(registry, group, "train")
        with self.assertRaisesRegex(ValueError, "cross-split collision"):
            claim_partition(registry, group, "iid")


if __name__ == "__main__":
    unittest.main()
