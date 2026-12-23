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

pub(crate) const V2_API_VERSION: &str = "dashboard.grafana.app/v2";

/// The JSON model emitted by a dashboard, independent of the Grafana release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum GrafanaFormat {
    /// Flat dashboard JSON, including Classic schema version and grid positions.
    #[default]
    Classic,
    /// A named dashboard.grafana.app/v2 resource with separate elements and layout.
    V2,
}

/// A verified Grafana release line. See [GrafanaFormat] for the output model.
///
/// | Target | Verified release | Classic schema | V2 |
/// | --- | --- | --- | --- |
/// | [Self::V11_5] | 11.5.2 | 40 | no |
/// | [Self::V13] | 13.0.2 | 42 | yes |
///
/// [crate::Dashboard::schema_version] can override the Classic schema for an
/// intermediate release. It never enables a new resource API.
///
/// ```rust
/// use panelist::{Dashboard, GrafanaTarget};
///
/// let json = Dashboard::new("Service health")
///     .target(GrafanaTarget::V11_5)
///     .to_json()?;
/// assert!(json.contains(r#""schemaVersion":40"#));
/// # Ok::<(), panelist::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum GrafanaTarget {
    /// Grafana 11.5.x, verified against 11.5.2. Emits `schemaVersion` 40.
    V11_5,
    /// Grafana 13.0.x, verified against 13.0.2. Supports V2. Classic emits `schemaVersion` 42, the final Classic schema version: Grafana stopped adding Classic migrations at 42 and moves new ones into panel plugins.
    #[default]
    V13,
}

impl GrafanaTarget {
    /// Every supported target, oldest first.
    pub const ALL: &'static [Self] = &[Self::V11_5, Self::V13];

    /// Whether this release line supports the selected output model.
    #[must_use]
    pub const fn supports(self, format: GrafanaFormat) -> bool {
        match format {
            GrafanaFormat::Classic => true,
            GrafanaFormat::V2 => self.profile().v2.is_some(),
        }
    }

    /// The current Classic schema version of this release line.
    #[must_use]
    pub const fn schema_version(self) -> u32 {
        self.profile().classic_schema
    }

    /// The exact Grafana release used by the live compatibility tests.
    #[must_use]
    pub const fn verified_release(self) -> &'static str {
        self.profile().release
    }

    // The only release switch. Backends receive capabilities, never a version to compare.
    pub(crate) const fn profile(self) -> Profile {
        match self {
            Self::V11_5 => Profile {
                release: "11.5.2",
                classic_schema: 40,
                v2: None,
            },
            Self::V13 => Profile {
                release: "13.0.2",
                classic_schema: 42,
                v2: Some(V2Profile {
                    api_version: V2_API_VERSION,
                    query_version: "v0",
                }),
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Profile {
    release: &'static str,
    classic_schema: u32,
    pub(crate) v2: Option<V2Profile>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct V2Profile {
    pub(crate) api_version: &'static str,
    pub(crate) query_version: &'static str,
}
