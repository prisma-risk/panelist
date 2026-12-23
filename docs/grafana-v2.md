<!-- SPDX-License-Identifier: Apache-2.0 -->
# Grafana 13 and V2 dashboards

Grafana 13 is a server release. V2 is its [current dashboard JSON model](https://grafana.com/docs/grafana/latest/visualizations/dashboards/build-dashboards/view-dashboard-json-model/).
A V1 resource wraps a Classic dashboard in `spec`. V2 separates panel
definitions in `spec.elements` from their placement in `spec.layout`.
A Classic dashboard with `schemaVersion: 42` is still Classic.

## Choose a format

Keep Classic if you use Grafana 11.5, the Classic importer, or tooling that
expects a top-level `panels` array. Use V2 for Grafana 13 resource consumers
or [dynamic grouping](https://grafana.com/docs/grafana/latest/visualizations/dashboards/build-dashboards/create-dashboard/dashboard-groupings/).
The target and format are independent. Check `target.supports(format)` when
the deployment target comes from configuration.

```rust
use panelist::prelude::*;

let source = Dashboard::new("Service").uid("service")
    .row(Row::new("Overview").panel(Stat::new("Health").query(promql!("up"))));
let classic = source.clone().target(GrafanaTarget::V11_5).to_json_pretty()?;
let resource = source.target(GrafanaTarget::V13)
    .format(GrafanaFormat::V2).to_json_pretty()?;
# Ok::<(), panelist::Error>(())
```

The same `dashboard!` input accepts `target: v13; format: v2;`. An explicit
V2 layout is optional. The default conversion uses a fixed grid, or a stack
of row-local grids if the dashboard has rows. Each row starts at zero.
Explicit positions are local to the containing grid in V2. A run of loose
panels between rows becomes a headerless row. Row headers never become
V2 elements. Collapsed state, repeat variables and panel repeat direction
survive the conversion.

## Choose a layout

A custom layout references keyed top-level panels. Keep panel authoring
order stable or select `PanelIds::Stable` to keep IDs across reordering
of the declarations themselves. Each reference becomes `panel-<resolved ID>`.
Moving a reference from one group to another only changes the layout.

```rust
use panelist::prelude::*;
use panelist::v2::{AutoGrid, Condition, Group, Layout, Operator, Tile, Visibility};

let layout = Layout::tabs([
    Group::new("Fleet", AutoGrid::new([
        Tile::new("uptime").repeat("region"),
    ]).max_columns(3)),
    Group::new("Operations", Layout::rows([
        Group::new("Guide", Layout::grid(["guide"])).collapsed(true)
    ])).visibility(Visibility::show([
        Condition::variable("region", Operator::Equals, "west"),
    ])),
]);
let dashboard = Dashboard::new("Fleet").uid("fleet")
    .format(GrafanaFormat::V2)
    .panel_ids(PanelIds::Stable)
    .datasource(prometheus("metrics"))
    .variable(CustomVariable::new("region", ["west", "east"]))
    .panel(Stat::new("Uptime").key("uptime")
        .query(promql!(r#"up{region="$region"}"#)))
    .panel(Text::new("Guide").key("guide").content("Check the runbook."))
    .v2_layout(layout);
dashboard.validate()?;
# Ok::<(), panelist::Error>(())
```

- `Layout::grid` uses each panel's existing size and packs keys in order.
  Every grid has its own 24-column flow and overflow checks.
- `AutoGrid` lets Grafana choose positions and sizes at display time.
  Fixed positions and directional repeats are errors here. Apply `Tile::repeat`
  to repeat by variable. `ResolvedPanel::fixed_grid_pos()` returns `None`
  for a responsive tile. The older `grid_pos()` accessor reports its
  authored dimensions at the origin.
- `Layout::rows` and `Layout::tabs` take named groups. Each group owns a
  layout and may repeat by variable. A tab cannot collapse or directly
  contain another tabs layout.
- `Visibility::show` and `Visibility::hide` match all conditions by default.
  Add `.match_any()` to match one or more. Variable comparisons accept
  equality, inequality and regular expressions. Use a bare declared variable
  name. `Condition::HasData(bool)` applies to tiles.
- Custom layouts reject missing, duplicate and unplaced keys, and cannot
  be combined with top-level `Row` declarations. Use `Layout::rows` instead.
  Dashboard queries cannot share a repeated panel's results.

## Publish and review

`to_json`, `to_json_pretty`, Serde, `write_json` and `DashboardSet` use the
same selected format. For a new V2 resource, send the complete document to
`POST /apis/dashboard.grafana.app/v2/namespaces/default/dashboards?fieldValidation=Strict`
on Grafana 13. The dashboard UID supplies `metadata.name`. The client owns
authentication, namespace, update conflicts and server-managed metadata.
The legacy `/api/dashboards/db` request envelope belongs to Classic.

Review a directory with `DashboardSet::plan_dir` before writing. A format
change replaces the corresponding JSON file. V2 plans distinguish layout,
settings and element changes. Keep separate directories for parallel Classic
and V2 exports of the same UID.

## Boundaries

V2 requires a UID and rejects Classic schema overrides, nonzero dashboard
versions, arbitrary top-level dashboard or panel extras and raw annotations.
A raw query needs a datasource plugin ID. Query variables require an
expression and reject unmodeled raw query properties. Plugin options, field overrides,
raw query payloads and transformations remain in their corresponding plugin
objects. Panelist does not infer a third-party plugin's own schema.
The [import tool](importing.md) reads Classic only. If starting with an
existing dashboard, verify its Classic import before opting into V2.

See the [dynamic fixture](../crates/panelist/tests/golden/v2/dynamic.json)
and [verification contract](schema-compatibility.md#verification-today).
