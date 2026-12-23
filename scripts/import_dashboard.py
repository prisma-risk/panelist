#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Convert a local Grafana Classic export to Rust and check the rendered result."""

import argparse
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PANELS = {"timeseries": "Timeseries", "stat": "Stat", "text": "Text"}


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def read_dashboard(path):
    data = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)
    if isinstance(data, dict) and "dashboard" in data and "panels" not in data:
        data = data["dashboard"]
    if (not isinstance(data, dict) or not isinstance(data.get("panels"), list)
            or not isinstance(data.get("title"), str)):
        raise ValueError("expected a Classic dashboard with a title and panels array")
    # Reject NaN and infinity, including exponent overflow, before code generation.
    json.dumps(data, allow_nan=False)
    return data


def literal(s):
    """Emit a Rust string literal. Never interpolate JSON as Rust syntax."""
    if not isinstance(s, str):
        raise ValueError("expected a string")
    out = []
    for c in s:
        if c in ('"', "\\"):
            out.append("\\" + c)
        elif c.isprintable():
            out.append(c)
        else:
            out.append("\\u{" + format(ord(c), "x") + "}")
    return '"' + "".join(out) + '"'


def value_literal(value):
    if isinstance(value, str):
        return f"serde_json::json!({literal(value)})"
    if type(value) is bool:
        return f"serde_json::json!({str(value).lower()})"
    text = json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
    return f"serde_json::from_str({literal(text)})?"


def unsigned(value, bits):
    return type(value) is int and 0 <= value < 2**bits


def settings(obj, strings=(), flags=()):
    result = ""
    for key, method in strings:
        if isinstance(obj.get(key), str):
            result += f".{method}({literal(obj[key])})"
    for key, method in flags:
        if type(obj.get(key)) is bool:
            result += f".{method}({str(obj[key]).lower()})"
    return result


def pointer(path, key):
    return path + "/" + str(key).replace("~", "~0").replace("/", "~1")


def differences(before, after, path=""):
    """Yield JSON Pointers, ignoring object order but preserving array order and types."""
    if isinstance(before, dict) and isinstance(after, dict):
        for key in sorted(before.keys() | after.keys()):
            p = pointer(path, key)
            if key not in after:
                yield "removed", p
            elif key not in before:
                yield "added", p
            else:
                yield from differences(before[key], after[key], p)
    elif isinstance(before, list) and isinstance(after, list):
        for i in range(max(len(before), len(after))):
            p = pointer(path, i)
            if i >= len(after):
                yield "removed", p
            elif i >= len(before):
                yield "added", p
            else:
                yield from differences(before[i], after[i], p)
    elif before != after or isinstance(before, bool) != isinstance(after, bool):
        yield "changed", path


