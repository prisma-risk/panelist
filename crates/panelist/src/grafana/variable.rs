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

use serde_json::{Value, json};

use crate::{DataSource, Variable, VariableVisibility};

pub(crate) fn normalize_variable(
    variable: &Variable,
    default_datasource: Option<&DataSource>,
) -> BTreeMap<String, Value> {
    match variable {
        Variable::DataSource(variable) => {
            let mut output = variable_base(
                &variable.name,
                "datasource",
                variable.label.as_deref(),
                variable.visibility,
                variable.skip_url_sync,
            );
            output.insert("query".to_owned(), json!(variable.plugin_id));
            output.insert("regex".to_owned(), json!(variable.regex));
            output.insert("refresh".to_owned(), json!(variable.refresh.as_grafana()));
            output.insert("multi".to_owned(), json!(false));
            output.insert("includeAll".to_owned(), json!(false));
            output.insert("allowCustomValue".to_owned(), json!(false));
            output.insert("options".to_owned(), json!([]));
            insert_current(&mut output, variable.current.as_ref());
            output
        }
        Variable::Query(variable) => {
            let mut output = variable_base(
                &variable.name,
                "query",
                variable.label.as_deref(),
                variable.visibility,
                variable.skip_url_sync,
            );
            let (datasource, payload) = variable_query(variable, default_datasource);
            output.insert("definition".to_owned(), json!(payload.query));
            output.insert("query".to_owned(), json!(payload));
            if let Some(datasource) = datasource {
                output.insert("datasource".to_owned(), datasource_value(datasource));
            }
            output.insert("refresh".to_owned(), json!(variable.refresh.as_grafana()));
            output.insert("sort".to_owned(), json!(variable.sort.as_grafana()));
            output.insert("multi".to_owned(), json!(variable.multi));
            output.insert("includeAll".to_owned(), json!(variable.include_all));
            output.insert("allValue".to_owned(), json!(variable.all_value));
            output.insert(
                "allowCustomValue".to_owned(),
                json!(variable.allow_custom_value),
            );
            output.insert("regex".to_owned(), json!(variable.regex));
            output.insert("options".to_owned(), json!([]));
            insert_current(&mut output, variable.current.as_ref());
            output
        }
        Variable::Custom(variable) => {
            let mut output = variable_base(
                &variable.name,
                "custom",
                variable.label.as_deref(),
                variable.visibility,
                variable.skip_url_sync,
            );
            // Grafana rebuilds the choices from this string on dashboard load.
            // Escape literal commas here only, leaving options and current intact.
            custom_options(variable, &mut output);
            output.insert("multi".to_owned(), json!(variable.multi));
            output.insert("includeAll".to_owned(), json!(variable.include_all));
            output.insert("allValue".to_owned(), json!(variable.all_value));
            output.insert(
                "allowCustomValue".to_owned(),
                json!(variable.allow_custom_value),
            );
            output
        }
        Variable::Constant(variable) => {
            let mut output = variable_base(
                &variable.name,
                "constant",
                variable.label.as_deref(),
                variable.visibility,
                false,
            );
            output.insert("query".to_owned(), json!(variable.value));
            output.insert(
                "current".to_owned(),
                json!({"selected": true, "text": variable.value, "value": variable.value}),
            );
            output
        }
    }
}

pub(crate) fn variable_base(
    name: &str,
    kind: &str,
    label: Option<&str>,
    visibility: VariableVisibility,
    skip_url_sync: bool,
) -> BTreeMap<String, Value> {
    let mut output = BTreeMap::new();
    output.insert("name".to_owned(), json!(name));
    output.insert("type".to_owned(), json!(kind));
    if let Some(label) = label {
        output.insert("label".to_owned(), json!(label));
    }
    // Classic hide=1 hides only the label. The hidden setter hides the entire control.
    output.insert(
        "hide".to_owned(),
        json!(match visibility {
            VariableVisibility::Visible => 0,
            VariableVisibility::ValueOnly => 1,
            VariableVisibility::Hidden => 2,
        }),
    );
    output.insert("skipUrlSync".to_owned(), json!(skip_url_sync));
    output
}

pub(crate) fn insert_current(
    output: &mut BTreeMap<String, Value>,
    current: Option<&crate::VariableSelection>,
) {
    if let Some(current) = current {
        output.insert(
            "current".to_owned(),
            json!({
                "selected": current.selected,
                "text": current.text,
                "value": current.value,
            }),
        );
    }
}

pub(crate) fn datasource_value(datasource: &DataSource) -> Value {
    json!({"type": datasource.kind(), "uid": datasource.uid()})
}

pub(super) fn custom_options(
    variable: &crate::CustomVariable,
    output: &mut BTreeMap<String, Value>,
) {
    let fallback;
    let current = if let Some(current) = variable.current.as_ref() {
        Some(current)
    } else {
        fallback = variable
            .values
            .first()
            .map(|value| crate::VariableSelection::new(value.clone(), value.clone()));
        fallback.as_ref()
    };
    let options = variable
        .values
        .iter()
        .map(|value| {
            json!({
                "selected": current.is_some_and(|current| current.value == *value),
                "text": value,
                "value": value,
            })
        })
        .collect::<Vec<_>>();
    let mut query = String::new();
    for (index, value) in variable.values.iter().enumerate() {
        if index > 0 {
            query.push(',');
        }
        for ch in value.chars() {
            if ch == ',' {
                query.push('\\');
            }
            query.push(ch);
        }
    }
    output.insert("query".to_owned(), Value::String(query));
    output.insert("options".to_owned(), json!(options));
    insert_current(output, current);
}

/// The variable editor uses a different payload and default reference ID
/// from the panel editor in both formats.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct VariableQuery<'a> {
    pub(super) query: &'a str,
    ref_id: &'a str,
}

pub(super) fn variable_query<'a>(
    variable: &'a crate::QueryVariable,
    default: Option<&'a DataSource>,
) -> (Option<&'a DataSource>, VariableQuery<'a>) {
    let options = variable.query.options();
    let source = variable
        .datasource
        .as_ref()
        .or(options.datasource.as_ref())
        .or(default);
    (
        source,
        VariableQuery {
            query: variable.query.expression().unwrap_or_default(),
            ref_id: options.ref_id.as_deref().unwrap_or("StandardVariableQuery"),
        },
    )
}
