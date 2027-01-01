"""Run directly with Python 3. No browser, network or vault required."""
import contextlib
import io
import runpy
import sys
import unittest
from pathlib import Path

run = runpy.run_path(str(Path(__file__).with_name("native-lan-pair.py")))["run"]
CLOSE = 'print("LAN room left and vault closed", file=sys.stderr)'
HOST = 'print("noise\\nLAN_INVITE odd\\nLAN_INVITE abc\\nLAN_INVITE fFa0\\nLAN_INVITE ab")'
CLIENT = 'assert sys.stdin.read() == "fFa0\\n"'


class PairTest(unittest.TestCase):
    def pair(self, founder, joiner):
        def cmd(body):
            return [sys.executable, "-c", "import sys; " + body]

        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            rc = run(cmd(founder), cmd(joiner))
        for secret in ("noise", "fFa0", "LAN_INVITE"):
            self.assertNotIn(secret, output.getvalue())
        return rc

    def test_only_first_complete_invitation_reaches_joiner(self):
        self.assertEqual(self.pair(HOST + '; print("noise", file=sys.stderr); ' + CLOSE,
                                   CLIENT + "; " + CLOSE), 0)

    def test_no_false_pass_for_filtered_or_failed_tests(self):
        self.assertEqual(self.pair("pass", "pass"), 1)
        self.assertEqual(self.pair(HOST + "; " + CLOSE, CLIENT), 1)
        self.assertEqual(self.pair(HOST + "; " + CLOSE, CLIENT + "; " + CLOSE + "; sys.exit(1)"), 1)


if __name__ == "__main__":
    unittest.main()
