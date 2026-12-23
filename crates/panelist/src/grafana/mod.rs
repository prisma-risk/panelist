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

use crate::{Dashboard, GrafanaFormat, ValidationError, ValidationErrors, target::V2Profile};
use serde::Serialize;

mod annotation;
mod classic;
mod field;
mod layout;
mod link;
mod panel;
mod query;
mod references;
mod resolve;
mod shared;
mod transform;
mod v2;
mod validate;
mod validate_options;
mod variable;
mod vocabulary;
mod wire;

pub(crate) use query::effective_ref_ids;
pub(crate) use references::variable_references;
pub(crate) use resolve::resolve;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Backend {
    Classic,
    V2(V2Profile),
}

impl Backend {
    fn select(dashboard: &Dashboard) -> Result<Self, ValidationErrors> {
        match dashboard.format {
            GrafanaFormat::Classic => {
                if dashboard.layout.is_some() {
                    return Err(ValidationErrors(vec![
                        ValidationError::IncompatibleProperty {
                            object: dashboard.title.clone(),
                            property: "v2_layout".into(),
                            format: dashboard.format,
                        },
                    ]));
                }
                Ok(Self::Classic)
            }
            GrafanaFormat::V2 => {
                let profile = dashboard.target.profile().v2.ok_or_else(|| {
                    ValidationErrors(vec![ValidationError::UnsupportedFormat {
                        target: dashboard.target,
                        format: dashboard.format,
                    }])
                })?;
                v2::validate(dashboard)?;
                Ok(Self::V2(profile))
            }
        }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum Document<'a> {
    Classic(wire::NormalizedDashboard),
    V2(v2::Resource<'a>),
}

pub(crate) fn normalize(dashboard: &Dashboard) -> Result<impl Serialize + '_, ValidationErrors> {
    let resolved = resolve(dashboard)?;
    Ok(match resolved.backend {
        Backend::Classic => Document::Classic(classic::lower(&resolved)),
        Backend::V2(profile) => Document::V2(v2::lower(&resolved, profile)),
    })
}
