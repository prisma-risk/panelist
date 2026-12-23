<!-- SPDX-License-Identifier: Apache-2.0 -->
# Grafana schema compatibility

Panelist defaults to Classic and supports opt-in [V2 resources](grafana-v2.md)
on Grafana 13. The target selects the server release. The format selects the
JSON model. Choose Classic for existing file consumers and Grafana 11.5.
Choose V2 for resource APIs, tabs, responsive grids and conditional rendering.

Primary references:

- [Grafana dashboard JSON models](https://grafana.com/docs/grafana/latest/visualizations/dashboards/build-dashboards/view-dashboard-json-model/)
- [Grafana dashboard HTTP API](https://grafana.com/docs/grafana/latest/developer-resources/api-reference/http-api/dashboard/)
- [Grafana dashboard provisioning](https://grafana.com/docs/grafana/latest/administration/provisioning/)
- [Grafana Foundation SDK](https://github.com/grafana/grafana-foundation-sdk)
- [Grafana V2 dashboard schema source](https://github.com/grafana/grafana/blob/v13.0.2/apps/dashboard/pkg/apis/dashboard/v2/dashboard_spec.cue)

The Foundation SDK is a naming and schema reference. It currently publishes
builders for Go, TypeScript, Python, Java, and PHP, but not Rust. Panelist does
not reproduce its generated builder shape; its value is the smaller semantic
API, deterministic layout, and Rust-native composition.

## Grafana targets

`GrafanaTarget` names the Grafana release line a dashboard is written for. Its release profile specifies the Classic schema and the available V2 API and query versions. Check `target.supports(format)` before exporting for a fleet.

The schema version matters because Grafana runs every Classic migration newer than a dashboard's stored `schemaVersion` each time it loads that dashboard, and writes the migrated version back on save. Emitting a version older than the running Grafana's current one makes Grafana rewrite the dashboard, so its export no longer matches the committed file. Emitting a newer one tells Grafana to skip migrations: an older Grafana relabels the dashboard with its own current version and runs nothing.

Each target's number is `DASHBOARD_SCHEMA_VERSION` in [`public/app/features/dashboard/state/DashboardMigrator.ts`](https://github.com/grafana/grafana/blob/v13.0.2/public/app/features/dashboard/state/DashboardMigrator.ts) at the verified release tag. Grafana 13's backend constant `LATEST_VERSION` in [`apps/dashboard/pkg/migration/schemaversion/migrations.go`](https://github.com/grafana/grafana/blob/v13.0.2/apps/dashboard/pkg/migration/schemaversion/migrations.go) agrees.

| Target | Verified release | `schemaVersion` |
| --- | --- | --- |
| `V11_5` | 11.5.2 | 40 |
| `V13` (default) | 13.0.2 | 42 |

The same constant at the release tags in between, read on 2026-10-17: 11.0.0 has 39; 11.4.0 and 11.5.2 have 40; 11.6.0, 12.0.0 and 12.1.0 have 41; 12.2.0, 12.3.0, 12.4.0 and 13.0.2 have 42. Two migrations separate 40 from 42. Version 41 deletes the legacy `timepicker.time_options` key, which Panelist never emits. Version 42 makes every `custom.hideFrom` override with `viz: true` also set `tooltip: true`; Panelist has no typed `hideFrom`, so the only way to emit one is a raw override, and at 42 Grafana takes that value as written. Grafana 13's migrator calls 42 the final Classic version: new migrations go into panel plugins instead.

For Classic dashboards, the two targets differ only in `schemaVersion`. The goldens rendered for each target are byte-identical apart from that line, and a golden test enforces it, so a future gate has to be listed there on purpose.

`Dashboard::schema_version(N)` stays as an escape hatch for releases no target covers, such as 11.6 through 12.1. It overrides only the number; every other property is still shaped for the target.

## Serialization contract

The public authoring types do not expose the internal Grafana structs. A
serialization pass:

1. validates the authored dashboard,
2. reserves explicit IDs and assigns the missing ones, positionally or from a stable hash of each panel's identity,
3. assigns missing target refs in `A`, `B`, … order,
4. resolves dashboard, panel, and query datasource inheritance,
5. places panels in deterministic fixed grids or resolves responsive tile references,
6. converts semantic units, thresholds, legends, fields, variables, and links,
7. serializes ordered maps and structs to stable JSON.

Steps 1 to 5 form one resolution pass. Its result is public as the read-only `ResolvedDashboard` from `Dashboard::resolve`, and serialization lowers that same value, so what callers inspect is what Grafana receives. `ResolvedDashboard` pairs resolved facts with authored typed values, never with wire structs, so exposing it does not freeze the wire model. Fixed positions are local to each V2 grid. Responsive tiles return `None` from `fixed_grid_pos()`.

Struct fields retain their declared order. Dynamic object keys, including raw
plugin options inside arrays, are sorted recursively before serialization.
Array order is significant for panels, targets and overrides. CI compares the
same golden bytes with the default serde_json map and with `preserve_order`.

The release profile in `target.rs` selects a supported backend before resolution.
`grafana/classic.rs` emits the Classic envelope and flattens expanded rows.
`grafana/v2/` builds the V2 envelope, elements, controls and layout directly
from the same resolved model. Both use shared plugin fields, query payloads,
options, links and transformations. The macro only calls authoring methods.
A V2 layout references panel keys, so grouping changes do not affect panel
identity. See [the V2 guide](grafana-v2.md) for validation and migration.

## Compatibility policy

- A patch release must not change pretty JSON for identical authoring input
  unless it fixes invalid Grafana output; such a fix needs a golden-file diff.
- A minor release may add omitted properties or new typed features, but should
  preserve existing builder and DSL behavior.
- A schema-version bump must cite the Grafana change it adopts and include an
  import/provisioning verification against that Grafana release.
- Every `GrafanaTarget` must have its own golden directory and a round trip through its verified release in `make verify-grafana`. A target is added only together with that proof, and a target's `schemaVersion` changes only with a new proof.
- The default target moves to a newer release only in a minor release, because it changes `schemaVersion` for every dashboard that does not name a target.
- Stable panel IDs are part of the output contract. The derivation documented on `PanelIds::Stable` never changes; a different derivation would be a new `PanelIds` variant.
- Raw query/panel/extra values are best-effort escape hatches and cannot carry
  the same cross-version compatibility guarantee as typed properties.

## Verification today

The cases in `tests/golden.rs` cover basic panels, route performance, stable IDs,
panel features, keyed tables and variable controls. The test checks the file
inventory of each target. Each release has six Classic fixtures.
Grafana 13 also receives [seven V2 resources](../crates/panelist/tests/golden/v2),
including a dynamic layout. The verifier sends V2 resources with strict field
validation to the namespaced API and checks every emitted leaf and empty
container against a fresh GET. It prefixes V2 names to isolate them from the
Classic copies in the same instance. The browser test exercises both models,
changes the selected region, opens a conditionally visible tab, expands a row
and checks its panel text. The tests do not require live metrics backends.

Run `make verify-grafana` with Docker and jq. CI also runs a browser check per
release. With Google Chrome, npm and Node installed, run the same check locally.

```sh
driver=$(mktemp -d)
npm install --prefix "$driver" --ignore-scripts playwright-core@1.56.1
NODE_PATH="$driver/node_modules" VERIFY_BROWSER=1 make verify-grafana
```

Grafana Classic stores 0 for a visible selector, 1 for the value alone and 2
for a hidden selector. The variable test verifies interpolation after the UI
rebuilds the custom choices from their escaped query. Earlier versions wrote
1 for `hidden(true)`. Migrate to `VariableVisibility::ValueOnly` for that behavior.

## Historical import proof

On 2026-10-17, every committed golden dashboard was rendered for each target and round-tripped through that target's release: the goldens in [`tests/golden/v11_5`](../crates/panelist/tests/golden/v11_5) through `grafana/grafana-oss:11.5.2`, and the goldens in [`tests/golden`](../crates/panelist/tests/golden) through `grafana/grafana-oss:13.0.2`. The script checks that each container reports exactly the expected version before posting anything. All eight round trips came back with zero dropped, altered, retyped, or blocked properties:

| Golden | Leaves | Empty containers | 11.5.2 | 13.0.2 |
| --- | --- | --- | --- | --- |
| `basic.json` | 97 | 6 | pass | pass |
| `route_performance.json` | 483 | 18 | pass | pass |
| `stable_ids.json` | 109 | 12 | pass | pass |
| `panel_features.json` | 224 | 9 | pass | pass |

`stable_ids.json` uses `PanelIds::Stable`, so this also proves both releases store panel IDs from the stable range (up to nine digits, on rows, keyed and unkeyed panels, and panels nested in a collapsed row) unchanged. Grafana's dashboard schema types a panel `id` as `uint32` in both releases.

`panel_features.json`, added and round-tripped through both releases on 2026-10-18, covers panel query options and time overrides (`interval`, `maxDataPoints`, `timeFrom`, `timeShift`, `hideTimeOverride`), horizontal and vertical panel repeats (`repeat`, `repeatDirection`, `maxPerRow`) and a row repeat, `value`, `range`, `regex`, and `special` value mappings with their `index`, panel header links and field data links in defaults and in an override, and an annotation list holding a configured built-in entry and two Prometheus annotation queries in the migrated `target` shape.

The proof is about storage through the HTTP API, which is what provisioning and import rely on. A probe the same day posted the previous goldens, at `schemaVersion` 41, to Grafana 11.5.2, whose current version is 40, and got 41 back, so the legacy API does not migrate on save; the migrations described above run in the browser when a dashboard is opened.

The rest of this section records the method and the first proof.

On 2026-08-17, both committed golden dashboards were round-tripped through a
real `grafana/grafana-oss:13.0.2` instance — the newest 13.x image published
to Docker Hub at the time. (An earlier version of this document claimed the
0.1 bootstrap import was verified against "Grafana OSS 13.1.0"; that version
was never published, the claim was wrong, and this section replaces it
rather than repeating it.)

The check is deliberately stricter than "Grafana accepted the POST and
returned 200." Grafana accepts a dashboard save even when it silently drops
a property it does not understand — a 200 status proves Panelist emitted
valid JSON, not that Grafana kept what was in it. So for each golden,
[`scripts/verify-grafana.sh`](../scripts/verify-grafana.sh):

1. `POST /api/dashboards/db` the golden JSON with `overwrite: true`.
2. `GET /api/dashboards/uid/<uid>` it straight back.
3. Walks the posted document in two categories, checked to different
   standards:
   - Every **leaf** — every value that is not itself an object or array,
     including `null` and `false` — must still be present, with the same
     value, at the same path in the returned document.
   - Every **empty container** (`{}` or `[]` in the posted document) must
     still be present as the same container type (object stays an object,
     array stays an array), but its *value* is not compared. Grafana
     routinely adds entries into an empty container on save —
     `annotations.list: []` picking up Grafana's built-in "Annotations &
     Alerts" entry is a documented case — and that addition is exactly the
     kind this check already ignores everywhere else, so comparing values
     here would misreport a legitimate addition as a drop.

   Additions elsewhere are ignored automatically in both categories (the
   walk only visits paths the posted document has). The only rewrites
   ignored are the ones Grafana is documented to make on every save: the
   top-level `id`, `version`, and `uid`, and each panel's `pluginVersion`.
   Anything else missing, value-altered (a leaf), or retyped (a container)
   is reported with its JSON path.

   A fourth outcome, `blocked`, covers the case where a checked path cannot
   be reached because Grafana returned a scalar where the posted document
   had a non-empty container. The path walk resolves one segment at a time
   for this reason: jq's `getpath` treats indexing *through* a scalar as a
   hard error, which would abort the comparison — and, under
   `set -euo pipefail`, the whole run, silently skipping every golden later
   in the loop. A `blocked` report names the offending ancestor and the
   type it came back as.

Both goldens round-tripped with **zero dropped, altered, retyped, or
blocked properties**:

- [`basic.json`](../crates/panelist/tests/golden/basic.json) (uid
  `golden-service`, 97 leaf properties and 6 empty containers checked) —
  rows, stat and time-series panels, thresholds, datasource references, a
  custom variable, and grid positions all came back unchanged, including
  every `false`-valued `hide` flag on a query target, every `collapsed`
  flag on a row, and every empty container (`timepicker`, `annotations.list`,
  `links`, the time-series panel's empty `options.legend.calcs`, and both
  panels' empty `fieldConfig.overrides` arrays).
- [`route_performance.json`](../crates/panelist/tests/golden/route_performance.json)
  (uid `route-performance`, 483 leaf properties and 18 empty containers
  checked) — the acceptance dashboard for the whole typed-transformations
  effort. Confirmed preserved:
  panel transformations (`timeSeriesTable`, `joinByField`, and `organize`,
  chained on the table panel), typed table cell options
  (`color-background` and `sparkline` cell renderers, including the
  sparkline's `hideValue`/`lineWidth`), typed table column sorting
  (`options.sortBy`), Prometheus result formats (`time_series`, `table`, and
  `heatmap` all exercised across the dashboard's queries), and typed heatmap
  options (color scheme, color steps, cell gap, calculate, and Y axis unit
  and placement).

Run `make verify-grafana` to reproduce this check locally, or `scripts/verify-grafana.sh 11.5.2` for one release. Set `VERIFY_GRAFANA_PORT` when port 3000 is taken. The live check runs as a separate CI job and requires Docker and network access.
