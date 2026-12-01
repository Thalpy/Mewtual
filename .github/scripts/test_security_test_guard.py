"""Real-child controls for the extracted security runner; no Cargo required."""
from contextlib import redirect_stdout
import io
import re
import runpy
from pathlib import Path
import sys
import tempfile
import unittest

GUARD = runpy.run_path(str(Path(__file__).with_name("security_test_guard.py")))


class GuardTests(unittest.TestCase):
    def test_exact_result_rejections(self):
        GUARD["self_test"]()

    def test_streamed_result_and_markers_are_bounded(self):
        with tempfile.TemporaryDirectory() as temp:
            code, summaries, expired, markers = GUARD["run_logged"](
                "bounded", [sys.executable, "-c", "print('mark 7\\n' * 10); print('test result: ok. 1 passed; 0 failed; 0 ignored;')"],
                Path(temp), limit=15, markers=(re.compile(r"mark (\d+)"),))
            self.assertFalse(expired)
            self.assertEqual(markers, [[("7",), ("7",)]])
            GUARD["validate"]("".join(summaries), code, 1)
            self.assertTrue((Path(temp) / "bounded.log").is_file())

    def test_failed_child_cannot_supply_success(self):
        for artifact_only in (False, True):
            with self.subTest(artifact_only=artifact_only), tempfile.TemporaryDirectory() as temp:
                child = "print('test result: ok. 1 passed; 0 failed; 0 ignored;'); raise SystemExit(9)"
                code, summaries, expired, _ = GUARD["run_logged"](
                    "failed", [sys.executable, "-c", child], Path(temp), limit=15,
                    artifact_only=artifact_only,
                )
                self.assertFalse(expired)
                self.assertEqual(len(summaries), 1)
                with self.assertRaises(RuntimeError):
                    GUARD["validate"]("".join(summaries), code, 1)

    def test_artifact_only_keeps_full_output_and_checks_exact_results(self):
        summary = "test result: ok. 1 passed; 0 failed; 0 ignored;"
        for count in (1, 2):
            with self.subTest(count=count), tempfile.TemporaryDirectory() as temp:
                directory = Path(temp)
                console = io.StringIO()
                child = (
                    "import sys; print('fixture detail' + ' x' * 40000, file=sys.stderr); "
                    f"print(({summary!r} + '\\n') * {count}, end='')"
                )
                with redirect_stdout(console):
                    code, summaries, expired, markers = GUARD["run_logged"](
                        "artifact", [sys.executable, "-c", child], directory,
                        limit=15, markers=(re.compile(r"^fixture (detail)"),), artifact_only=True,
                    )
                self.assertFalse(expired)
                self.assertEqual(code, 0)
                self.assertEqual(markers, [[("detail",)]])
                self.assertEqual((directory / "artifact.log").read_text(encoding="utf-8").splitlines(),
                                 ["fixture detail" + " x" * 40000] + [summary] * count)
                self.assertEqual(console.getvalue().splitlines()[-count:], [summary] * count)
                self.assertNotIn("fixture detail x x", console.getvalue())
                if count == 1:
                    GUARD["validate"]("".join(summaries), code, 1)
                else:
                    with self.assertRaises(RuntimeError):
                        GUARD["validate"]("".join(summaries), code, 1)

    def test_deadline_retires_owned_child(self):
        for artifact_only in (False, True):
            with self.subTest(artifact_only=artifact_only), tempfile.TemporaryDirectory() as temp:
                child = "import time; print('entered timed step', end='', flush=True); time.sleep(60)"
                code, summaries, expired, _ = GUARD["run_logged"](
                    "deadline", [sys.executable, "-c", child],
                    Path(temp), limit=3, artifact_only=artifact_only,
                )
                self.assertTrue(expired)
                self.assertNotEqual(code, 0)
                self.assertEqual(summaries, [])
                self.assertEqual((Path(temp) / "deadline.log").read_text(encoding="utf-8"),
                                 "entered timed step")


if __name__ == "__main__":
    unittest.main()
