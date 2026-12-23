//
//  ░█▀█░█▀█░█▀█░█▀▀░█░░░▀█▀░█▀▀░▀█▀
//  ░█▀▀░█▀█░█░█░█▀▀░█░░░░█░░▀▀█░░█░
//  ░▀░░░▀░▀░▀░▀░▀▀▀░▀▀▀░▀▀▀░▀▀▀░░▀░
//
//  Panelist — Strongly Typed Grafana Dashboards
//  https://github.com/prisma-risk/panelist
//
//  Copyright (c) 2026 PrismaRisk Inc.
//
//  Licensed under the Apache License, Version 2.0 (the "License");
//  you may not use this file except in compliance with the License.
//  You may obtain a copy of the License at
//
//      https://www.apache.org/licenses/LICENSE-2.0
//
//  Unless required by applicable law or agreed to in writing, software
//  distributed under the License is distributed on an "AS IS" BASIS,
//  WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
//  See the License for the specific language governing permissions and
//  limitations under the License.
//

use panelist::{
    DashboardSet, ValidationError,
    prelude::*,
    render::DirectoryChange,
    v2::{AutoGrid, Condition, Group, Layout, Operator, Tile, Visibility},
};
use serde_json::{Value, json};

fn dashboard() -> Dashboard {
    Dashboard::new("Service")
        .uid("service")
        .format(GrafanaFormat::V2)
}

fn value(d: &Dashboard) -> Value {
    let bytes = d
        .to_json()
        .unwrap_or_else(|e| panic!("could not render V2: {e}"));
    serde_json::from_str(&bytes).unwrap_or_else(|e| panic!("invalid V2 JSON: {e}"))
}

fn invalid(d: Dashboard, reason: &str) {
    let Err(errors) = d.validate() else {
        panic!("expected {reason}")
    };
    assert!(errors.to_string().contains(reason), "{errors}");
    assert!(d.to_json().is_err());
    assert!(serde_json::to_value(&d).is_err());
}

#[test]
fn profiles_gate_output_independently_of_the_classic_schema() {
    assert!(
        GrafanaTarget::ALL
            .iter()
            .all(|t| t.supports(GrafanaFormat::Classic))
    );
    assert!(GrafanaTarget::V13.supports(GrafanaFormat::V2));
    assert!(!GrafanaTarget::V11_5.supports(GrafanaFormat::V2));
    let old = dashboard().target(GrafanaTarget::V11_5).schema_version(42);
    assert!(matches!(
        old.resolve().unwrap_err().errors(),
        [ValidationError::UnsupportedFormat { .. }]
    ));
    let classic = Dashboard::new("Classic").target(GrafanaTarget::V13);
    assert_eq!(value(&classic)["schemaVersion"], 42);
    let doc = value(&dashboard());
    assert_eq!(doc["apiVersion"], "dashboard.grafana.app/v2");
    assert_eq!(doc["metadata"], json!({"name":"service"}));
    assert!(doc["spec"].get("panels").is_none());
    assert_eq!(doc["spec"]["layout"]["kind"], "GridLayout");
    assert_eq!(doc, serde_json::to_value(dashboard()).unwrap());
}

#[test]
fn classic_only_fields_never_disappear_silently() {
    invalid(
        Dashboard::new("Missing").format(GrafanaFormat::V2),
        "requires a dashboard UID",
    );
    invalid(dashboard().schema_version(42), "schema_version");
    invalid(
        dashboard().variable(QueryVariable::new(
            "host",
            RawQuery::new()
                .datasource(prometheus("metrics"))
                .expression("up")
                .extra("ignored", json!(true)),
        )),
        "raw variable query properties",
    );
    invalid(dashboard().version(1), "version");
    invalid(dashboard().extra("snapshot", json!(true)), "snapshot");
    invalid(
        dashboard().panel(Text::new("Docs").extra("extraPanel", json!(true))),
        "extraPanel",
    );
    invalid(
        dashboard().annotation(RawAnnotation::new("History")),
        "raw annotation",
    );
    invalid(
        dashboard().panel(Stat::new("Data").query(RawQuery::new())),
        "plugin ID",
    );
    invalid(
        Dashboard::new("Classic").v2_layout(Layout::grid(["a"])),
        "v2_layout",
    );
}