class Importer:
    def __init__(self):
        self.unsupported = set()

    def check_keys(self, obj, path, known):
        for key in obj.keys() - set(known.split()):
            self.unsupported.add(pointer(path, key))

    def datasource(self, ds, path):
        if ds is None:
            return ""
        if (isinstance(ds, dict) and ds.get("type") == "prometheus"
                and isinstance(ds.get("uid"), str)):
            self.check_keys(ds, path, "type uid")
            return f'.datasource(prometheus({literal(ds["uid"])}))'
        self.unsupported.add(path)
        return ""

    def query(self, q, path, default):
        if not isinstance(q, dict) or not isinstance(q.get("expr"), str):
            self.unsupported.add(path)
            return ""
        ds = q.get("datasource", default)
        if not isinstance(ds, dict) or ds.get("type") != "prometheus":
            self.unsupported.add(path)
            return ""
        self.check_keys(q, path, "refId expr datasource hide legendFormat interval "
                        "instant range editorMode format")
        call = f'PrometheusQuery::new({literal(q["expr"])})'
        call += self.datasource(q.get("datasource"), path + "/datasource")
        call += settings(q, [("refId", "ref_id"), ("legendFormat", "legend_format"),
                            ("interval", "interval")], [("hide", "hidden")])
        if q.get("instant") is True:
            kind = "Both" if q.get("range") is True else "Instant"
            call += f".query_type(QueryType::{kind})"
        elif q.get("range") is True:
            call += ".query_type(QueryType::Range)"
        for key, options, method, enum in [
            ("format", {"time_series": "TimeSeries", "table": "Table", "heatmap": "Heatmap"},
             "format", "PrometheusFormat"),
            ("editorMode", {"code": "Code", "builder": "Builder"}, "editor_mode", "QueryEditorMode"),
        ]:
            if key in q:
                variant = options.get(str(q[key]))
                if variant:
                    call += f".{method}({enum}::{variant})"
                else:
                    self.unsupported.add(pointer(path, key))
        return f".query({call})"

    def fields(self, cfg, path):
        self.check_keys(cfg, path, "defaults overrides")
        if cfg.get("overrides"):
            self.unsupported.add(path + "/overrides")
        defaults = cfg.get("defaults", {})
        path += "/defaults"
        self.check_keys(defaults, path, "unit decimals min max custom displayName thresholds")
        call = "FieldConfig::new()"
        if isinstance(defaults.get("unit"), str):
            call += f'.unit(Unit::custom({literal(defaults["unit"])}))'
        call += settings(defaults, [("displayName", "display_name")])
        if unsigned(defaults.get("decimals"), 8):
            call += f'.decimals({defaults["decimals"]})'
        for key in ("min", "max"):
            if type(defaults.get(key)) in (int, float):
                call += f".{key}({float(defaults[key])!r})"
        for key, value in defaults.get("custom", {}).items():
            call += f".custom({literal(key)}, {value_literal(value)})"
        if "thresholds" in defaults:
            t = defaults["thresholds"]
            steps = t.get("steps", [])
            mode = t.get("mode")
            if mode in ("absolute", "percentage") and steps and steps[0].get("value") is None:
                thresholds = f'Thresholds::{mode}(Color::custom({literal(steps[0]["color"])}))'
                for step in steps[1:]:
                    amount = step.get("value")
                    if type(amount) not in (int, float) or not math.isfinite(amount):
                        self.unsupported.add(path + "/thresholds/steps")
                        continue
                    thresholds += f'.step({float(amount)!r}, Color::custom({literal(step["color"])}))'
                call += f".thresholds({thresholds})"
            else:
                self.unsupported.add(path + "/thresholds")
        return f".field_config({call})" if call != "FieldConfig::new()" else ""

    def panel(self, p, path):
        if (not isinstance(p, dict) or p.get("type") not in PANELS
                or not isinstance(p.get("title"), str)):
            self.unsupported.add(path)
            return ""
        self.check_keys(p, path, "type title description id gridPos targets datasource fieldConfig "
                        "options transparent timeFrom timeShift hideTimeOverride interval maxDataPoints")
        kind = PANELS[p["type"]]
        call = f'{kind}::new({literal(p["title"])})'
        if unsigned(p.get("id"), 32):
            call += f'.id({p["id"]})'
        pos = p.get("gridPos", {})
        if all(unsigned(pos.get(k), 16) for k in ("x", "y", "w", "h")):
            call += f'.grid_pos(GridPos::new({pos["x"]},{pos["y"]},{pos["w"]},{pos["h"]}))'
        elif "gridPos" in p:
            self.unsupported.add(path + "/gridPos")
        call += settings(p, [("description", "description"), ("interval", "min_interval"),
                            ("timeFrom", "time_from"), ("timeShift", "time_shift")],
                         [("transparent", "transparent"), ("hideTimeOverride", "hide_time_override")])
        if unsigned(p.get("maxDataPoints"), 32):
            call += f'.max_data_points({p["maxDataPoints"]})'
        call += self.datasource(p.get("datasource"), path + "/datasource")
        for i, q in enumerate(p.get("targets", [])):
            call += "\n        " + self.query(q, f"{path}/targets/{i}", p.get("datasource"))
        call += "\n        " + self.fields(p.get("fieldConfig", {}), path + "/fieldConfig")
        for key, value in p.get("options", {}).items():
            if kind == "Text" and key == "content" and isinstance(value, str):
                call += f".content({literal(value)})"
            elif kind == "Text" and key == "mode" and value in ("markdown", "code", "html"):
                call += f".mode(TextMode::{value.capitalize()})"
            else:
                call += f"\n        .option({literal(key)}, {value_literal(value)})"
        return call

    def variable(self, var, path):
        if var.get("type") != "custom":
            self.unsupported.add(path)
            return ""
        values = [o["value"] for o in var.get("options", []) if o.get("value") != "$__all"]
        if not values or not all(isinstance(v, str) for v in values):
            self.unsupported.add(path)
            return ""
        options = ", ".join(map(literal, values))
        call = f'CustomVariable::new({literal(var["name"])}, [{options}])'
        call += settings(var, [("label", "label"), ("allValue", "all_value")],
                         [("multi", "multi"), ("includeAll", "include_all"),
                          ("skipUrlSync", "skip_url_sync"), ("allowCustomValue", "allow_custom_value")])
        current = var.get("current", {}).get("value")
        if isinstance(current, str):
            call += f".default({literal(current)})"
        if var.get("hide") == 2:
            call += ".hidden(true)"
        elif var.get("hide") == 1:
            call += ".visibility(VariableVisibility::ValueOnly)"
        return f".variable({call})"

    def generate(self, d):
        self.check_keys(d, "", "id title uid description tags refresh version schemaVersion "
                        "timezone editable graphTooltip panels time templating annotations timepicker links")
        for key, empty in [("id", None), ("links", []), ("annotations", {"list": []}), ("timepicker", {})]:
            if key in d and d[key] != empty:
                self.unsupported.add("/" + key)
        code = f'Dashboard::new({literal(d["title"])})'
        code += settings(d, [(k, k) for k in ("uid", "description", "refresh", "timezone")],
                         [("editable", "editable")])
        if d.get("tags"):
            code += ".tags([" + ", ".join(map(literal, d["tags"])) + "])"
        if "time" in d:
            code += f'.time(TimeRange::new({literal(d["time"]["from"])}, {literal(d["time"]["to"])}))'
        for key, method in (("schemaVersion", "schema_version"), ("version", "version")):
            if unsigned(d.get(key), 32):
                code += f".{method}({d[key]})"
        if d.get("graphTooltip") in (1, 2):
            mode = "Crosshair" if d["graphTooltip"] == 1 else "Tooltip"
            code += f".cursor_sync(DashboardCursorSync::{mode})"
        for i, var in enumerate(d.get("templating", {}).get("list", [])):
            code += self.variable(var, f"/templating/list/{i}")
        lines = [
            "use panelist::prelude::*;", "",
            "fn dashboard() -> panelist::Result<Dashboard> {",
            f"let d = {code};",
        ]
        for i, p in enumerate(d["panels"]):
            path = f"/panels/{i}"
            if isinstance(p, dict) and p.get("type") == "row":
                # Classic expanded rows are followed by their panels at the top
                # level. Collapsed rows embed their children in the row itself.
                self.check_keys(p, path, "type title id gridPos panels collapsed repeat")
                row = f'Row::new({literal(p["title"])})'
                row += settings(p, [("repeat", "repeat")], [("collapsed", "collapsed")])
                lines.append(f"let row = {row};")
                for j, child in enumerate(p.get("panels", [])):
                    panel = self.panel(child, f"{path}/panels/{j}")
                    if panel:
                        lines.extend([f"let panel = {panel};", "let row = row.panel(panel);"])
                lines.append("let d = d.row(row);")
            else:
                panel = self.panel(p, path)
                if panel:
                    lines.extend([f"let panel = {panel};", "let d = d.panel(panel);"])
        lines.extend([
            "Ok(d)", "}", "",
            "fn main() -> panelist::Result<()> {",
            'println!("{}", dashboard()?.to_json_pretty()?);',
            "Ok(())", "}", "",
        ])
        return "\n".join(lines)


