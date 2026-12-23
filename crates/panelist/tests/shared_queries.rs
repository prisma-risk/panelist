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

use panelist::prelude::*;
use serde_json::{Value, json};

#[test]
fn shared_results_follow_the_actual_source_id_on_both_targets() -> panelist::Result<()> {
    for mode in [PanelIds::Positional, PanelIds::Stable] {
        for target in [GrafanaTarget::V11_5, GrafanaTarget::V13] {
            let d = Dashboard::new("Results")
                .panel_ids(mode)
                .target(target)
                .datasource(prometheus("metrics"))
                .panel(
                    Stat::new("Summary")
                        .query(DashboardQuery::from_panel("traffic").with_transforms(true)),
                )
                .row(
                    Row::new("Signals").collapsed(true).panel(
                        Timeseries::new("Traffic")
                            .key("traffic")
                            .query(PrometheusQuery::new("rate(requests_total[5m])")),
                    ),
                );
            let r = d.resolve()?;
            let panels: Vec<_> = r.panels().collect();
            assert_eq!(
                panels[0].queries()[0].source_panel_id(),
                Some(panels[1].id())
            );
            assert_eq!(
                panels[0].datasource().map(DataSource::uid),
                Some("-- Dashboard --")
            );
            assert_eq!(panels[1].datasource().map(DataSource::uid), Some("metrics"));
            let wire: Value = serde_json::from_str(&d.to_json()?)?;
            let ds = json!({"type":"datasource","uid":"-- Dashboard --"});
            let consumer = &wire["panels"][0];
            assert_eq!(consumer["datasource"], ds);
            assert_eq!(
                consumer["targets"],
                json!([{"refId":"A","hide":false,"datasource":ds,"panelId":panels[1].id(),"withTransforms":true}])
            );
            assert_eq!(wire["panels"][1]["panels"][0]["id"], panels[1].id());
        }
    }
    Ok(())
}

#[test]
fn macro_accepts_explicit_shared_query() -> panelist::Result<()> {
    let d = dashboard! {
        title: "Shared";
        timeseries "Source" {
            key: "source";
            id: 17;
            query: promql!("up");
        }
        stat "Summary" { query: DashboardQuery::from_panel("source"); }
    };
    let wire: Value = serde_json::from_str(&d.to_json()?)?;
    assert_eq!(wire["panels"][1]["targets"][0]["panelId"], 17);
    assert!(!d.to_json()?.contains("withTransforms"));
    Ok(())
}

#[test]
fn invalid_sources_never_reach_the_wire() {
    let src = Timeseries::new("Source")
        .key("source")
        .query(PrometheusQuery::new("up"));
    let consumer = Stat::new("Summary")
        .key("summary")
        .query(DashboardQuery::from_panel("source"));
    let d = Dashboard::new("Bad").variable(ConstantVariable::new("region", "north"));
    let pair = d.clone().panel(src.clone());
    for bad in [
        d.clone().panel(consumer.clone()),
        d.clone().panel(consumer.clone().key("source")),
        d.clone().panel(consumer.clone()).panel(
            Stat::new("Other")
                .key("source")
                .query(DashboardQuery::from_panel("summary")),
        ),
        d.clone()
            .panel(Text::new("Empty").key("source"))
            .panel(consumer.clone()),
        pair.clone().panel(src.clone()).panel(consumer.clone()),
        pair.clone()
            .panel(consumer.clone().query(PrometheusQuery::new("up"))),
        pair.clone()
            .panel(consumer.clone().datasource(prometheus("prod"))),
        pair.panel(consumer.clone().repeat(Repeat::vertical("region"))),
        d.panel(consumer)
            .row(Row::new("Row").repeat("region").panel(src)),
    ] {
        let Err(errors) = bad.resolve() else {
            panic!("unexpected valid reference")
        };
        assert!(
            errors
                .errors()
                .iter()
                .any(|e| matches!(e, panelist::ValidationError::InvalidDashboardQuery { .. }))
        );
        assert!(bad.to_json().is_err());
    }
}
