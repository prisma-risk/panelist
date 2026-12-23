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

use std::{collections::BTreeMap, fs, path::Path};

use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::{
    Annotation, BuiltInAnnotation, DataSource, Error, GrafanaFormat, GrafanaTarget, Panel,
    ResolvedDashboard, Result, Variable, grafana, validation::ValidationErrors,
};

/// How Panelist assigns numeric IDs to panels and rows that do not set one.
///
/// Grafana identifies a panel by its numeric `id` inside one dashboard. `viewPanel=` and `editPanel=` links, panel embeds, and links from alerts all name it, so an ID that moves breaks them. Explicit IDs set with `.id(N)` are always kept as written.
///
/// ```rust
/// use panelist::{Dashboard, PanelIds, Row, Stat};
///
/// let dashboard = Dashboard::new("Service health")
///     .panel_ids(PanelIds::Stable)
///     .row(Row::new("Traffic").panel(Stat::new("Requests")));
/// let json: serde_json::Value = serde_json::from_str(&dashboard.to_json()?)?;
/// let id = json["panels"][1]["id"].as_u64().unwrap();
///
/// // Inserting a panel ahead of it does not move its ID.
/// let dashboard = Dashboard::new("Service health")
///     .panel_ids(PanelIds::Stable)
///     .panel(Stat::new("Errors"))
///     .row(Row::new("Traffic").panel(Stat::new("Requests")));
/// let json: serde_json::Value = serde_json::from_str(&dashboard.to_json()?)?;
/// assert_eq!(json["panels"][2]["id"].as_u64().unwrap(), id);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum PanelIds {
    /// Numbers panels and rows `1, 2, 3, …` in dashboard order, skipping explicit IDs.
    ///
    /// This is the default and produces small, readable IDs. Inserting, removing, or reordering a panel renumbers every panel after it.
    #[default]
    Positional,
    /// Derives each ID from the panel's identity, so it survives insertion, removal, and reordering.
    ///
    /// A panel's identity is its key if it has one (see [`PanelBuilder::key`](crate::PanelBuilder::key)), otherwise its row's identity plus its own title. A row's identity is its key (see [`Row::key`]), otherwise its title. Renaming an unkeyed panel or its row therefore changes the panel's ID; give it a key when links to it must outlive a rename, or when titles repeat.
    ///
    /// The derivation is fixed and part of Panelist's output contract:
    ///
    /// 1. Build a list of UTF-8 fields. A row is `["row", kind, value]`. A panel inside a row is `["panel", kind, value, title]`, where `kind` and `value` are the row's: `"key"` and its key, or `"title"` and its title. A panel outside any row is `["panel", title]`. A keyed panel is `["key", key]`, wherever it sits.
    /// 2. Hash the fields with 64-bit FNV-1a, prefixing each field with its byte length as an 8-byte little-endian integer.
    /// 3. The ID is `65536 + hash % (2^30 - 65536)`.
    ///
    /// IDs therefore fall in `65536..2^30`. Grafana's schema types a panel `id` as `uint32`, and Grafana numbers a panel added in its editor one above the highest existing ID; this range stays far below both `i32::MAX` and JavaScript's safe-integer limit, and above the small IDs authors pin by hand. Two panels that end up with the same ID, whether derived or explicit, are a [`ValidationError::PanelIdCollision`](crate::ValidationError::PanelIdCollision) naming both. Panelist never re-probes for a free ID, because the ID a panel gets would then depend on its neighbours.
    Stable,
}

/// How panel cursors and tooltips are synchronized across a dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DashboardCursorSync {
    /// Do not synchronize panel cursors or tooltips.
    #[default]
    Off,
    /// Share a crosshair between compatible panels.
    Crosshair,
    /// Share tooltips between compatible panels.
    Tooltip,
}

impl DashboardCursorSync {
    pub(crate) const fn as_grafana(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Crosshair => 1,
            Self::Tooltip => 2,
        }
    }
}

