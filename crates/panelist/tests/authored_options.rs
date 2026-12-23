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

use panelist::ValidationError;
use panelist::prelude::*;
use serde_json::json;

#[test]
fn extras_cannot_rewrite_dashboard_panel_or_target_identity() {
    let d = Dashboard::new("One")
        .uid("typed")
        .extra("uid", json!("raw"))
        .panel(
            Timeseries::new("Two")
                .id(4)
                .extra("id", json!(6))
                .query(RawQuery::new().ref_id("A").extra("refId", json!("B"))),
        );
    let Err(errors) = d.validate() else {
        panic!("expected collisions")
    };
    let keys: Vec<_> = errors
        .errors()
        .iter()
        .filter_map(|e| match e {
            ValidationError::ReservedProperty { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(keys, ["uid", "refId", "id"]);
    assert!(d.to_json().is_err());
    assert!(serde_json::to_string(&d).is_err());
    assert!(
        Dashboard::new("No UID")
            .extra("uid", json!("raw"))
            .resolve()
            .is_err()
    );
    for key in [
        "gridPos",
        "targets",
        "panels",
        "fieldConfig",
        "type",
        "datasource",
        "options",
    ] {
        assert!(
            Dashboard::new("Extra")
                .panel(Stat::new("Panel").extra(key, json!({})))
                .validate()
                .is_err(),
            "{key}"
        );
    }
    assert!(
        Dashboard::new("Target")
            .panel(
                Stat::new("Panel")
                    .query(RawQuery::new().interval("1m").extra("interval", json!(2)))
            )
            .validate()
            .is_err()
    );
}

#[test]
fn plugin_options_remain_available() -> panelist::Result<()> {
    let json = Dashboard::new("One")
        .extra("weekStart", json!("monday"))
        .panel(
            Stat::new("SQL")
                .option("colorMode", json!("background"))
                .query(
                    RawQuery::new()
                        .extra("format", json!("table"))
                        .extra("rawSql", json!("select 1")),
                ),
        )
        .to_json()?;
    assert!(json.contains(r#""format":"table""#));
    assert!(json.contains(r#""colorMode":"background""#));
    Ok(())
}

#[test]
fn mixed_requires_a_destination_and_nonblank_references() {
    let mixed = |ds| {
        Dashboard::new("Mixed")
            .datasource(DataSource::mixed())
            .variable(ConstantVariable::new("ds", "prod"))
            .panel(Stat::new("Panel").query(PrometheusQuery::new("up").datasource(ds)))
    };
    for ds in [
        DataSource::mixed(),
        prometheus("-- Mixed --"),
        prometheus(" "),
    ] {
        assert!(mixed(ds).validate().is_err());
    }
    assert!(mixed(prometheus("$ds")).validate().is_ok());
    assert!(
        Dashboard::new("D")
            .panel(Stat::new("Panel").query(PrometheusQuery::new("up").ref_id(" ")))
            .validate()
            .is_err()
    );
}

#[test]
fn query_properties_are_checked_just_like_defaults_and_overrides() {
    let invalid = |panel| Dashboard::new("Validation").panel(panel).to_json().is_err();
    for prop in [
        OverrideProperty::Mappings(vec![ValueMapping::range(9., 1.).text("wrong")]),
        OverrideProperty::Mappings(vec![
            ValueMapping::value("1").text("one"),
            ValueMapping::value("1").text("duplicate"),
        ]),
        OverrideProperty::Max(f64::NAN),
        OverrideProperty::Min(f64::INFINITY),
        OverrideProperty::Links(vec![DataLink::new("Go", "/$miss")]),
    ] {
        assert!(invalid(
            Stat::new("Query").query(PrometheusQuery::new("up").field_property(prop.clone()))
        ));
        assert!(invalid(
            Stat::new("Override").override_field(FieldOverride::by_name("F").property(prop))
        ));
    }
    assert!(invalid(Stat::new("Default").min(f64::NEG_INFINITY)));
    assert!(invalid(
        Stat::new("Default").data_link(DataLink::new("Go", "/$miss"))
    ));
    assert!(!invalid(Stat::new("Link").data_link(DataLink::new(
        "Go",
        "/${__data.fields.a}/${__value.raw}/${__field.name}/${__series.name}"
    ))));
}

#[test]
fn references_in_annotations_and_durations_resolve() {
    let d = Dashboard::new("Variables")
        .variable(ConstantVariable::new("region", "north"))
        .variable(ConstantVariable::new("region", "south"))
        .annotation(PrometheusAnnotation::new("Deploy", "$missing").datasource(prometheus("$ds")));
    let Err(errors) = d.validate() else {
        panic!("expected undeclared references")
    };
    assert_eq!(errors.errors().len(), 3);
    for value in [
        "nowhere",
        "now-1d/foo",
        "now+",
        "now/2d",
        "now-☀",
        "$",
        "$undeclared",
        "$region!",
        "${region",
    ] {
        assert!(
            Dashboard::new("D")
                .variable(ConstantVariable::new("region", "1m"))
                .panel(Stat::new("P").time_from(value))
                .validate()
                .is_err(),
            "{value}"
        );
    }
    assert!(
        Dashboard::new("D")
            .panel(Stat::new("P").time_shift("$"))
            .validate()
            .is_err()
    );
}

#[test]
fn panel_minimum_does_not_imply_a_query_step() -> panelist::Result<()> {
    let d = Dashboard::new("Time")
        .variable(ConstantVariable::new("span", "5m"))
        .panel(
            Timeseries::new("P")
                .min_interval("1m")
                .time_from("now-7d/d")
                .time_shift("${span}")
                .query(PrometheusQuery::new("a"))
                .query(PrometheusQuery::new("b").interval("10s")),
        );
    let r = d.resolve()?;
    let intervals: Vec<_> = r
        .panels()
        .flat_map(|p| p.queries())
        .map(|q| (q.interval(), q.explicit_interval()))
        .collect();
    assert_eq!(intervals, [(Some("1m"), None), (Some("10s"), Some("10s"))]);
    Ok(())
}
