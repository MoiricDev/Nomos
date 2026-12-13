"""Exercise the metered text boundary without loading model weights."""
from hashlib import sha256
from pathlib import Path
from types import SimpleNamespace
import sys
import unittest
from unittest.mock import MagicMock, Mock, patch

MEDIA = Path(__file__).resolve().parents[2] / "X-30" / "media"
with patch.object(sys, "path", [str(MEDIA), *sys.path]):
    import inference
    with patch.dict(sys.modules, numpy=Mock(), torch=Mock()):
        import native


class NativeMeteringTest(unittest.TestCase):
    def setUp(self):
        self.tokenizer = Mock()
        self.tokenizer.apply_chat_template.return_value = "formatted prompt"
        self.tokenizer.return_value = {"input_ids": SimpleNamespace(shape=(1, 1500))}
        self.tokenizer.decode.return_value = ""
        self.model = Mock()
        # The decoder skips the generated EOS, while the sequence contains its ID.
        self.model.generate.return_value = MagicMock(shape=(1, 1501))
        self.generated = SimpleNamespace(shape=(1,))
        self.model.generate.return_value.__getitem__.return_value = self.generated
        transformers = SimpleNamespace(
            AutoTokenizer=Mock(from_pretrained=Mock(return_value=self.tokenizer)),
            AutoModelForCausalLM=Mock(from_pretrained=Mock(return_value=self.model)),
        )
        self.model.eval.return_value = self.model
        modules = patch.dict(sys.modules, transformers=transformers)
        modules.start()
        self.addCleanup(modules.stop)
        self.request = dict(id="admitted", prompt="raw prompt", max_input_tokens=1500, max_new_tokens=384)
        self.record = dict(id="admitted", prompt_sha256=sha256(b"raw prompt").hexdigest(),
                           prompt_tokens=1500)

    def test_metered_counts_special_ids_and_skips_generation_over_context_limit(self):
        oversized = self.request | {"id": "rejected", "max_input_tokens": 1499}
        delivered, rejected = native.text([self.request, oversized])
        self.assertEqual(delivered, self.record | dict(status="delivered", output_tokens=1, text=""))
        self.assertEqual(rejected, self.record | dict(id="rejected", status="context_limit", output_tokens=0))
        self.tokenizer.assert_called_with("formatted prompt", add_special_tokens=False, return_tensors="pt")
        self.model.generate.assert_called_once()
        self.assertEqual(self.model.generate.call_args.kwargs["max_new_tokens"], 384)
        self.model.generate.return_value.__getitem__.assert_called_once_with((0, slice(1500, None)))
        self.tokenizer.decode.assert_called_once_with(self.generated, skip_special_tokens=True)
        inference.check_prediction([self.request, oversized], [
            delivered | {"peak_rss_kib": 1}, rejected | {"peak_rss_kib": 1},
        ], "text")

    def test_legacy_default_accepts_1536_tokens_and_keeps_its_schema(self):
        self.tokenizer.return_value = {"input_ids": SimpleNamespace(shape=(1, 1536))}
        self.model.generate.return_value.shape = (1, 1537)
        result, = native.text([dict(id="admitted", prompt="raw prompt")])
        self.assertEqual(result, self.record | dict(prompt_tokens=1536, status="delivered", text=""))
        self.assertEqual(self.model.generate.call_args.kwargs["max_new_tokens"], 96)

    def test_host_rejects_wrong_metered_counts_or_status(self):
        delivered = self.record | dict(status="delivered", output_tokens=1, text="", peak_rss_kib=1)
        for wrong in ({"prompt_tokens": 1501}, {"output_tokens": True}, {"output_tokens": 385},
                      {"output_tokens": 0, "text": "unaccounted"}, {"status": "context_limit"},
                      {"unexpected": True}):
            with self.subTest(wrong=wrong), self.assertRaises(ValueError):
                inference.check_prediction([self.request], [delivered | wrong], "text")
        rejected = self.record | dict(status="context_limit", output_tokens=0, peak_rss_kib=1)
        with self.assertRaises(ValueError):
            inference.check_prediction([self.request], [rejected], "text")

    def test_imported_host_and_cli_validate_explicit_metered_limits(self):
        arguments = ["inference.py", "text", "requests.json", "output"]
        for invalid in ({"max_input_tokens": True}, {"max_input_tokens": 1501},
                        {"max_new_tokens": 384.0}, {"max_new_tokens": 385}, {"extra": None}):
            rows = [self.request | invalid]
            with self.subTest(invalid=invalid), self.assertRaisesRegex(ValueError, "invalid bounded"):
                inference.inference("text", rows, None)
            with (patch.object(sys, "argv", arguments), patch.object(inference, "read_json", return_value=rows),
                  self.assertRaisesRegex(ValueError, "invalid bounded")):
                inference.main()
        with (patch.object(sys, "argv", arguments),
              patch.object(inference, "read_json", return_value=[self.request]),
              patch.object(inference, "inference") as run):
            inference.main()
            run.assert_called_once_with("text", [self.request], Path("output"))


if __name__ == "__main__":
    unittest.main()
