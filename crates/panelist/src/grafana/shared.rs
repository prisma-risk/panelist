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

//! Resolve only explicit Dashboard datasource references, after IDs are assigned.
use crate::{Query, ResolvedDashboard, ResolvedItem, ValidationError, ValidationErrors};
use std::collections::{HashMap, HashSet};

pub(super) fn resolve(dashboard: &mut ResolvedDashboard<'_>) -> Result<(), ValidationErrors> {
    if !dashboard.panels().any(|p| {
        p.queries()
            .iter()
            .any(|q| matches!(q.query(), Query::Dashboard(_)))
    }) {
        return Ok(());
    }

    let repeating_rows: HashSet<_> = dashboard
        .items()
        .iter()
        .filter_map(|item| match item {
            ResolvedItem::Row(row) if row.row.repeat.is_some() => Some(row.id()),
            _ => None,
        })
        .collect();
    let mut sources = HashMap::new();
    let mut repeated = HashSet::new();
    for panel in dashboard.panels() {
        if panel.layout_repeat
            || panel.panel.repeat.is_some()
            || panel
                .row()
                .is_some_and(|r| repeating_rows.contains(&r.id()))
        {
            repeated.insert(panel.id());
        }
        if let Some(key) = panel.key() {
            let item = (panel.id(), panel.queries().is_empty());
            sources
                .entry(key)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(item));
        }
    }

    let mut edges = HashMap::new();
    let mut errors = Vec::new();
    for item in &mut dashboard.items {
        let panels = match item {
            ResolvedItem::Panel(p) => std::slice::from_mut(p),
            ResolvedItem::Row(r) => r.panels.as_mut_slice(),
        };
        for panel in panels {
            let count = panel.queries.len();
            for q in &mut panel.queries {
                let Query::Dashboard(shared) = q.query else {
                    continue;
                };
                let invalid = |reason| ValidationError::InvalidDashboardQuery {
                    panel: panel.panel.title.clone(),
                    key: shared.key.clone(),
                    reason,
                };
                if count != 1 {
                    errors.push(invalid("the consumer must have exactly one target"));
                    break;
                }
                if panel.panel.datasource.is_some() {
                    errors.push(invalid(
                        "omit the consumer datasource, which is selected automatically",
                    ));
                    continue;
                }
                let source = match sources.get(shared.key.as_str()) {
                    _ if shared.key.trim().is_empty() => Err("empty source key"),
                    None => Err("missing source key"),
                    Some(None) => Err("ambiguous source key"),
                    Some(Some((0, _))) => Err("Grafana requires a nonzero source panel ID"),
                    Some(Some((_, true))) => Err("source panel has no queries"),
                    Some(Some((id, _)))
                        if repeated.contains(id) || repeated.contains(&panel.id) =>
                    {
                        Err("repeated panel or row")
                    }
                    Some(Some((id, _))) => Ok(*id),
                };
                match source {
                    Ok(id) => {
                        q.source_panel_id = Some(id);
                        panel.datasource = q.datasource;
                        edges.insert(panel.id, id);
                    }
                    Err(reason) => errors.push(invalid(reason)),
                }
            }
        }
    }

    // One outgoing edge per consumer. Walk chains iteratively in authored order.
    let mut finished = HashSet::new();
    for panel in dashboard.panels() {
        let mut current = panel.id();
        if finished.contains(&current) || !edges.contains_key(&current) {
            continue;
        }
        let mut chain = HashSet::new();
        while let Some(&next) = edges.get(&current) {
            if finished.contains(&current) {
                break;
            }
            if !chain.insert(current) {
                if let Some(cycle) = dashboard.panels().find(|p| p.id() == current)
                    && let Query::Dashboard(shared) = cycle.queries()[0].query()
                {
                    errors.push(ValidationError::InvalidDashboardQuery {
                        panel: cycle.title().to_owned(),
                        key: shared.key.clone(),
                        reason: "cyclic source reference",
                    });
                }
                break;
            }
            current = next;
        }
        finished.extend(chain);
    }
    ValidationErrors::from_vec(errors)
}