/// A Grafana dashboard time range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeRange {
    pub(crate) from: String,
    pub(crate) to: String,
}

impl TimeRange {
    /// Creates a relative or absolute Grafana time range.
    #[must_use]
    pub fn new(from: impl Into<String>, to: impl Into<String>) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
        }
    }
}

impl Default for TimeRange {
    fn default() -> Self {
        Self::new("now-6h", "now")
    }
}

/// A navigation link in the dashboard's top bar.
///
/// Panel header links and field links use [`crate::DataLink`] instead: Grafana renders those through a different link model that ignores this type's tooltip, tags, and variable options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DashboardLink {
    pub(crate) title: String,
    pub(crate) url: String,
    pub(crate) tooltip: Option<String>,
    pub(crate) target_blank: bool,
    pub(crate) include_vars: bool,
    pub(crate) keep_time: bool,
    pub(crate) tags: Vec<String>,
}

impl DashboardLink {
    /// Creates a URL link.
    #[must_use]
    pub fn new(title: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            url: url.into(),
            tooltip: None,
            target_blank: false,
            include_vars: false,
            keep_time: false,
            tags: Vec::new(),
        }
    }

    /// Sets hover text.
    #[must_use]
    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Opens the link in a new browser tab.
    #[must_use]
    pub fn target_blank(mut self, target_blank: bool) -> Self {
        self.target_blank = target_blank;
        self
    }

    /// Preserves dashboard variables in the generated URL.
    #[must_use]
    pub fn include_vars(mut self, include_vars: bool) -> Self {
        self.include_vars = include_vars;
        self
    }

    /// Preserves the current time range in the generated URL.
    #[must_use]
    pub fn keep_time(mut self, keep_time: bool) -> Self {
        self.keep_time = keep_time;
        self
    }

    /// Limits dashboard-discovery links to matching tags.
    #[must_use]
    pub fn tags(mut self, tags: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.tags = tags.into_iter().map(Into::into).collect();
        self
    }
}

/// A semantic row that owns an ordered set of panels.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub(crate) title: String,
    pub(crate) key: Option<String>,
    pub(crate) collapsed: bool,
    pub(crate) repeat: Option<String>,
    pub(crate) panels: Vec<Panel>,
}

impl Row {
    /// Creates an expanded row.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            key: None,
            collapsed: false,
            repeat: None,
            panels: Vec::new(),
        }
    }

    /// Sets the identity [`PanelIds::Stable`] derives this row's ID, and its unkeyed panels' IDs, from.
    ///
    /// Without a key, a renamed row renumbers itself and every unkeyed panel in it. Keys must be unique among rows. Positional IDs ignore keys.
    #[must_use]
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Controls whether Grafana initially collapses this row.
    #[must_use]
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }

    /// Repeats the row, with all its panels, for each selected value of the named dashboard variable.
    ///
    /// The name is the bare variable name, `region` rather than `$region`. Grafana expands the repeat when the dashboard loads, cloning the row below itself, so Panelist lays out the authored row once.
    #[must_use]
    pub fn repeat(mut self, variable: impl Into<String>) -> Self {
        self.repeat = Some(variable.into());
        self
    }

    /// Appends one panel.
    #[must_use]
    pub fn panel(mut self, panel: impl Into<Panel>) -> Self {
        self.panels.push(panel.into());
        self
    }

    /// Appends a reusable fragment of panels.
    #[must_use]
    pub fn panels(mut self, panels: impl IntoIterator<Item = impl Into<Panel>>) -> Self {
        self.panels.extend(panels.into_iter().map(Into::into));
        self
    }
}

/// An ordered top-level dashboard item.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum DashboardItem {
    /// A semantic row and its panels.
    Row(Row),
    /// A panel outside an explicit row.
    Panel(Box<Panel>),
}