def run(args, *, source=None):
    process = subprocess.run(args, cwd=ROOT, input=source, text=True, capture_output=True)
    if process.returncode:
        raise ValueError(process.stderr.strip() or f"{args[0]} failed")
    return process.stdout


def render(source):
    """Compile the exact stdout source against this checkout's locked Cargo artifacts."""
    records = run(["cargo", "build", "--locked", "--offline", "-p", "panelist",
                   "--lib", "--message-format=json-render-diagnostics"])
    libs = {}
    search = set()
    for artifact in map(json.loads, records.splitlines()):
        if artifact["reason"] != "compiler-artifact":
            continue
        for filename in artifact["filenames"]:
            path = Path(filename)
            search.add(path.parent)
            if path.suffix == ".rlib":
                libs[artifact["target"]["name"]] = path
    args = ["rustc", "--edition=2024", "--crate-name=imported_dashboard"]
    for folder in sorted(search):
        args.extend(["-L", f"dependency={folder}"])
    for name in ("panelist", "serde_json"):
        args.extend(["--extern", f"{name}={libs[name]}"])
    with tempfile.TemporaryDirectory(dir=libs["panelist"].parent) as tmp:
        binary = Path(tmp) / "dashboard"
        run(args + ["-", "-o", str(binary)], source=source)
        return json.loads(run([str(binary)]), object_pairs_hook=unique)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("export", type=Path, help="Classic JSON or dashboard API response")
    args = parser.parse_args(argv)
    importer = Importer()
    try:
        dashboard = read_dashboard(args.export)
        source = run(["rustfmt", "--edition", "2024", "--emit", "stdout"],
                     source=importer.generate(dashboard))
        sys.stdout.write(source)
        for path in sorted(importer.unsupported):
            print("unsupported", path, file=sys.stderr)
        drift = list(differences(dashboard, render(source)))
        for kind, path in drift:
            print(kind, path, file=sys.stderr)
        if drift or importer.unsupported:
            print("Incomplete import. Review the paths above.", file=sys.stderr)
            return 2
        print("Verified normalized Classic JSON round trip.", file=sys.stderr)
        return 0
    except (OSError, ValueError, TypeError, KeyError, AttributeError, IndexError,
            OverflowError, RecursionError) as error:
        print(f"Import failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
