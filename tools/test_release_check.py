"""release-check.py's own test: `python tools/test_release_check.py`."""
import importlib.util
import os
import tempfile
import unittest
import zipfile

spec = importlib.util.spec_from_file_location("rc", os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                                                 "release-check.py"))
rc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rc)


class UserPaths(unittest.TestCase):
    def status(self, data):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "a.zip")
            with zipfile.ZipFile(path, "w") as z:
                z.writestr("quickrs.exe", data)
            rc.results.clear()
            rc.check_user_paths(path, "windows zip")
            return rc.results[-1][1]

    def test_a_user_folder_fails(self):
        for p in [rb"C:\Users\someone\.cargo\registry\src\x.rs", rb"/Users/someone/work/x.rs", rb"/home/someone/x.rs"]:
            self.assertEqual(self.status(b"\0MZ" + p + b"\0"), "FAIL", p)

    def test_remapped_paths_pass(self):
        self.assertEqual(self.status(rb"cargo\registry\src\x.rs ~\x quickrs\vendor /home/ /rustc/abc/library"), "PASS")


if __name__ == "__main__":
    unittest.main()