/// A strongly typed dashboard authoring model.
///
/// Serialization performs validation, deterministic panel/query ID assignment,
/// and layout resolution before emitting the selected [GrafanaFormat] for
/// the dashboard's [GrafanaTarget].
#[derive(Debug, Clone, PartialEq)]
pub struct Dashboard {
    pub(crate) title: String,
    pub(crate) uid: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) tags: Vec<String>,
    pub(crate) refresh: Option<String>,
    pub(crate) time: TimeRange,
    pub(crate) timezone: String,
    pub(crate) editable: bool,
    pub(crate) cursor_sync: DashboardCursorSync,
    pub(crate) target: GrafanaTarget,
    pub(crate) format: GrafanaFormat,
    pub(crate) layout: Option<crate::v2::Layout>,
    pub(crate) schema_version: Option<u32>,
    pub(crate) panel_ids: PanelIds,
    pub(crate) version: u32,
    pub(crate) datasource: Option<DataSource>,
    pub(crate) variables: Vec<Variable>,
    pub(crate) links: Vec<DashboardLink>,
    pub(crate) annotations: Vec<Annotation>,
    pub(crate) built_in_annotation: Option<BuiltInAnnotation>,
    pub(crate) items: Vec<DashboardItem>,
    pub(crate) extra: BTreeMap<String, Value>,
}

