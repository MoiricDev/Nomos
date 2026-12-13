import unittest

from campaign import ARMS, cases, encoded, estimated_work, planning_cases, score_one


def trace(partition, group):
    return {
        "split": partition, "group": group,
        "family": ["reservoir", 3, False],
        "canonical_actions": ["raise", "raise"],
        "replay": [[1, 0], [2, 0], [3, 0]],
    }


class DerivedCases(unittest.TestCase):
    def test_candidate_payloads_belong_to_only_one_partition(self):
        rows = [trace("iid", "a"), trace("shifted", "b")]
        public, truth, _ = cases(rows, ("iid", "shifted"), {name: set() for name in ARMS}, False)
        for study in ARMS:
            self.assertTrue(public[study])
            self.assertEqual({row["partition"] for row in truth[study]}, {"iid"})

    def test_planning_excludes_public_training_case_even_with_a_new_group(self):
        training = trace("train", "a")
        query = next(planning_cases(training))[1]
        rows = [trace("iid", "b")]
        excluded = {"planning": {encoded(query)}, "editing": set()}
        public, _, _ = cases(rows, ("iid",), excluded, False)
        for case in public["planning"]:
            self.assertNotEqual(encoded({k: v for k, v in case.items() if k != "id"}), encoded(query))

    def test_long_source_trace_retains_extra_observed_context(self):
        standard = trace("iid", "a")
        long = trace("long_horizon", "b")
        long["canonical_actions"] += ["reverse"] * 6
        long["replay"] += [[3, 1], [3, 0]] * 3
        one_step = next(planning_cases(standard))[1]
        extended = next(planning_cases(long))[1]
        self.assertEqual(one_step["history"], [1, 2])
        self.assertEqual(extended["history"], [1, 2, 3])
        self.assertEqual(set(extended), set(one_step))
        self.assertNotEqual(encoded(one_step), encoded(extended))

    def test_equal_length_edit_that_changes_fixed_token_is_invalid(self):
        config = {"schema": 1, "seed": 11, "data_sha256": "b" * 64,
                  "workload": {"study": "editing", "arm": "grammar",
                               "queries": [{"id": "case", "input": {"template": [1, None]}}]}}
        predictions = {"schema": 1, "seed": 11, "data_sha256": "b" * 64,
                       "device": "candle-cpu", "elapsed_ns": 1,
                       "result": {"study": "editing", "arm": "grammar", "training_updates": 0,
                                  "training_ns": 0, "parameter_count": 0,
                                  "predictions": [{"id": "case", "program": [2, 1], "elapsed_ns": 1}]}}
        truth = [{"id": "case", "partition": "iid", "horizon": 2, "outcomes": [[[1, 1]]]}]
        scored = score_one(config, predictions, truth)
        self.assertEqual(scored["invalid"], 1)
        self.assertEqual(scored["primary"], 0)

    def test_planner_neural_training_work_matches_within_one_percent(self):
        def count(arm, epochs):
            return estimated_work({"epochs": epochs,
                "workload": {"study": "planning", "arm": arm, "train": [None], "queries": []}}
            )["training_forward"]
        recurrent = count("recurrent", 32)
        self.assertLess(abs(recurrent - count("latent", 26)), 0.01 * recurrent)


if __name__ == "__main__":
    unittest.main()
