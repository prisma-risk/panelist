# Bring an existing dashboard into Panelist

Export a Classic dashboard from Grafana, or save the response from the
dashboard-by-UID endpoint. The importer reads a local JSON file. It ignores
the API envelope's `meta` object and leaves the input alone. V2 resources
and duplicate JSON keys are rejected. For [V2 output](grafana-v2.md), verify
the generated Classic dashboard first, then select `GrafanaFormat::V2`.

From the repository root, build once with the pinned Rust toolchain, including
rustfmt. Use Python 3.10 or later. Pick a fresh destination for shell redirection.

```bash
cargo build --locked -p panelist
python3 scripts/import_dashboard.py export.json > imported.rs 2> import.log
status=$?
cat import.log
echo "$status"
```

The source contains a `dashboard()` function and a small executable that prints
the resulting Classic JSON. It uses `panelist` and `serde_json`. Move the
function into your project after reviewing it. Keep exported data and generated
source local until you have checked whether they contain private values.

## What survives

The first pass covers stat, time series and text panels, explicit numeric IDs
and grid positions, Prometheus datasource references, expressions, reference IDs,
legend strings, range and instant modes, thresholds, units and selected dashboard
settings. It can rebuild basic rows and custom variables. Options and custom
field settings use the builder escape hatches where needed. Row IDs and header
positions are recomputed by Panelist and checked against the input.

Other panel and datasource types, transformations, field overrides, annotations,
links and non-custom variables can require manual work. Unsupported subtrees are
listed by JSON Pointer. A skipped variable may also cause validation to fail if
a query still references it. A non-null Grafana database ID is reported because
Panelist emits `id: null` at dashboard level. The stable UID is preserved.

## Interpret the result

The tool formats the source, builds the local library with `cargo build --locked
--offline`, compiles the emitted program against those exact dependencies and
runs it in a temporary build directory. It compares parsed JSON, ignoring object
order and whitespace and treating equivalent numbers equally. Array order, field
presence, strings, booleans and nulls matter. The comparison covers dashboard
JSON only. It never authenticates to Grafana or runs a datasource query.

| Exit | Meaning |
| --- | --- |
| 0 | All supported data round-tripped without a normalized difference. |
| 1 | Import or verification failed. Treat any generated source as incomplete. |
| 2 | The draft compiled. Review every `unsupported`, `added`, `removed` and `changed` path. |

A newly added default counts as a difference. Fix the builder or document each
intentional difference before using `DashboardSet::write_dir`. Preview changes
with `plan_dir` in a dedicated directory. To run the regression suite locally,
use `python3 -m unittest discover -s scripts -p 'test_import*.py'`.
