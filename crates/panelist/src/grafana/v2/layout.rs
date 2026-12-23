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

use serde_json::{Value, json};
use std::collections::BTreeMap;

use super::{kind, name};
use crate::{
    Repeat, ResolvedDashboard, ResolvedItem, ResolvedPanel,
    v2::{Condition, Layout, Operator, Visibility},
};

fn reference(id: u32) -> Value {
    json!({"kind": "ElementReference", "name": name(id)})
}

fn repeat(variable: &str) -> Value {
    json!({"mode": "variable", "value": variable})
}

fn fixed_item(p: &ResolvedPanel<'_>) -> Value {
    let pos = p.grid_pos();
    let mut spec = json!({
        "element": reference(p.id()), "x": pos.x, "y": pos.y, "width": pos.width, "height": pos.height
    });
    if let Some(r) = &p.panel.repeat {
        let mut options = repeat(r.variable());
        match r {
            Repeat::Horizontal(h) => {
                options["direction"] = json!("h");
                if let Some(max) = h.max_per_row {
                    options["maxPerRow"] = json!(max);
                }
            }
            Repeat::Vertical(_) => options["direction"] = json!("v"),
        }
        spec["repeat"] = options;
    }
    kind("GridLayoutItem", spec)
}

// Move each subtree directly into its parent. Re-encoding every child at
// each nesting level would make a deep tree increasingly expensive.
fn children(tag: &str, field: &str, items: Vec<Value>) -> Value {
    let mut spec = json!({});
    spec[field] = Value::Array(items);
    kind(tag, spec)
}

fn grid(items: Vec<Value>) -> Value {
    children("GridLayout", "items", items)
}

pub(super) fn lower(resolved: &ResolvedDashboard<'_>) -> Value {
    if let Some(layout) = resolved.v2_layout() {
        let index = resolved
            .panels()
            .filter_map(|p| p.key().map(|k| (k, p)))
            .collect();
        return custom(layout, &index);
    }
    if resolved.rows().next().is_none() {
        return grid(resolved.panels().map(fixed_item).collect());
    }

    // Grafana represents runs of ungrouped panels among rows as headerless rows.
    let mut rows = Vec::new();
    let mut loose = Vec::new();
    for item in resolved.items() {
        match item {
            ResolvedItem::Panel(p) => loose.push(fixed_item(p)),
            ResolvedItem::Row(row) => {
                flush(&mut rows, &mut loose);
                let mut spec = json!({
                    "title": row.title(), "collapse": row.collapsed(),
                    "layout": grid(row.panels().iter().map(fixed_item).collect()),
                });
                if let Some(variable) = &row.row.repeat {
                    spec["repeat"] = repeat(variable);
                }
                rows.push(kind("RowsLayoutRow", spec));
            }
        }
    }
    flush(&mut rows, &mut loose);
    children("RowsLayout", "rows", rows)
}

fn flush(rows: &mut Vec<Value>, items: &mut Vec<Value>) {
    if !items.is_empty() {
        rows.push(kind(
            "RowsLayoutRow",
            json!({
                "title": "", "hideHeader": true, "collapse": false, "layout": grid(std::mem::take(items))
            }),
        ));
    }
}

// Placement validation guarantees the key-to-panel mapping is total and unique.
fn custom(layout: &Layout, index: &BTreeMap<&str, &ResolvedPanel<'_>>) -> Value {
    match layout {
        Layout::Grid(keys) => grid(
            keys.iter()
                .map(|key| fixed_item(index[key.as_str()]))
                .collect(),
        ),
        Layout::AutoGrid(grid) => {
            let items = grid
                .tiles
                .iter()
                .map(|tile| {
                    let mut spec = json!({"element": reference(index[tile.key.as_str()].id())});
                    controls(&mut spec, tile.repeat.as_deref(), tile.visibility.as_ref());
                    kind("AutoGridLayoutItem", spec)
                })
                .collect::<Vec<_>>();
            kind(
                "AutoGridLayout",
                json!({
                    "items": items, "maxColumnCount": grid.max_columns, "columnWidthMode": "standard",
                    "rowHeightMode": "standard", "fillScreen": grid.fill_screen
                }),
            )
        }
        Layout::Rows(groups) | Layout::Tabs(groups) => {
            let rows = matches!(layout, Layout::Rows(_));
            let items = groups
                .iter()
                .map(|group| {
                    let mut spec = json!({"title": group.title});
                    spec["layout"] = custom(&group.layout, index);
                    controls(
                        &mut spec,
                        group.repeat.as_deref(),
                        group.visibility.as_ref(),
                    );
                    if rows {
                        spec["collapse"] = json!(group.collapsed);
                        kind("RowsLayoutRow", spec)
                    } else {
                        kind("TabsLayoutTab", spec)
                    }
                })
                .collect::<Vec<_>>();
            if rows {
                children("RowsLayout", "rows", items)
            } else {
                children("TabsLayout", "tabs", items)
            }
        }
    }
}

fn controls(spec: &mut Value, variable: Option<&str>, visibility: Option<&Visibility>) {
    if let Some(variable) = variable {
        spec["repeat"] = repeat(variable);
    }
    if let Some(rule) = visibility {
        spec["conditionalRendering"] = kind(
            "ConditionalRenderingGroup",
            json!({
                "visibility": if rule.show { "show" } else { "hide" },
                "condition": if rule.any { "or" } else { "and" },
                "items": rule.conditions.iter().map(condition).collect::<Vec<_>>(),
            }),
        );
    }
}

fn condition(c: &Condition) -> Value {
    match c {
        Condition::HasData(value) => kind("ConditionalRenderingData", json!({"value": value})),
        Condition::Variable {
            name,
            operator,
            value,
        } => {
            let operator = match operator {
                Operator::Equals => "equals",
                Operator::NotEquals => "notEquals",
                Operator::Matches => "matches",
                Operator::NotMatches => "notMatches",
            };
            kind(
                "ConditionalRenderingVariable",
                json!({"variable": name, "operator": operator, "value": value}),
            )
        }
    }
}
