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

use super::{
    kind,
    panel::{data_query, query_group},
};
use crate::grafana::{
    annotation::prometheus_parts,
    variable::{custom_options, insert_current},
    vocabulary::color,
};
use crate::{
    Annotation, Dashboard, DataSource, Variable, VariableRefresh, VariableSort, VariableVisibility,
    target::V2Profile,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn refresh(value: VariableRefresh) -> &'static str {
    match value {
        VariableRefresh::Never => "never",
        VariableRefresh::OnDashboardLoad => "onDashboardLoad",
        VariableRefresh::OnTimeRangeChange => "onTimeRangeChanged",
    }
}

fn sort(value: VariableSort) -> &'static str {
    match value {
        VariableSort::Disabled => "disabled",
        VariableSort::AlphabeticalAscending => "alphabeticalAsc",
        VariableSort::AlphabeticalDescending => "alphabeticalDesc",
        VariableSort::NumericalAscending => "numericalAsc",
        VariableSort::NumericalDescending => "numericalDesc",
        VariableSort::AlphabeticalCaseInsensitiveAscending => "alphabeticalCaseInsensitiveAsc",
        VariableSort::AlphabeticalCaseInsensitiveDescending => "alphabeticalCaseInsensitiveDesc",
    }
}

pub(super) fn variable(
    variable: &Variable,
    default: Option<&DataSource>,
    profile: V2Profile,
) -> Value {
    let mut spec = BTreeMap::new();
    let (tag, label, visibility, skip) = match variable {
        Variable::DataSource(v) => {
            spec.insert("pluginId".into(), json!(v.plugin_id));
            spec.insert("refresh".into(), json!(refresh(v.refresh)));
            spec.insert("regex".into(), json!(v.regex));
            spec.insert("multi".into(), json!(false));
            spec.insert("includeAll".into(), json!(false));
            spec.insert("allowCustomValue".into(), json!(false));
            spec.insert("options".into(), json!([]));
            insert_current(&mut spec, v.current.as_ref());
            (
                "DatasourceVariable",
                &v.label,
                v.visibility,
                v.skip_url_sync,
            )
        }
        Variable::Constant(v) => {
            spec.insert("query".into(), json!(v.value));
            spec.insert("current".into(), json!({"text": v.value, "value": v.value}));
            ("ConstantVariable", &v.label, v.visibility, false)
        }
        Variable::Custom(v) => {
            custom_options(v, &mut spec);
            selection(
                &mut spec,
                v.multi,
                v.include_all,
                v.allow_custom_value,
                v.all_value.as_deref(),
            );
            ("CustomVariable", &v.label, v.visibility, v.skip_url_sync)
        }
        Variable::Query(v) => {
            let (source, payload) = crate::grafana::variable::variable_query(v, default);
            spec.insert("definition".into(), json!(payload.query));
            spec.insert(
                "query".into(),
                json!(data_query(source, query_group(&v.query), payload, profile)),
            );
            spec.insert("refresh".into(), json!(refresh(v.refresh)));
            spec.insert("sort".into(), json!(sort(v.sort)));
            spec.insert("regex".into(), json!(v.regex));
            spec.insert("options".into(), json!([]));
            selection(
                &mut spec,
                v.multi,
                v.include_all,
                v.allow_custom_value,
                v.all_value.as_deref(),
            );
            insert_current(&mut spec, v.current.as_ref());
            ("QueryVariable", &v.label, v.visibility, v.skip_url_sync)
        }
    };
    spec.insert("name".into(), json!(variable.name()));
    if let Some(label) = label {
        spec.insert("label".into(), json!(label));
    }
    spec.insert(
        "hide".into(),
        json!(match visibility {
            VariableVisibility::Visible => "dontHide",
            VariableVisibility::ValueOnly => "hideLabel",
            VariableVisibility::Hidden => "hideVariable",
        }),
    );
    spec.insert("skipUrlSync".into(), json!(skip));
    spec.entry("current".into())
        .or_insert_with(|| json!({"text": "", "value": ""}));
    kind(tag, Value::Object(spec.into_iter().collect()))
}

fn selection(
    spec: &mut BTreeMap<String, Value>,
    multi: bool,
    all: bool,
    custom: bool,
    all_value: Option<&str>,
) {
    spec.insert("multi".into(), json!(multi));
    spec.insert("includeAll".into(), json!(all));
    spec.insert("allowCustomValue".into(), json!(custom));
    if let Some(value) = all_value {
        spec.insert("allValue".into(), json!(value));
    }
}

pub(super) fn annotations(d: &Dashboard, profile: V2Profile) -> Vec<Value> {
    let mut output = Vec::new();
    if let Some(built_in) = &d.built_in_annotation {
        output.push(kind("AnnotationQuery", json!({
            "name": "Annotations & Alerts", "builtIn": true,
            "enable": built_in.enable, "hide": built_in.hide,
            "iconColor": built_in.icon_color.as_ref().map_or("rgba(0, 211, 255, 1)", color),
            "query": data_query(Some(&DataSource::new("grafana", "-- Grafana --")), "grafana", json!({}), profile),
            "legacyOptions": {"type": "dashboard"}
        })));
    }
    for annotation in &d.annotations {
        // Raw Classic annotation fields are rejected by format validation.
        if let Annotation::Prometheus(a) = annotation {
            let (query, legacy) = prometheus_parts(a);
            let common = &a.common;
            let source = common.datasource.as_ref().or(d.datasource.as_ref());
            let mut spec = json!({
                "name": common.name, "hide": common.hide, "enable": common.enable, "iconColor": color(&common.icon_color),
                "query": data_query(source, "prometheus", query, profile),
            });
            if !legacy.is_empty() {
                spec["legacyOptions"] = Value::Object(legacy);
            }
            output.push(kind("AnnotationQuery", spec));
        }
    }
    output
}
