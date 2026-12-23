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

use panelist::{lint::Rule, prelude::*};

#[test]
fn advisory_findings_keep_context_and_are_opt_in() -> panelist::Result<()> {
    let d = Dashboard::new("Checkout")
        .uid("checkout")
        .datasource(prometheus("metrics"))
        .variable(ConstantVariable::new("old", "x"))
        .row(
            Row::new("Logs").collapsed(true).panel(
                Stat::new("Rate")
                    .key("events")
                    .unit(Unit::PercentUnit)
                    .thresholds(Thresholds::absolute(Color::Green).step(95., Color::Red))
                    .query(LokiQuery::new("{job=\"api\"}").ref_id("Q")),
            ),
        );
    let before = d.to_json()?;
    let report = d.lint()?;
    assert_eq!(report.findings().len(), 3);
    let mismatch = &report.findings()[1];
    assert_eq!(mismatch.rule, Rule::DatasourceMismatch);
    assert_eq!(mismatch.uid.as_deref(), Some("checkout"));
    assert_eq!(mismatch.row.as_deref(), Some("Logs"));
    assert_eq!(mismatch.panel_key.as_deref(), Some("events"));
    assert_eq!(mismatch.ref_id.as_deref(), Some("Q"));
    assert!(report.to_string().contains("[unit-scale]"));
    assert!(report.clone().strict().is_err());
    assert!(
        report
            .ignore(Rule::UnitScale)
            .ignore(Rule::UnusedVariable)
            .ignore(Rule::DatasourceMismatch)
            .strict()
            .is_ok()
    );
    assert_eq!(d.to_json()?, before);
    assert!(Dashboard::new("").lint().is_err());
    Ok(())
}

#[test]
fn range_advice_respects_request_semantics() -> panelist::Result<()> {
    let base = PrometheusQuery::new("rate(a_total[$__rate_interval])");
    let panel = |title| Timeseries::new(title).unit(Unit::Seconds);
    let d = Dashboard::new("Range")
        .datasource(prometheus("metrics"))
        .panel(panel("Source").query(base.clone()))
        .panel(panel("Instant").query(base.clone().query_type(QueryType::Instant)))
        .panel(panel("Both").query(base.clone().query_type(QueryType::Both)))
        .panel(panel("Shift").time_shift("1d").query(base.clone()))
        .panel(panel("Interval").query(base.clone().interval("1m")))
        .panel(panel("Minimum").min_interval("1m").query(base.clone()))
        .panel(panel("Different").query(base.clone().datasource(prometheus("other"))))
        .panel(panel("Table").query(base.clone().format(PrometheusFormat::Table)))
        .panel(panel("Copy").query(base));
    let report = d.lint()?;
    assert_eq!(report.findings().len(), 1);
    let finding = &report.findings()[0];
    assert_eq!(finding.rule.id(), "repeated-range-query");
    assert_eq!(finding.panel.as_deref(), Some("Copy"));
    assert!(finding.message.contains("Source"));
    Ok(())
}

#[test]
fn variable_uses_and_policy_exceptions() -> panelist::Result<()> {
    let d = Dashboard::new("Users")
        .variable(ConstantVariable::new("region", "north"))
        .variable(ConstantVariable::new("team", "app"))
        .variable(ConstantVariable::new("cluster", "prod"))
        .panel(Text::new("Text").content("$team"))
        .panel(
            Stat::new("Requests")
                .repeat(Repeat::vertical("region"))
                .query(
                    PrometheusQuery::new("up").datasource(DataSource::new("custom", "$cluster")),
                ),
        )
        .panel(
            Stat::new("Relative")
                .unit(Unit::PercentUnit)
                .thresholds(Thresholds::percentage(Color::Green).step(90., Color::Red)),
        );
    let report = d.lint()?;
    let rules: Vec<_> = report.findings().iter().map(|f| f.rule).collect();
    assert_eq!(rules, [Rule::MissingUnit, Rule::MissingThresholds]);
    Ok(())
}
