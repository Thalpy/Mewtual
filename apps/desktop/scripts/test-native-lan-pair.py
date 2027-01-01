"""Run directly with Python 3. No browser, network or vault required."""
import contextlib
import io
import runpy
import sys
import unittest
import tempfile
import time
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
        for secret in ("noise", "fFa0", "LAN_INVITE", "192.168.", "peer=", "private"):
            self.assertNotIn(secret, output.getvalue())
        return rc

    def test_only_first_complete_invitation_reaches_joiner(self):
        self.assertEqual(self.pair(HOST + '; print("noise", file=sys.stderr); ' + CLOSE,
                                   CLIENT + "; " + CLOSE), 0)

    def test_sensitive_prefixed_noise_and_oversized_records(self):
        noise = ('print("LAN transport 192.168.1.20", file=sys.stderr); '
                 'print("LAN native peer=" + "a"*64, file=sys.stderr); '
                 'print("LAN audio joiner private", file=sys.stderr); '
                 'print("x"*10000 + "LAN room left and vault closed", file=sys.stderr); ')
        self.assertEqual(self.pair(noise + 'print("x"*1048600 + "LAN_INVITE ab"); ' +
                                   HOST + "; " + CLOSE, noise + CLIENT + "; " + CLOSE), 0)
        self.assertEqual(self.pair(noise + HOST, noise + CLIENT), 1)

    def test_timeout_stops_hanging_descendants(self):
        # Descendant inherits stderr. If it survives the launcher it keeps
        # the pipe open and keeps updating this isolated heartbeat.
        with tempfile.TemporaryDirectory() as folder:
            beat = Path(folder) / "heartbeat"
            worker = ("import time, pathlib\n"
                      f"path = pathlib.Path({str(beat)!r})\n"
                      "for i in range(200):\n"
                      "    path.write_text(str(i)); time.sleep(0.05)")
            parent = ("import subprocess, sys, time; "
                      f"subprocess.Popen([sys.executable, '-c', {worker!r}]); "
                      "time.sleep(12)")
            start = time.monotonic()
            self.assertEqual(run([sys.executable, "-c", parent],
                                 [sys.executable, "-c", "import time; time.sleep(12)"],
                                 timeout=2), 1)
            self.assertLess(time.monotonic() - start, 6)
            value = beat.read_text()
            time.sleep(0.3)
            self.assertEqual(beat.read_text(), value)

    def test_no_false_pass_for_filtered_or_failed_tests(self):
        self.assertEqual(self.pair("pass", "pass"), 1)
        self.assertEqual(self.pair(HOST + "; " + CLOSE, CLIENT), 1)
        self.assertEqual(self.pair(HOST + "; " + CLOSE, CLIENT + "; " + CLOSE + "; sys.exit(1)"), 1)


if __name__ == "__main__":
    unittest.main()