#[test]
fn dsl_and_builders_have_identical_native_output() {
    let d = dashboard! {
        title:"Service"; uid:"service"; target:v13; format:v2;
        v2_layout: AutoGrid::new(["docs"]);
        text "Docs" {key:"docs";}
    };
    let expected = dashboard()
        .v2_layout(AutoGrid::new(["docs"]))
        .panel(Text::new("Docs").key("docs"));
    assert_eq!(d, expected);
    assert_eq!(d.to_json().unwrap(), expected.to_json().unwrap());
    assert_eq!(d.resolve().unwrap().format(), GrafanaFormat::V2);
}

#[test]
fn row_local_grids_preserve_runs_on_both_sides_of_a_row() {
    let d = dashboard()
        .panel(Text::new("Before").width(24).height(12))
        .row(
            Row::new("Details")
                .collapsed(true)
                .panel(Text::new("Inside")),
        )
        .panel(Text::new("After"));
    let doc = value(&d);
    let rows = &doc["spec"]["layout"]["spec"]["rows"];
    assert_eq!(rows.as_array().unwrap().len(), 3);
    for (i, id) in [1, 3, 4].into_iter().enumerate() {
        let spec = &rows[i]["spec"];
        let item = &spec["layout"]["spec"]["items"][0]["spec"];
        assert_eq!(item["y"], 0);
        assert_eq!(item["element"]["name"], format!("panel-{id}"));
        if i != 1 {
            assert_eq!(spec["hideHeader"], true);
        }
    }
    assert_eq!(rows[1]["spec"]["collapse"], true);
    assert_eq!(doc["spec"]["elements"].as_object().unwrap().len(), 3);
}

#[test]
fn rearranging_groups_only_changes_layout() {
    let d = dashboard()
        .panel(Text::new("One").key("a").id(10).width(12))
        .panel(Text::new("Two").key("b").width(12))
        .panel(Text::new("Three").key("c"));
    let grouped = d.clone().v2_layout(Layout::tabs([
        Group::new("First", Layout::grid(["b", "a"])),
        Group::new("Second", AutoGrid::new(["c"])),
    ]));
    let resolved = grouped.resolve().unwrap();
    let panels: Vec<_> = resolved.panels().collect();
    assert_eq!(panels[0].fixed_grid_pos().unwrap().x, 12);
    assert_eq!(panels[1].fixed_grid_pos().unwrap().x, 0);
    assert_eq!(panels[2].fixed_grid_pos(), None);
    let a = value(&d);
    let b = value(&grouped);
    assert_eq!(a["spec"]["elements"], b["spec"]["elements"]);
    assert_ne!(a["spec"]["layout"], b["spec"]["layout"]);
}

#[test]
fn each_group_has_independent_overflow_checks() {
    let d = dashboard()
        .panel(Text::new("Tall").key("a").height(u16::MAX).width(24))
        .panel(Text::new("More").key("b").height(5).width(24))
        .panel(Text::new("Last").key("c").width(24));
    assert!(d.validate().is_err());
    assert!(
        d.clone()
            .v2_layout(Layout::rows([
                Group::new("One", Layout::grid(["a"])),
                Group::new("Two", Layout::grid(["b", "c"])),
            ]))
            .validate()
            .is_ok()
    );
    assert!(
        d.v2_layout(AutoGrid::new(["a", "b", "c"]))
            .validate()
            .is_ok()
    );
}

