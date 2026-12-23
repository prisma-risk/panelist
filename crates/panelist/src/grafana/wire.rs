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

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use crate::{DashboardLink, DataSource, GridPos};

use super::link::GrafanaDataLink;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NormalizedDashboard {
    pub(crate) id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) uid: Option<String>,
    pub(crate) title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) description: Option<String>,
    pub(crate) tags: Vec<String>,
    pub(crate) timezone: String,
    pub(crate) editable: bool,
    pub(crate) graph_tooltip: u8,
    pub(crate) panels: Vec<GrafanaPanel>,
    pub(crate) time: GrafanaTimeRange,
    pub(crate) timepicker: BTreeMap<String, Value>,
    pub(crate) templating: GrafanaTemplating,
    pub(crate) annotations: GrafanaAnnotations,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) refresh: Option<String>,
    pub(crate) schema_version: u32,
    pub(crate) version: u32,
    pub(crate) links: Vec<GrafanaLink>,
    #[serde(flatten)]
    pub(crate) extra: BTreeMap<String, Value>,
}

#[derive(Debug, Serialize)]
pub(crate) struct GrafanaTimeRange {
    pub(crate) from: String,
    pub(crate) to: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct GrafanaTemplating {
    pub(crate) list: Vec<BTreeMap<String, Value>>,
}

#[derive(Debug, Serialize)]
pub(crate) struct GrafanaAnnotations {
    pub(crate) list: Vec<Value>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GrafanaLink {
    #[serde(rename = "type")]
    pub(crate) kind: &'static str,
    pub(crate) title: String,
    pub(crate) url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tooltip: Option<String>,
    pub(crate) target_blank: bool,
    pub(crate) include_vars: bool,
    pub(crate) keep_time: bool,
    pub(crate) tags: Vec<String>,
}

impl From<&DashboardLink> for GrafanaLink {
    fn from(link: &DashboardLink) -> Self {
        Self {
            kind: "link",
            title: link.title.clone(),
            url: link.url.clone(),
            tooltip: link.tooltip.clone(),
            target_blank: link.target_blank,
            include_vars: link.include_vars,
            keep_time: link.keep_time,
            tags: link.tags.clone(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GrafanaPanel {
    pub(crate) id: u32,
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) description: Option<String>,
    pub(crate) grid_pos: GrafanaGridPos,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) datasource: Option<DataSource>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) targets: Vec<GrafanaTarget>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) transformations: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) field_config: Option<GrafanaFieldConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) options: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) transparent: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) links: Vec<GrafanaDataLink>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) interval: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) max_data_points: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) time_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) time_shift: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) hide_time_override: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) repeat: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) repeat_direction: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) max_per_row: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) collapsed: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) panels: Vec<GrafanaPanel>,
    #[serde(flatten)]
    pub(crate) extra: BTreeMap<String, Value>,
}

const fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Copy, Serialize)]
pub(crate) struct GrafanaGridPos {
    pub(crate) x: u16,
    pub(crate) y: u16,
    pub(crate) w: u16,
    pub(crate) h: u16,
}

impl From<GridPos> for GrafanaGridPos {
    fn from(value: GridPos) -> Self {
        Self {
            x: value.x,
            y: value.y,
            w: value.width,
            h: value.height,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GrafanaTarget {
    pub(crate) ref_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) datasource: Option<DataSource>,
    #[serde(flatten)]
    pub(crate) spec: QuerySpec,
}

/// Plugin fields shared by both models. Only Classic places visibility inline.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct QuerySpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) expr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) format: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) editor_mode: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) legend_format: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) instant: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) range: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) hide: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) interval: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) query_type: Option<&'static str>,
    #[serde(flatten)]
    pub(crate) extra: BTreeMap<String, Value>,
}

#[derive(Debug, Serialize)]
pub(crate) struct GrafanaFieldConfig {
    pub(crate) defaults: BTreeMap<String, Value>,
    pub(crate) overrides: Vec<GrafanaFieldOverride>,
}

#[derive(Debug, Serialize)]
pub(crate) struct GrafanaFieldOverride {
    pub(crate) matcher: GrafanaMatcher,
    pub(crate) properties: Vec<GrafanaOverrideProperty>,
}

#[derive(Debug, Serialize)]
pub(crate) struct GrafanaMatcher {
    pub(crate) id: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) options: Option<Value>,
}

#[derive(Debug, Serialize)]
pub(crate) struct GrafanaOverrideProperty {
    pub(crate) id: String,
    pub(crate) value: Value,
}

// Cargo can unify serde_json/preserve_order into downstream builds. Struct
// order and BTreeMap keys are already stable. Sort only the dynamic values,
// including objects inside arrays, without changing Grafana's array order.
impl NormalizedDashboard {
    pub(super) fn sort_objects(&mut self) {
        sort_map(&mut self.extra);
        sort_map(&mut self.timepicker);
        self.templating.list.iter_mut().for_each(sort_map);
        self.annotations
            .list
            .iter_mut()
            .for_each(Value::sort_all_objects);
        self.panels.iter_mut().for_each(GrafanaPanel::sort_objects);
    }
}

pub(super) fn sort_map(map: &mut BTreeMap<String, Value>) {
    map.values_mut().for_each(Value::sort_all_objects);
}

impl GrafanaPanel {
    fn sort_objects(&mut self) {
        sort_map(&mut self.extra);
        if let Some(options) = &mut self.options {
            sort_map(options);
        }
        for target in &mut self.targets {
            sort_map(&mut target.spec.extra);
        }
        if let Some(config) = &mut self.field_config {
            config.sort_objects();
        }
        self.transformations
            .iter_mut()
            .for_each(Value::sort_all_objects);
        self.panels.iter_mut().for_each(Self::sort_objects);
    }
}

impl GrafanaFieldConfig {
    pub(super) fn sort_objects(&mut self) {
        sort_map(&mut self.defaults);
        for item in &mut self.overrides {
            if let Some(options) = &mut item.matcher.options {
                options.sort_all_objects();
            }
            for property in &mut item.properties {
                property.value.sort_all_objects();
            }
        }
    }
}
