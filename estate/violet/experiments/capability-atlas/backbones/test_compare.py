import unittest

import numpy as np
import torch

import compare


def tensor(name, *, dtype="float32", digest="abc", path=None, low=-1, high=1):
    return {
        "name": name, "locator": path or [name], "dtype": dtype, "shape": [2], "element_count": 2,
        "sha256": digest, "minimum": low, "maximum": high, "nonfinite_count": 0,
    }


class JoinTest(unittest.TestCase):
    def test_key_shape_and_dtype_are_required(self):
        a = [
            tensor("typed_key", path=["layer", 1]),
            tensor("valid.weight"),
            tensor("dtype.weight"),
            tensor("shape.weight"),
            tensor("change.weight"),
        ]
        b = [
            tensor("typed_key", path=["layer", "1"]),
            tensor("valid.weight"),
            tensor("dtype.weight", dtype="int32"),
            {**tensor("shape.weight"), "shape": [1, 2]},
            tensor("change.weight", digest="x"),
        ]
        join = compare.strict_join(*({compare.locator(row): row for row in rows} for rows in (a, b)))
        self.assertEqual(join["accounting"], {
            "missing_locator": [[1, 2], [1, 2]], "incompatible": [[2, 4], [2, 4]],
            "different_bytes": [[1, 2], [1, 2]], "same_bytes": [[1, 2], [1, 2]],
        })
        self.assertEqual(join["compatible_by_class"]["parameter_candidate"],
                         {"total": [2, 4], "same_bytes": [1, 2]})

    def test_const_buffer_and_unknown_are_not_parameter_candidates(self):
        self.assertEqual(compare.role(tensor("layer.weight", low=1, high=1)), "constant_or_empty")
        self.assertEqual(compare.role(tensor("h.4.attn.bias")), "known_auxiliary")
        self.assertEqual(compare.role(tensor("model.vq.ema_w_0")), "known_auxiliary")
        self.assertEqual(compare.role(tensor("ema.shadow.model.inner.some.weight")), "other")
        self.assertEqual(compare.role(tensor("id.weight", dtype="int32")), "other")

    def test_declared_tie_and_ordinary_content(self):
        native = {row["name"]: row for row in [
            tensor("model.embed_tokens.weight"), tensor("lm_head.weight", digest="different"),
            tensor("arbitrary_copy.weight"),
        ]}
        alias, = compare.aliases("opendcoder", native)
        self.assertFalse(alias["same_content"])
        self.assertFalse(alias["same_storage_view"])
        native["lm_head.weight"]["sha256"] = native["model.embed_tokens.weight"]["sha256"]
        same, = compare.aliases("opendcoder", native)
        self.assertTrue(same["same_content"])
        self.assertFalse(same["same_storage_view"])

    def test_audited_name_mapping_does_not_admit_masks_adapters_or_heads(self):
        for name, key in [
            ("codi.base_model.model.transformer.h.8.attn.c_attn.base_layer.weight", "h.8.attn.c_attn.weight"),
            ("codi.base_model.model.transformer.h.8.attn.c_attn.lora_A.default.weight", None),
            ("codi.base_model.model.transformer.h.8.attn.bias", None),
            ("codi.base_model.model.lm_head.weight", None),
        ]:
            self.assertEqual(compare.canonical(name, "codi-gpt2"), key)


class NumericTest(unittest.TestCase):
    def test_native_bits_and_numeric_equality_distinguish_signed_zero(self):
        left = torch.tensor([0.0, 2.0], dtype=torch.float32)
        right = torch.tensor([-0.0, 2.0], dtype=torch.float32)
        result = compare.compare_values(left, right)
        self.assertEqual(result["exact_value_elements"], 2)
        self.assertEqual(result["same_native_byte_elements"], 1)
        self.assertIsNone(result["bf16_round_equal_elements"])
        self.assertEqual(compare.decimal_metrics(result["released"]),
                         {"relative_frobenius": 0, "cosine": 1})

    def test_cast_rounds_ties_even_and_zero_norm_defined(self):
        a = torch.tensor([1.00390625, 1.01171875], dtype=torch.float32)
        b = torch.tensor([1.0, 1.015625], dtype=torch.bfloat16)
        score = compare.compare_values(a, b)
        self.assertEqual(score["bf16_round_equal_elements"], 2)
        self.assertEqual(score["exact_value_elements"], 0)
        self.assertIsNone(score["same_native_byte_elements"])
        self.assertEqual(score["reference_bf16"]["difference_square"], 0)
        zero = compare.compare_values(torch.zeros(1), torch.ones(1, dtype=torch.bfloat16))
        self.assertEqual(compare.decimal_metrics(zero["released"]),
                         {"relative_frobenius": None, "cosine": None})

    def test_sliced_coordinate_and_unmatched_tail_accounting(self):
        left = torch.arange(6, dtype=torch.float32).reshape(3, 2)
        right = left.clone()
        right[2] = 100
        result = compare.compare_values(left[:2], right[:2])
        self.assertEqual(result["released"]["difference_square"], 0)
        self.assertEqual(result["elements"], 4)
        name = "wte.weight"
        item = {"manifest": {"id": "gpt2", "summary": {"element_count": 6}},
                "named": {name: {"element_count": 6}}}
        self.assertEqual(compare.account_unused(item, {name: 4}), {"excluded_token_tail": [1, 2]})

    def test_rank_128_adapter_conv1d_orientation(self):
        base = "codi.base_model.model.transformer.h.0.attn.c_proj."
        a = torch.zeros(128, 2, dtype=torch.float32)
        b = torch.zeros(3, 128, dtype=torch.float32)
        a[0, :] = torch.tensor([2.0, 4.0])
        b[:, 0] = torch.tensor([1.0, 0.0, -2.0])
        weight = base + "base_layer.weight"
        delta, metadata = compare.lora_delta(weight, {
            weight: torch.zeros(2, 3), base + "lora_A.default.weight": a,
            base + "lora_B.default.weight": b,
        }, independent=True)
        np.testing.assert_array_equal(delta, [[0.5, 0.0, -1.0], [1.0, 0.0, -2.0]])
        self.assertEqual(metadata["square"], 6.25)


if __name__ == "__main__":
    unittest.main()
