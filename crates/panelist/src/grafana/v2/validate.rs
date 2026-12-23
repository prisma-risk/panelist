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

use std::collections::{BTreeMap, HashSet};

use crate::grafana::layout::FlowLayout;
use crate::{
    Annotation, Dashboard, DashboardItem, Panel, Query, ResolvedDashboard, ResolvedItem,
    ResolvedPanel, ValidationError, ValidationErrors, Variable,
    v2::{Condition, Layout, Visibility},
};

pub(in crate::grafana) fn validate(d: &Dashboard) -> Result<(), ValidationErrors> {
    let mut errors = Vec::new();
    if d.uid.is_none() {
        errors.push(ValidationError::MissingResourceName);
    }
    let incompatible = |object: &str, property: &str| ValidationError::IncompatibleProperty {
        object: object.to_owned(),
        property: property.to_owned(),
        format: d.format,
    };
    if d.schema_version.is_some() {
        errors.push(incompatible(&d.title, "schema_version"));
    }
    if d.version != 0 {
        errors.push(incompatible(&d.title, "version"));
    }
    for key in d.extra.keys() {
        errors.push(incompatible(&d.title, key));
    }
    for annotation in &d.annotations {
        if let Annotation::Raw(_) = annotation {
            errors.push(incompatible(annotation.name(), "raw annotation"));
        }
    }
    for variable in &d.variables {
        if let Variable::Query(v) = variable {
            let (source, _) = crate::grafana::variable::variable_query(v, d.datasource.as_ref());
            if v.query.expression().is_none() {
                errors.push(incompatible(
                    variable.name(),
                    "variable query without an expression",
                ));
            }
            if v.query.raw_extra().is_some_and(|extra| !extra.is_empty()) {
                errors.push(incompatible(
                    variable.name(),
                    "raw variable query properties",
                ));
            }
            if missing_plugin(&v.query, source) {
                errors.push(incompatible(
                    variable.name(),
                    "a query without a datasource plugin ID",
                ));
            }
        }
    }
    for item in &d.items {
        let panels: &[Panel] = match item {
            DashboardItem::Panel(p) => std::slice::from_ref(p),
            DashboardItem::Row(row) => {
                if d.layout.is_some() {
                    errors.push(incompatible(
                        &row.title,
                        "an authored row and a custom layout together",
                    ));
                }
                &row.panels
            }
        };
        for p in panels {
            for key in p.extra.keys() {
                errors.push(incompatible(&p.title, key));
            }
            for q in &p.queries {
                let ds = q
                    .options()
                    .datasource
                    .as_ref()
                    .or(p.datasource.as_ref())
                    .or(d.datasource.as_ref());
                if missing_plugin(q, ds) {
                    errors.push(incompatible(
                        &p.title,
                        "a query without a datasource plugin ID",
                    ));
                }
            }
        }
    }
    ValidationErrors::from_vec(errors)
}

fn missing_plugin(query: &Query, source: Option<&crate::DataSource>) -> bool {
    source.map_or(matches!(query, Query::Raw(_)), |ds| {
        ds.kind().trim().is_empty()
    })
}

fn invalid(path: &str, reason: impl Into<String>) -> ValidationErrors {
    ValidationErrors(vec![ValidationError::InvalidLayout {
        path: path.into(),
        reason: reason.into(),
    }])
}

// Remove a key when placing it. A second use cannot overwrite the first, and
// anything left in the index would be invisible in Grafana.
pub(in crate::grafana) fn place(
    resolved: &mut ResolvedDashboard<'_>,
    layout: &Layout,
) -> Result<(), ValidationErrors> {
    let mut panels = BTreeMap::new();
    for item in &mut resolved.items {
        if let ResolvedItem::Panel(p) = item {
            let key = p
                .key()
                .ok_or_else(|| invalid(p.title(), "custom layout requires a panel key"))?;
            if panels.insert(key, p).is_some() {
                return Err(invalid(key, "duplicate panel key"));
            }
        }
    }
    let variables = resolved
        .dashboard
        .variables
        .iter()
        .map(Variable::name)
        .collect();
    let mut placement = Placement { panels, variables };
    placement.visit(layout, "layout", false)?;
    if let Some(key) = placement.panels.keys().next() {
        return Err(invalid(key, "panel is missing from the layout"));
    }
    Ok(())
}