#[test]
fn layout_validation_rejects_lost_duplicated_or_unbound_panels() {
    let d = dashboard().panel(Text::new("A").key("a"));
    invalid(d.clone().v2_layout(Layout::grid(["x"])), "unknown");
    invalid(
        d.clone().v2_layout(Layout::grid(["a", "a"])),
        "already placed",
    );
    invalid(
        d.clone().v2_layout(Layout::grid(Vec::<String>::new())),
        "missing from",
    );
    invalid(
        d.clone()
            .panel(Text::new("B").key("a"))
            .v2_layout(Layout::grid(["a"])),
        "duplicate panel key",
    );
    invalid(
        d.clone()
            .panel(Text::new("B"))
            .v2_layout(Layout::grid(["a"])),
        "requires a panel key",
    );
    invalid(
        d.clone()
            .row(Row::new("Other"))
            .v2_layout(Layout::grid(["a"])),
        "authored row",
    );
    invalid(
        d.clone().v2_layout(AutoGrid::new(["a"]).max_columns(0)),
        "max_columns",
    );
    invalid(
        d.clone().v2_layout(Layout::tabs([Group::new(
            "One",
            Layout::tabs([Group::new("Two", Layout::grid(["a"]))]),
        )])),
        "directly contain tabs",
    );
    invalid(
        d.clone().v2_layout(Layout::tabs([
            Group::new("One", Layout::grid(["a"])).collapsed(true)
        ])),
        "cannot collapse",
    );
    invalid(d.v2_layout(Layout::rows([])), "at least one group");
    invalid(
        dashboard()
            .panel(Text::new("A").key("a").grid_pos(GridPos::new(0, 0, 8, 2)))
            .v2_layout(AutoGrid::new(["a"])),
        "fixed position",
    );
}

#[test]
fn typed_visibility_and_repeats_require_declared_variables() {
    let d = dashboard().panel(Text::new("A").key("a"));
    let condition = Condition::variable("env", Operator::NotMatches, "^test");
    let tile = Tile::new("a")
        .repeat("env")
        .visibility(Visibility::hide([condition.clone(), Condition::HasData(false)]).match_any());
    invalid(
        d.clone().v2_layout(AutoGrid::new([tile.clone()])),
        "undeclared variable",
    );
    invalid(
        d.clone().v2_layout(Layout::rows([
            Group::new("A", Layout::grid(["a"])).visibility(Visibility::show([condition]))
        ])),
        "undeclared variable",
    );
    invalid(
        d.clone()
            .v2_layout(Layout::rows([Group::new("A", Layout::grid(["a"]))
                .visibility(Visibility::show([Condition::HasData(true)]))])),
        "data condition",
    );
    invalid(
        d.clone().v2_layout(AutoGrid::new([
            Tile::new("a").visibility(Visibility::show([]))
        ])),
        "requires a condition",
    );
    let doc = value(
        &d.variable(CustomVariable::new("env", ["test", "live"]))
            .v2_layout(AutoGrid::new([tile])),
    );
    let item = &doc["spec"]["layout"]["spec"]["items"][0]["spec"];
    assert_eq!(item["repeat"], json!({"mode":"variable","value":"env"}));
    let rule = &item["conditionalRendering"]["spec"];
    assert_eq!(rule["condition"], "or");
    assert_eq!(rule["visibility"], "hide");
    assert_eq!(rule["items"][0]["spec"]["operator"], "notMatches");
}

#[test]
fn queries_are_scoped_to_their_data_plugin_and_share_resolved_ids() {
    let d = dashboard()
        .datasource(prometheus("metrics"))
        .panel(
            Stat::new("Source")
                .key("src")
                .id(42)
                .query(PrometheusQuery::new("up").hidden(true)),
        )
        .panel(
            Stat::new("Consumer")
                .key("dest")
                .id(7)
                .query(DashboardQuery::from_panel("src").with_transforms(true)),
        );
    let doc = value(&d);
    let query =
        |key: &str| &doc["spec"]["elements"][key]["spec"]["data"]["spec"]["queries"][0]["spec"];
    assert_eq!(query("panel-42")["hidden"], true);
    assert_eq!(query("panel-42")["query"]["spec"], json!({"expr":"up"}));
    assert_eq!(query("panel-42")["query"]["datasource"]["name"], "metrics");
    assert_eq!(
        query("panel-7")["query"]["datasource"]["name"],
        "-- Dashboard --"
    );
    assert_eq!(
        query("panel-7")["query"]["spec"],
        json!({"panelId":42,"withTransforms":true})
    );
    invalid(
        d.variable(CustomVariable::new("env", ["test", "live"]))
            .v2_layout(Layout::rows([
                Group::new("Overview", Layout::grid(["src"])).repeat("env"),
                Group::new("Report", Layout::grid(["dest"])),
            ])),
        "repeated panel",
    );
}

