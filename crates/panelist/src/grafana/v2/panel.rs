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

//! Serialize panel and query envelopes directly. Only plugin-defined properties
//! and transformations need dynamically shaped maps.
use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};

use crate::grafana::{
    field::normalize_field_config,
    link::GrafanaDataLink,
    panel::panel_options,
    query::query_spec,
    transform::transformation_spec,
    vocabulary::plugin_id,
    wire::{GrafanaFieldConfig, QuerySpec, sort_map},
};
use crate::{DataSource, Query, ResolvedPanel, target::V2Profile};

#[derive(Serialize)]
pub(super) struct Element<'a> {
    kind: &'static str,
    spec: PanelSpec<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PanelSpec<'a> {
    id: u32,
    title: &'a str,
    description: &'a str,
    links: Vec<GrafanaDataLink>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transparent: Option<bool>,
    data: Kind<QueryGroup<'a>>,
    viz_config: Plugin<'a, VizConfig>,
}

#[derive(Serialize)]
struct Kind<S> {
    kind: &'static str,
    spec: S,
}

#[derive(Serialize)]
pub(super) struct Plugin<'a, S> {
    kind: &'static str,
    group: &'a str,
    version: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    datasource: Option<Source<'a>>,
    spec: S,
}

#[derive(Serialize)]
struct Source<'a> {
    name: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VizConfig {
    options: BTreeMap<String, Value>,
    field_config: GrafanaFieldConfig,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QueryGroup<'a> {
    queries: Vec<Kind<PanelQuery<'a>>>,
    transformations: Vec<Value>,
    query_options: QueryOptions<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PanelQuery<'a> {
    ref_id: String,
    hidden: bool,
    query: Plugin<'a, QuerySpec>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QueryOptions<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    interval: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_data_points: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    time_from: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    time_shift: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hide_time_override: Option<bool>,
}

pub(super) fn query_group(query: &Query) -> &'static str {
    match query {
        Query::Prometheus(_) => "prometheus",
        Query::Loki(_) => "loki",
        Query::Dashboard(_) => "datasource",
        // Format validation requires a datasource for a raw query.
        Query::Raw(_) => "",
    }
}

pub(super) fn data_query<'a, S>(
    datasource: Option<&'a DataSource>,
    default_group: &'static str,
    spec: S,
    profile: V2Profile,
) -> Plugin<'a, S> {
    Plugin {
        kind: "DataQuery",
        group: datasource.map_or(default_group, DataSource::kind),
        version: profile.query_version,
        datasource: datasource.map(|ds| Source { name: ds.uid() }),
        spec,
    }
}

fn data<'a>(resolved: &ResolvedPanel<'a>, profile: V2Profile) -> QueryGroup<'a> {
    let queries = resolved
        .queries()
        .iter()
        .map(|q| {
            let mut payload = query_spec(q, None);
            sort_map(&mut payload.extra);
            Kind {
                kind: "PanelQuery",
                spec: PanelQuery {
                    ref_id: q.ref_id().to_owned(),
                    hidden: q.hidden(),
                    query: data_query(q.datasource(), query_group(q.query()), payload, profile),
                },
            }
        })
        .collect();
    let transformations = resolved
        .transformations()
        .iter()
        .map(|t| {
            let (group, spec) = transformation_spec(t);
            super::sorted(json!({"kind": "Transformation", "group": group, "spec": spec}))
        })
        .collect();
    let options = &resolved.panel.query_options;
    QueryGroup {
        queries,
        transformations,
        query_options: QueryOptions {
            interval: options.min_interval.as_deref(),
            max_data_points: options.max_data_points,
            time_from: options.time_from.as_deref(),
            time_shift: options.time_shift.as_deref(),
            hide_time_override: options.hide_time_override.then_some(true),
        },
    }
}

pub(super) fn element<'a>(resolved: &ResolvedPanel<'a>, profile: V2Profile) -> Element<'a> {
    let panel = resolved.panel;
    let mut field_config = normalize_field_config(
        &panel.field_config,
        resolved.field_config().overrides(),
        &panel.kind,
        &panel.kind_options,
    );
    field_config.sort_objects();
    let mut options = panel_options(panel);
    sort_map(&mut options);
    Element {
        kind: "Panel",
        spec: PanelSpec {
            id: resolved.id(),
            title: resolved.title(),
            description: resolved.description().unwrap_or_default(),
            links: panel.links.iter().map(GrafanaDataLink::from).collect(),
            transparent: panel.transparent.then_some(true),
            data: Kind {
                kind: "QueryGroup",
                spec: data(resolved, profile),
            },
            viz_config: Plugin {
                kind: "VizConfig",
                group: plugin_id(resolved.kind()),
                // Grafana represents an unpinned panel plugin with the empty version.
                version: "",
                datasource: None,
                spec: VizConfig {
                    options,
                    field_config,
                },
            },
        },
    }
}