struct Placement<'a, 'p> {
    panels: BTreeMap<&'a str, &'p mut ResolvedPanel<'a>>,
    variables: HashSet<&'a str>,
}

impl Placement<'_, '_> {
    fn controls(
        &self,
        path: &str,
        repeat: Option<&str>,
        visibility: Option<&Visibility>,
        tile: bool,
    ) -> Result<(), ValidationErrors> {
        let declared = |name: &str| {
            if self.variables.contains(name) {
                Ok(())
            } else {
                Err(invalid(path, format!("undeclared variable {name:?}")))
            }
        };
        if let Some(name) = repeat {
            declared(name)?;
        }
        if let Some(rule) = visibility {
            if rule.conditions.is_empty() {
                return Err(invalid(path, "visibility requires a condition"));
            }
            for c in &rule.conditions {
                match c {
                    Condition::Variable { name, .. } => declared(name)?,
                    Condition::HasData(_) if !tile => {
                        return Err(invalid(path, "a data condition requires an auto-grid tile"));
                    }
                    Condition::HasData(_) => {}
                }
            }
        }
        Ok(())
    }

    fn visit(
        &mut self,
        layout: &Layout,
        path: &str,
        repeated: bool,
    ) -> Result<(), ValidationErrors> {
        let missing =
            |key: &str| invalid(path, format!("unknown or already placed panel key {key:?}"));
        match layout {
            Layout::Grid(keys) => {
                let mut flow = FlowLayout::new(0);
                for key in keys {
                    let p = self
                        .panels
                        .remove(key.as_str())
                        .ok_or_else(|| missing(key))?;
                    p.grid_pos = flow.place(p.panel)?;
                    p.layout_repeat = repeated;
                }
            }
            Layout::AutoGrid(grid) => {
                if grid.max_columns == 0 {
                    return Err(invalid(path, "max_columns must be positive"));
                }
                for tile in &grid.tiles {
                    self.controls(
                        &tile.key,
                        tile.repeat.as_deref(),
                        tile.visibility.as_ref(),
                        true,
                    )?;
                    let p = self
                        .panels
                        .remove(tile.key.as_str())
                        .ok_or_else(|| missing(&tile.key))?;
                    if p.panel.grid_pos.is_some() || p.panel.repeat.is_some() {
                        return Err(invalid(
                            &tile.key,
                            "auto-grid tiles cannot have a fixed position or a directional repeat",
                        ));
                    }
                    p.responsive = true;
                    p.layout_repeat = repeated || tile.repeat.is_some();
                }
            }
            Layout::Rows(groups) | Layout::Tabs(groups) => {
                if groups.is_empty() {
                    return Err(invalid(path, "expected at least one group"));
                }
                for (i, group) in groups.iter().enumerate() {
                    let child = format!("{path}[{i}]");
                    if group.title.trim().is_empty() {
                        return Err(invalid(&child, "missing group title"));
                    }
                    if matches!(layout, Layout::Tabs(_)) {
                        if group.collapsed {
                            return Err(invalid(&child, "tabs cannot collapse"));
                        }
                        if matches!(group.layout, Layout::Tabs(_)) {
                            return Err(invalid(&child, "a tab cannot directly contain tabs"));
                        }
                    }
                    self.controls(
                        &child,
                        group.repeat.as_deref(),
                        group.visibility.as_ref(),
                        false,
                    )?;
                    self.visit(&group.layout, &child, repeated || group.repeat.is_some())?;
                }
            }
        }
        Ok(())
    }
}
