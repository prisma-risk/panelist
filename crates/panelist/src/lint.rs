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

//! Opt-in dashboard policy checks. These never change validation or rendering.
//! Review [`Report::findings`], or use [`Report::strict`] for a CI gate.

use std::{
    collections::{HashMap, HashSet},
    fmt,
};

use crate::{
    Annotation, Dashboard, DataSource, OverrideProperty, PanelKind, PrometheusFormat, Query,
    QueryType, ResolvedItem, ResolvedPanel, ResolvedQuery, ThresholdMode, Unit, ValidationErrors,
    Variable, grafana::variable_references,
};

/// An advisory rule, identified independently of its message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Rule {
    /// No detected typed use of a variable.
    UnusedVariable,
    /// Two panels request the same range data.
    RepeatedRangeQuery,
    /// A known query family and datasource disagree.
    DatasourceMismatch,
    /// A fractional unit has an absolute threshold above one.
    UnitScale,
    /// A numeric panel declares no unit.
    MissingUnit,
    /// A stat or gauge relies on Grafana's threshold defaults.
    MissingThresholds,
}

impl Rule {
    /// Stable identifier for CI output or allowlists.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::UnusedVariable => "unused-variable",
            Self::RepeatedRangeQuery => "repeated-range-query",
            Self::DatasourceMismatch => "datasource-mismatch",
            Self::UnitScale => "unit-scale",
            Self::MissingUnit => "missing-unit",
            Self::MissingThresholds => "missing-thresholds",
        }
    }
}

/// One advisory, with location fields populated wherever available.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Finding {
    /// Rule identifier.
    pub rule: Rule,
    /// Dashboard title.
    pub dashboard: String,
    /// Dashboard UID.
    pub uid: Option<String>,
    /// Owning row title.
    pub row: Option<String>,
    /// Panel title.
    pub panel: Option<String>,
    /// Stable author-assigned key.
    pub panel_key: Option<String>,
    /// Resolved panel ID.
    pub panel_id: Option<u32>,
    /// Resolved query reference.
    pub ref_id: Option<String>,
    /// Explanation and suggested action.
    pub message: String,
}

/// Findings in authored order. Use [`Self::ignore`] for rules outside your policy.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report(Vec<Finding>);

impl Report {
    /// All remaining advisories.
    #[must_use]
    pub fn findings(&self) -> &[Finding] {
        &self.0
    }

    /// Remove one rule before reporting or enforcing findings.
    #[must_use]
    pub fn ignore(mut self, rule: Rule) -> Self {
        self.0.retain(|finding| finding.rule != rule);
        self
    }

    /// Fail if any advisories remain, returning all of them together.
    pub fn strict(self) -> Result<(), Self> {
        if self.0.is_empty() { Ok(()) } else { Err(self) }
    }
}

impl std::error::Error for Report {}
impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for item in &self.0 {
            write!(
                f,
                "[{}] {}",
                item.rule.id(),
                item.uid.as_ref().unwrap_or(&item.dashboard)
            )?;
            for name in [&item.row, &item.panel, &item.panel_key, &item.ref_id]
                .into_iter()
                .flatten()
            {
                write!(f, " / {name}")?;
            }
            writeln!(f, " — {}", item.message)?;
        }
        Ok(())
    }
}