#[test]
fn directory_plans_distinguish_placement_edits_and_renames()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let set = |uid: &str, layout: Layout| {
        DashboardSet::new().dashboard(
            dashboard()
                .uid(uid)
                .panel_ids(PanelIds::Stable)
                .panel(Text::new("Docs").key("docs"))
                .v2_layout(layout),
        )
    };
    set("docs", Layout::grid(["docs"])).write_dir(dir.path())?;
    let changed = set("docs", AutoGrid::new(["docs"]).into());
    let plan = changed.plan_dir(dir.path())?.to_string();
    assert!(plan.contains("layout changed"));
    assert!(!plan.contains("settings changed"));
    changed.write_dir(dir.path())?;
    changed.check_dir(dir.path())?;
    let renamed = set("other", AutoGrid::new(["docs"]).into());
    assert!(matches!(
        renamed.plan_dir(dir.path())?.changes(),
        [DirectoryChange::RenameCandidate { .. }]
    ));
    Ok(())
}

#[test]
fn raw_plugin_objects_sort_recursively_and_remain_in_their_plugin_scope() {
    fn build(payload: Value) -> Dashboard {
        dashboard().panel(
            RawPanel::new("example-panel", "Example")
                .option("optionsList", payload.clone())
                .query(
                    RawQuery::new()
                        .datasource(DataSource::new("example-source", "source"))
                        .extra("pluginConfig", payload),
                ),
        )
    }
    let a = build(json!([{"z": 1, "a": {"b": false, "a": 2}}]));
    let b = build(json!([{"a": {"a": 2, "b": false}, "z": 1}]));
    assert_eq!(a.to_json_pretty().unwrap(), b.to_json_pretty().unwrap());
    let doc = value(&a);
    let p = &doc["spec"]["elements"]["panel-1"]["spec"];
    let q = &p["data"]["spec"]["queries"][0]["spec"]["query"];
    assert_eq!(q["group"], "example-source");
    assert_eq!(q["datasource"]["name"], "source");
    assert_eq!(q["spec"]["pluginConfig"][0]["a"]["a"], 2);
    assert_eq!(p["vizConfig"]["group"], "example-panel");
    assert_eq!(
        p["vizConfig"]["spec"]["options"]["optionsList"],
        q["spec"]["pluginConfig"]
    );
}

#[test]
fn stable_plans_and_format_migrations_report_the_right_change()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let set = |format, expr: &str| {
        DashboardSet::new().dashboard(
            dashboard()
                .format(format)
                .panel_ids(PanelIds::Stable)
                .panel(
                    Stat::new("Health")
                        .key("health")
                        .query(PrometheusQuery::new(expr)),
                ),
        )
    };
    set(GrafanaFormat::Classic, "up").write_dir(dir.path())?;
    let resource = set(GrafanaFormat::V2, "up");
    assert!(
        resource
            .plan_dir(dir.path())?
            .to_string()
            .contains("format changed")
    );
    resource.write_dir(dir.path())?;
    let revised = set(GrafanaFormat::V2, "sum(up)").plan_dir(dir.path())?;
    assert!(
        revised
            .to_string()
            .contains("queries or transformations changed")
    );
    assert!(!revised.to_string().contains("layout changed"));
    Ok(())
}