impl Dashboard {
    /// Creates an empty dashboard with a six-hour time range.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            uid: None,
            description: None,
            tags: Vec::new(),
            refresh: None,
            time: TimeRange::default(),
            timezone: "browser".to_owned(),
            editable: true,
            cursor_sync: DashboardCursorSync::Off,
            target: GrafanaTarget::default(),
            format: GrafanaFormat::default(),
            layout: None,
            schema_version: None,
            panel_ids: PanelIds::default(),
            version: 0,
            datasource: None,
            variables: Vec::new(),
            links: Vec::new(),
            annotations: Vec::new(),
            built_in_annotation: None,
            items: Vec::new(),
            extra: BTreeMap::new(),
        }
    }

    /// Sets a stable Grafana dashboard UID.
    #[must_use]
    pub fn uid(mut self, uid: impl Into<String>) -> Self {
        self.uid = Some(uid.into());
        self
    }

    /// Sets the dashboard description.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Replaces dashboard tags.
    #[must_use]
    pub fn tags(mut self, tags: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.tags = tags.into_iter().map(Into::into).collect();
        self
    }

    /// Sets Grafana's auto-refresh interval, such as `30s` or `1m`.
    #[must_use]
    pub fn refresh(mut self, refresh: impl Into<String>) -> Self {
        self.refresh = Some(refresh.into());
        self
    }

    /// Sets the initial dashboard time range.
    #[must_use]
    pub fn time(mut self, time: TimeRange) -> Self {
        self.time = time;
        self
    }

    /// Sets the Grafana timezone string, commonly `browser` or `utc`.
    #[must_use]
    pub fn timezone(mut self, timezone: impl Into<String>) -> Self {
        self.timezone = timezone.into();
        self
    }

    /// Controls whether viewers can edit the dashboard.
    #[must_use]
    pub fn editable(mut self, editable: bool) -> Self {
        self.editable = editable;
        self
    }

    /// Controls crosshair or tooltip synchronization between panels.
    #[must_use]
    pub fn cursor_sync(mut self, cursor_sync: DashboardCursorSync) -> Self {
        self.cursor_sync = cursor_sync;
        self
    }

    /// Selects the Grafana release line the JSON is written for.
    ///
    /// The target selects the available formats and the Classic `schemaVersion` and gates any wire difference between releases. It defaults to [`GrafanaTarget::V13`].
    #[must_use]
    pub fn target(mut self, target: GrafanaTarget) -> Self {
        self.target = target;
        self
    }

    /// Selects the output model. Defaults to [GrafanaFormat::Classic].
    ///
    /// V2 requires a UID and a compatible [GrafanaTarget]. Without a custom
    /// layout, existing panels and rows become fixed grids and row groups.
    #[must_use]
    pub fn format(mut self, format: GrafanaFormat) -> Self {
        self.format = format;
        self
    }

    /// Places keyed top-level panels in a [V2 layout](crate::v2).
    /// Select [GrafanaFormat::V2] separately. Setter order is immaterial.
    #[must_use]
    pub fn v2_layout(mut self, layout: impl Into<crate::v2::Layout>) -> Self {
        self.layout = Some(layout.into());
        self
    }

    /// Overrides the `schemaVersion` the [target](Self::target) would emit.
    ///
    /// This is an escape hatch for Grafana releases no target covers. It changes only the number: every other property is still shaped for the target. Grafana runs each migration newer than this number when it loads the dashboard, so claiming a version newer than the JSON really is skips migrations the JSON needed.
    #[must_use]
    pub fn schema_version(mut self, schema_version: u32) -> Self {
        self.schema_version = Some(schema_version);
        self
    }

    /// Chooses how panels and rows without an explicit ID are numbered.
    ///
    /// Defaults to [`PanelIds::Positional`]. See [`PanelIds::Stable`] for IDs that survive inserting and reordering panels.
    #[must_use]
    pub fn panel_ids(mut self, panel_ids: PanelIds) -> Self {
        self.panel_ids = panel_ids;
        self
    }

    /// Sets the persisted Grafana dashboard revision.
    ///
    /// File-provisioned dashboards commonly use a stable revision such as
    /// `1`, while newly authored dashboards default to `0`.
    #[must_use]
    pub fn version(mut self, version: u32) -> Self {
        self.version = version;
        self
    }

    /// Sets the datasource inherited by panels, targets, and query variables.
    #[must_use]
    pub fn datasource(mut self, datasource: DataSource) -> Self {
        self.datasource = Some(datasource);
        self
    }

    /// Appends a dashboard variable.
    #[must_use]
    pub fn variable(mut self, variable: impl Into<Variable>) -> Self {
        self.variables.push(variable.into());
        self
    }

    /// Appends a dashboard link.
    #[must_use]
    pub fn link(mut self, link: DashboardLink) -> Self {
        self.links.push(link);
        self
    }

    /// Appends an annotation query.
    #[must_use]
    pub fn annotation(mut self, annotation: impl Into<Annotation>) -> Self {
        self.annotations.push(annotation.into());
        self
    }

    /// Configures Grafana's built-in "Annotations & Alerts" query and emits it first in the annotation list.
    ///
    /// Without this, Panelist emits only the authored annotations and Grafana adds the built-in entry with its defaults when the dashboard loads.
    #[must_use]
    pub fn built_in_annotation(mut self, built_in: BuiltInAnnotation) -> Self {
        self.built_in_annotation = Some(built_in);
        self
    }

    /// Appends a semantic row.
    #[must_use]
    pub fn row(mut self, row: Row) -> Self {
        self.items.push(DashboardItem::Row(row));
        self
    }

    /// Appends a panel outside an explicit row.
    #[must_use]
    pub fn panel(mut self, panel: impl Into<Panel>) -> Self {
        self.items
            .push(DashboardItem::Panel(Box::new(panel.into())));
        self
    }

    /// Appends reusable top-level panels.
    #[must_use]
    pub fn panels(mut self, panels: impl IntoIterator<Item = impl Into<Panel>>) -> Self {
        self.items.extend(
            panels
                .into_iter()
                .map(Into::into)
                .map(Box::new)
                .map(DashboardItem::Panel),
        );
        self
    }

    /// Adds an unsupported top-level Grafana dashboard property.
    /// Validation rejects reserved keys that would bypass or duplicate typed properties.
    #[must_use]
    pub fn extra(mut self, key: impl Into<String>, value: Value) -> Self {
        self.extra.insert(key.into(), value);
        self
    }

    /// Validates all authoring values without serializing JSON.
    pub fn validate(&self) -> std::result::Result<(), ValidationErrors> {
        grafana::resolve(self).map(|_| ())
    }

    /// Validates the dashboard and returns a read-only view of it with every panel ID, query reference ID, fixed grid position, and inherited datasource resolved.
    ///
    /// The view comes from the same pass that serialization uses, so it describes exactly the dashboard Grafana receives. It is meant for invariant tests and lints that would otherwise parse the emitted JSON and walk `serde_json::Value` by hand. [`ResolvedDashboard::panels`] includes panels inside collapsed rows, which a walk over the JSON's top-level `panels` array misses.
    ///
    /// # Examples
    ///
    /// A lint that every stat panel declares its own thresholds. Grafana seeds a stat that emits none with a red step at 80, which silently colors any value that reaches it.
    ///
    /// ```rust
    /// use panelist::prelude::*;
    ///
    /// fn stats_without_thresholds(dashboard: &Dashboard) -> panelist::Result<Vec<String>> {
    ///     Ok(dashboard
    ///         .resolve()?
    ///         .panels()
    ///         .filter(|panel| matches!(panel.kind(), PanelKind::Stat))
    ///         .filter(|panel| panel.field_config().thresholds().is_none())
    ///         .map(|panel| format!("{} (panel {})", panel.title(), panel.id()))
    ///         .collect())
    /// }
    ///
    /// let dashboard = Dashboard::new("Service")
    ///     .datasource(prometheus("prometheus-main"))
    ///     .panel(
    ///         Stat::new("Requests")
    ///             .query(promql!("sum(rate(requests_total[$__rate_interval]))"))
    ///             .thresholds(Thresholds::absolute(Color::Green)),
    ///     )
    ///     .row(
    ///         Row::new("Details")
    ///             .collapsed(true)
    ///             .panel(Stat::new("Errors").query(promql!("sum(errors_total)"))),
    ///     );
    ///
    /// // The collapsed row's stat is found even though Grafana nests it inside the row.
    /// assert_eq!(stats_without_thresholds(&dashboard)?, ["Errors (panel 3)"]);
    ///
    /// // Resolved values match the emitted JSON: query reference IDs and inherited datasources included.
    /// let resolved = dashboard.resolve()?;
    /// let errors = resolved.panels().find(|panel| panel.title() == "Errors").unwrap();
    /// assert_eq!(errors.row().map(|row| row.title()), Some("Details"));
    /// assert_eq!(errors.queries()[0].ref_id(), "A");
    /// assert_eq!(errors.queries()[0].datasource().map(DataSource::uid), Some("prometheus-main"));
    /// # Ok::<(), panelist::Error>(())
    /// ```
    pub fn resolve(&self) -> std::result::Result<ResolvedDashboard<'_>, ValidationErrors> {
        grafana::resolve(self)
    }

    /// Serializes compact deterministic Grafana JSON.
    pub fn to_json(&self) -> Result<String> {
        let dashboard = grafana::normalize(self)?;
        Ok(serde_json::to_string(&dashboard)?)
    }

    /// Serializes pretty deterministic Grafana JSON.
    pub fn to_json_pretty(&self) -> Result<String> {
        let dashboard = grafana::normalize(self)?;
        Ok(serde_json::to_string_pretty(&dashboard)?)
    }

    /// Writes pretty deterministic JSON with a trailing newline to `path`.
    ///
    /// To render a whole directory of dashboards, and check it in CI, use [`DashboardSet`](crate::DashboardSet).
    pub fn write_json(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        fs::write(path, self.to_file_contents()?).map_err(|source| Error::Io {
            path: path.to_path_buf(),
            source,
        })
    }

    /// The exact bytes [`write_json`](Self::write_json) writes: validated pretty JSON and a trailing newline.
    pub(crate) fn to_file_contents(&self) -> Result<String> {
        let mut json = self.to_json_pretty()?;
        json.push('\n');
        Ok(json)
    }

    /// The `schemaVersion` this dashboard emits.
    pub(crate) fn effective_schema_version(&self) -> u32 {
        self.schema_version
            .unwrap_or_else(|| self.target.schema_version())
    }
}

impl Serialize for Dashboard {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let normalized = grafana::normalize(self).map_err(serde::ser::Error::custom)?;
        normalized.serialize(serializer)
    }
}
