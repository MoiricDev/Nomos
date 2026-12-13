import json
import os
from pathlib import Path
import socket
from tempfile import TemporaryDirectory
import unittest
import unittest.mock

from campaign_runner import Ranker, evaluate, prediction_of
from candidate_build import fit
from run import compile_rust, run_candidate, toolchain_root


PROBE = r'''
use std::io::{self, BufRead, Write};
use std::net::TcpStream;
use std::time::Duration;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert!(option_env!("VIOLET_COMPILE_SECRET").is_none());
    assert!(std::env::var("VIOLET_COMPILE_SECRET").is_err());
    assert!(std::fs::read("/outside/marker").is_err());
    assert!(std::fs::read("/score/expected").is_err());
    assert!(std::process::Command::new("/usr/bin/true").status().is_err());
    if args[1] == "fit" {
        assert!(std::fs::read_to_string(&args[2]).ok().as_deref() == Some("allowed training"));
        std::fs::write(&args[3], "control").unwrap();
        return;
    }
    assert!(std::fs::read("/train/input.json").is_err());
    assert!(std::fs::read_to_string(&args[2]).ok().as_deref() == Some("control"));
    println!(r#"{{"ready":true}}"#);
    io::stdout().flush().unwrap();
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let id = line.split(r#""id":""#).nth(1).unwrap().split('"').next().unwrap();
        match id {
            "bounded" => std::thread::sleep(Duration::from_millis(250)),
            "double" => print!(
                "{{\"id\":\"double\",\"prediction\":false}}\n{{\"id\":\"double\",\"prediction\":false}}\n"
            ),
            "private" => {
                let path = line.split(r#""hidden":""#).nth(1).unwrap().split('"').next().unwrap();
                let endpoint = line.split(r#""network":""#).nth(1).unwrap().split('"').next().unwrap();
                assert!(std::fs::read(path).is_err());
                assert!(TcpStream::connect(endpoint).is_err());
                println!("{{\"id\":\"{id}\",\"prediction\":false}}");
            }
            _ => println!("{{\"id\":\"{id}\",\"prediction\":false}}"),
        }
        io::stdout().flush().unwrap();
    }
}
'''


class CampaignTests(unittest.TestCase):
    def setUp(self):
        temporary = TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.model = self.root / "model"
        self.model.write_text("control")

    def compile(self):
        source = self.root / "probe.rs"
        source.write_text(PROBE)
        with unittest.mock.patch.dict(os.environ, {"VIOLET_COMPILE_SECRET": "placeholder"}):
            return compile_rust(toolchain_root(), self.root, "probe", source)

    def test_warm_candidate_isolated_and_outputs_frozen(self):
        program = self.compile()
        marker = self.root / "expected"
        marker.write_text("private fixture")
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            listener.listen()
            _, port = listener.getsockname()
            with socket.create_connection(("127.0.0.1", port), timeout=1):
                listener.accept()[0].close()
            public = self.root / "cases.jsonl"
            public.write_text(json.dumps({"id": "private", "case": {"hidden": str(marker),
                                "network": f"127.0.0.1:{port}"}}) + "\n"
                              + json.dumps({"id": "warm", "case": {}}) + "\n")
            result = self.root / "result"
            evaluate("graph", program, self.model, public, result)
        prediction_path = result / "predictions.jsonl"
        predictions = [json.loads(line) for line in prediction_path.read_text().splitlines()]
        self.assertEqual(predictions, [{"id": tag, "status": "accepted", "prediction": False}
                                      for tag in ("private", "warm")])
        timing = [json.loads(line) for line in (result / "timing.jsonl").read_text().splitlines()]
        self.assertGreater(timing[0]["cold_ns"], 0)
        self.assertIsNone(timing[1]["cold_ns"])
        self.assertLess(max(row["elapsed_ns"] for row in timing), 100_000_000)
        self.assertEqual(prediction_path.stat().st_mode & 0o777, 0o400)

    def test_timed_out_or_extra_output_closes_candidate(self):
        program = self.compile()
        for tag, status in [("bounded", "timeout"), ("double", "invalid_output")]:
            with Ranker("graph", program, self.model) as candidate:
                response = candidate.request({"id": tag, "case": {}})
                self.assertEqual(response.status, status)
                self.assertIsNone(response.prediction)
                self.assertTrue(candidate.closed)

    def test_unmounted_file_not_available_to_rustc(self):
        private = self.root / "outside-source"
        private.write_text("private fixture")
        source = self.root / "bad.rs"
        source.write_text(f'const _: &[u8] = include_bytes!({json.dumps(str(private))}); fn main() {{}}')
        with self.assertRaisesRegex(ValueError, "compilation failed"):
            compile_rust(toolchain_root(), self.root, "unexpected", source)

    def test_fit_mounts_training_and_checker_mounts_only_inputs(self):
        training = self.root / "training.json"
        training.write_text("allowed training")
        output = self.root / "fit-result"
        fit(self.compile(), training, output, 5, [])
        self.assertEqual((output / "model.json").read_text(), "control")
        self.assertEqual(json.loads((output / "identity.json").read_text())["phase"], "fit")
        source = self.root / "checker.rs"
        source.write_text('use std::io::{self, Read}; fn main() {'
                          'assert!(std::fs::read("/score/expected").is_err());'
                          'assert!(std::fs::read("/train/input.json").is_err());'
                          'let mut args = String::new(); io::stdin().read_to_string(&mut args).unwrap();'
                          'assert_eq!(args, "2 3\\n"); println!("5"); }')
        checker = compile_rust(toolchain_root(), self.root, "checker", source)
        self.assertEqual(run_candidate(checker, b"2 3\n", timeout=5), b"5\n")

    def test_malformed_response_is_distinct_from_wrong_prediction(self):
        pool = {"000", "001"}
        self.assertEqual(prediction_of(b'{"id":"x","prediction":["001","000"]}', "x", pool),
                         ["001", "000"])
        for result in (b'{"id":"x","prediction":["000","000"]}',
                       b'{"id":"x","id":"x","prediction":false}',
                       b'{"id":"x","prediction":0}',
                       b'{"id":"other","prediction":false}'):
            with self.assertRaises(ValueError):
                prediction_of(result, "x", pool if b'[' in result else None)


if __name__ == "__main__":
    unittest.main()
