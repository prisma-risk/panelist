# SPDX-License-Identifier: Apache-2.0
"""Exercise the actual generated Rust on both target schemas."""

import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest

import import_dashboard as importer


GOLDENS = importer.ROOT / "crates/panelist/tests/golden"


class ImportTests(unittest.TestCase):
    def invoke(self, path):
        out = io.StringIO()
        err = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            status = importer.main([str(path)])
        return status, out.getvalue(), err.getvalue()

    def test_round_trip_builders_on_both_targets(self):
        for folder in (GOLDENS, GOLDENS / "v11_5"):
            for name in ("basic", "variable_controls"):
                with self.subTest(folder=folder, name=name):
                    status, source, report = self.invoke(folder / f"{name}.json")
                    self.assertEqual(status, 0, report)
                    self.assertIn("Verified", report)
                    self.assertIn(".grid_pos(GridPos::new(", source)
                    self.assertIn(".id(", source)
                    if name == "basic":
                        self.assertIn("Timeseries::new(", source)
                        self.assertIn("Stat::new(", source)
                        self.assertIn("PrometheusQuery::new(", source)
                    else:
                        self.assertIn("Text::new(", source)

    def test_api_envelope_escaping_and_drift(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "dashboard.json"
            d = importer.read_dashboard(GOLDENS / "variable_controls.json")
            d["title"] = 'hello\\world");\n☀\t\x01'
            d["panels"][0]["options"]["content"] = 'Text "# emojis 🎉\nnext line'
            d["panels"][0]["a/b~c"] = 1
            d["panels"].append({"type": "unknown", "title": "Unsupported"})
            del d["timezone"]
            path.write_text(json.dumps({"meta": {}, "dashboard": d}), encoding="utf-8")
            status, source, report = self.invoke(path)
            self.assertEqual(status, 2, report)
            self.assertIn("fn dashboard()", source)
            self.assertIn("unsupported /panels/0/a~1b~0c", report)
            self.assertIn("unsupported /panels/1", report)
            self.assertIn("added /timezone", report)
            self.assertIn("removed /panels/1", report)
            self.assertNotIn("changed /title", report)
            self.assertNotIn("Verified", report)

    def test_duplicate_keys_and_resource_exports_fail_before_generation(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "dashboard.json"
            for data in ['{"title":"a","title":"b","panels":[]}', '{"spec":{}}']:
                path.write_text(data, encoding="utf-8")
                status, source, report = self.invoke(path)
                self.assertEqual(status, 1)
                self.assertEqual(source, "")
                self.assertIn("failed", report)

    def test_normalization_keeps_array_order_and_json_types(self):
        self.assertEqual(list(importer.differences({"z": 1.0, "a": []}, {"a": [], "z": 1})), [])
        self.assertEqual(list(importer.differences([1, 0], [False, True])),
                         [("changed", "/0"), ("changed", "/1")])
        self.assertEqual(list(importer.differences([1], [True])), [("changed", "/0")])
