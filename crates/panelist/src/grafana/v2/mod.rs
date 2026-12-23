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

//! Native V2 resources. Plugin payloads come from the same semantic inputs
//! as Classic. Resource envelopes and layout references belong only here.
mod controls;
mod layout;
mod panel;
mod validate;

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};

use crate::{DashboardCursorSync, ResolvedDashboard, target::V2Profile};

pub(super) use validate::{place, validate};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Resource<'a> {
    api_version: &'static str,
    kind: &'static str,
    metadata: Metadata<'a>,
    spec: Spec<'a>,
}

#[derive(Serialize)]
struct Metadata<'a> {
    name: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Spec<'a> {
    title: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<&'a str>,
    tags: &'a [String],
    editable: bool,
    preload: bool,
    cursor_sync: &'static str,
    time_settings: TimeSettings<'a>,
    links: Vec<Value>,
    variables: Vec<Value>,
    annotations: Vec<Value>,
    elements: BTreeMap<String, panel::Element<'a>>,
    layout: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TimeSettings<'a> {
    timezone: &'a str,
    from: &'a str,
    to: &'a str,
    auto_refresh: &'a str,
    auto_refresh_intervals: [&'static str; 10],
    hide_timepicker: bool,
    fiscal_year_start_month: u8,
}

fn name(id: u32) -> String {
    format!("panel-{id}")
}

fn kind(kind: &str, spec: Value) -> Value {
    Value::Object(
        [("kind".to_owned(), kind.into()), ("spec".to_owned(), spec)]
            .into_iter()
            .collect(),
    )
}

fn sorted(mut value: Value) -> Value {
    value.sort_all_objects();
    value
}

pub(super) fn lower<'a>(resolved: &ResolvedDashboard<'a>, profile: V2Profile) -> Resource<'a> {
    let d = resolved.dashboard;
    Resource {
        api_version: profile.api_version,
        kind: "Dashboard",
        // Backend selection requires a name before any output can be built.
        metadata: Metadata {
            name: resolved.uid().unwrap_or_default(),
        },
        spec: Spec {
            title: &d.title,
            description: d.description.as_deref(),
            tags: &d.tags,
            editable: d.editable,
            preload: false,
            cursor_sync: match d.cursor_sync {
                DashboardCursorSync::Off => "Off",
                DashboardCursorSync::Crosshair => "Crosshair",
                DashboardCursorSync::Tooltip => "Tooltip",
            },
            time_settings: TimeSettings {
                timezone: &d.timezone,
                from: &d.time.from,
                to: &d.time.to,
                auto_refresh: d.refresh.as_deref().unwrap_or_default(),
                auto_refresh_intervals: [
                    "5s", "10s", "30s", "1m", "5m", "15m", "30m", "1h", "2h", "1d",
                ],
                hide_timepicker: false,
                fiscal_year_start_month: 0,
            },
            links: d
                .links
                .iter()
                .map(|link| {
                    sorted(json!({
                        "type": "link", "title": link.title, "url": link.url, "icon": "external link",
                        "tooltip": link.tooltip.as_deref().unwrap_or_default(), "tags": link.tags,
                        "asDropdown": false, "targetBlank": link.target_blank,
                        "includeVars": link.include_vars, "keepTime": link.keep_time,
                    }))
                })
                .collect(),
            variables: d
                .variables
                .iter()
                .map(|v| sorted(controls::variable(v, d.datasource.as_ref(), profile)))
                .collect(),
            annotations: controls::annotations(d, profile)
                .into_iter()
                .map(sorted)
                .collect(),
            elements: resolved
                .panels()
                .map(|p| (name(p.id()), panel::element(p, profile)))
                .collect(),
            layout: sorted(layout::lower(resolved)),
        },
    }
}
