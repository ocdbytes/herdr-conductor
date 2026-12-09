import contextlib
import io
import json
import os
import tempfile
import unittest

from tool.cli import main


def run(*argv):
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        code = main(list(argv))
    return code, out.getvalue().strip()


class MergedTest(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)

    def file(self, name, text):
        path = os.path.join(self.folder.name, name)
        with open(path, "w") as out:
            out.write(text)
        return path

    def test_value_of_a_version_2_file(self):
        path = self.file(
            "two.json",
            json.dumps({"version": 2, "server": {"port": 9000, "host": "example.test"}, "debug": True}),
        )

        self.assertEqual(run("get", path, "server.port"), (0, "9000"))
        self.assertEqual(run("get", path, "server.host"), (0, "example.test"))

    def test_version_1_file_is_read_as_version_2(self):
        path = self.file("one.json", json.dumps({"version": 1, "port": 8080, "host": "localhost"}))

        self.assertEqual(run("get", path, "server.port"), (0, "8080"))
        self.assertEqual(run("get", path, "server.host"), (0, "localhost"))

    def test_name_that_is_not_in_the_configuration(self):
        path = self.file("one.json", json.dumps({"version": 1, "port": 8080, "host": "localhost"}))

        self.assertEqual(run("get", path, "server.nope"), (2, "missing: server.nope"))
        self.assertEqual(run("get", path, "port"), (2, "missing: port"))

    def test_file_that_is_refused(self):
        broken = self.file("broken.json", "{not json")
        future = self.file("future.json", json.dumps({"version": 9}))

        self.assertEqual(run("get", broken, "server.port"), (3, f"invalid: {broken}"))
        self.assertEqual(run("get", future, "server.port"), (3, f"invalid: {future}"))

    def test_command_line_does_not_parse_the_file_itself(self):
        with open("tool/cli.py") as cli:
            text = cli.read()
        self.assertNotIn("import json", text)
        self.assertNotIn("json.load", text)