impl Dashboard {
    /// Run opt-in policy checks against the resolved dashboard, including collapsed rows.
    /// Invalid dashboards return the normal validation errors first. Unused variable
    /// detection covers typed fields and text, and can miss plugin-specific values.
    pub fn lint(&self) -> Result<Report, ValidationErrors> {
        let resolved = self.resolve()?;
        let mut report = Report::default();
        let mut used = HashSet::new();
        let mut seen = HashMap::new();
        let mut emit = |rule,
                        panel: Option<&ResolvedPanel<'_>>,
                        query: Option<&ResolvedQuery<'_>>,
                        message: String| {
            report.0.push(Finding {
                rule,
                message,
                dashboard: self.title.clone(),
                uid: self.uid.clone(),
                row: panel.and_then(|p| p.row()).map(|r| r.title().to_owned()),
                panel: panel.map(|p| p.title().to_owned()),
                panel_id: panel.map(|p| p.id()),
                panel_key: panel.and_then(|p| p.key()).map(str::to_owned),
                ref_id: query.map(|q| q.ref_id().to_owned()),
            });
        };
        collect_dashboard_uses(self, &mut used);
        let mut repeated_rows = HashSet::new();
        for item in resolved.items() {
            if let ResolvedItem::Row(row) = item
                && let Some(name) = &row.row.repeat
            {
                repeated_rows.insert(row.id());
                used.insert(name.as_str());
            }
        }
        for panel in resolved.panels() {
            let p = panel.panel;
            collect_panel_uses(p, &mut used);
            let f = &p.field_config;
            let single = matches!(
                p.kind,
                PanelKind::Stat | PanelKind::Gauge | PanelKind::BarGauge
            );
            let properties = || panel.overrides.iter().flat_map(|o| &o.properties);
            if (single || matches!(p.kind, PanelKind::Timeseries))
                && f.unit.is_none()
                && !properties().any(|v| matches!(v, OverrideProperty::Unit(_)))
            {
                emit(
                    Rule::MissingUnit,
                    Some(panel),
                    None,
                    "Choose a unit or set Unit::None explicitly.".into(),
                );
            }
            if single
                && f.thresholds.is_none()
                && !properties().any(|v| matches!(v, OverrideProperty::Thresholds(_)))
            {
                emit(
                    Rule::MissingThresholds,
                    Some(panel),
                    None,
                    "Check that Grafana's default thresholds are intentional.".into(),
                );
            }
            if f.unit == Some(Unit::PercentUnit)
                && f.thresholds.as_ref().is_some_and(|t| {
                    t.mode == ThresholdMode::Absolute && t.steps.iter().any(|s| s.value > 1.0)
                })
            {
                emit(
                    Rule::UnitScale,
                    Some(panel),
                    None,
                    "Check fractional percent thresholds above 1.0 or use Unit::Percent for 0–100."
                        .into(),
                );
            }
            for query in panel.queries() {
                let Some(ds) = query.datasource() else {
                    continue;
                };
                let expected = match query.query() {
                    Query::Prometheus(_) => "prometheus",
                    Query::Loki(_) => "loki",
                    _ => continue,
                };
                if matches!(ds.kind(), "prometheus" | "loki") && ds.kind() != expected {
                    emit(
                        Rule::DatasourceMismatch,
                        Some(panel),
                        Some(query),
                        format!(
                            "Check {expected} query against {} datasource {:?}",
                            ds.kind(),
                            ds.uid()
                        ),
                    );
                    continue;
                }
                if query.hidden()
                    || !matches!(query.query_type(), None | Some(QueryType::Range))
                    || p.repeat.is_some()
                    || panel.layout_repeat
                    || panel.fixed_grid_pos().is_none()
                    || panel.row().is_some_and(|r| repeated_rows.contains(&r.id()))
                    || ds.kind() != expected
                    || ds.uid().trim().is_empty()
                {
                    continue;
                }
                let options = &p.query_options;
                let key = RangeKey {
                    family: expected,
                    uid: ds.uid(),
                    expr: query.expression().unwrap_or_default(),
                    format: query.format(),
                    legend: query.legend_format(),
                    explicit: query.query_type().is_some(),
                    step: query.query().options().interval.as_deref(),
                    minimum: panel.min_interval(),
                    from: options.time_from.as_deref(),
                    shift: options.time_shift.as_deref(),
                    points: options.max_data_points,
                    width: panel.grid_pos().width,
                };
                let first = seen
                    .entry(key)
                    .or_insert((panel.id(), panel.title(), query.ref_id()));
                if first.0 != panel.id() {
                    emit(
                        Rule::RepeatedRangeQuery,
                        Some(panel),
                        Some(query),
                        format!(
                            "Same range request as panel {} {:?}, query {}. Consider sharing its results.",
                            first.0, first.1, first.2
                        ),
                    );
                }
            }
        }
        for variable in &self.variables {
            if !used.contains(variable.name()) {
                emit(
                    Rule::UnusedVariable,
                    None,
                    None,
                    format!(
                        "Check variable {:?} for external or plugin-only uses.",
                        variable.name()
                    ),
                );
            }
        }
        Ok(report)
    }
}

#[derive(Hash, PartialEq, Eq)]
struct RangeKey<'a> {
    family: &'a str,
    uid: &'a str,
    expr: &'a str,
    format: Option<PrometheusFormat>,
    legend: Option<&'a str>,
    explicit: bool,
    step: Option<&'a str>,
    minimum: Option<&'a str>,
    from: Option<&'a str>,
    shift: Option<&'a str>,
    points: Option<u32>,
    width: u16,
}

fn scan<'a>(used: &mut HashSet<&'a str>, text: Option<&'a str>) {
    if let Some(text) = text {
        used.extend(variable_references(text));
    }
}

fn collect_query_uses<'a>(q: &'a Query, used: &mut HashSet<&'a str>) {
    let o = q.options();
    scan(used, q.expression());
    scan(used, o.legend_format.as_deref());
    scan(used, o.interval.as_deref());
    scan(used, o.datasource.as_ref().map(DataSource::uid));
    collect_links(&o.field_properties, used);
}

fn collect_links<'a>(properties: &'a [OverrideProperty], used: &mut HashSet<&'a str>) {
    for property in properties {
        if let OverrideProperty::Links(links) = property {
            for link in links {
                scan(used, Some(&link.url));
            }
        }
    }
}

fn collect_dashboard_uses<'a>(d: &'a Dashboard, used: &mut HashSet<&'a str>) {
    scan(used, d.datasource.as_ref().map(DataSource::uid));
    for link in &d.links {
        scan(used, Some(&link.url));
    }
    for variable in &d.variables {
        if let Variable::Query(v) = variable {
            collect_query_uses(&v.query, used);
            scan(used, v.datasource.as_ref().map(DataSource::uid));
            scan(used, Some(&v.regex));
        }
    }
    for a in &d.annotations {
        let common = match a {
            Annotation::Prometheus(a) => {
                scan(used, Some(&a.expr));
                &a.common
            }
            Annotation::Raw(a) => &a.common,
        };
        scan(used, common.datasource.as_ref().map(DataSource::uid));
    }
}

fn collect_panel_uses<'a>(p: &'a crate::Panel, used: &mut HashSet<&'a str>) {
    if let Some(repeat) = &p.repeat {
        used.insert(repeat.variable());
    }
    scan(used, Some(&p.title));
    scan(used, p.description.as_deref());
    scan(used, p.datasource.as_ref().map(DataSource::uid));
    scan(used, p.text.as_ref().map(|(_, text)| text.as_str()));
    let o = &p.query_options;
    for prop in [
        &o.min_interval,
        &o.time_from,
        &o.time_shift,
        &p.field_config.display_name,
    ] {
        scan(used, prop.as_deref());
    }
    for link in p.links.iter().chain(&p.field_config.links) {
        scan(used, Some(&link.url));
    }
    for q in &p.queries {
        collect_query_uses(q, used);
    }
    for field in &p.field_config.overrides {
        collect_links(&field.properties, used);
    }
}
