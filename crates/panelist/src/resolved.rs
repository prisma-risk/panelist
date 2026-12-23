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

//! A read-only, typed view of a dashboard after layout and inheritance resolution.
//!
//! Serialization resolves several values the authored model leaves open: panel IDs, query reference IDs, grid positions, and the datasource each panel and query inherits. [`crate::Dashboard::resolve`] runs that same pass and returns these types instead of Grafana JSON, so a test or lint reads the dashboard Grafana will receive without parsing it back out of `serde_json::Value`.
//!
//! The view pairs each resolved fact with the authored typed value it belongs to. A unit is still a [`Unit`] and a color scheme is still a [`ColorScheme`], not the string Grafana stores. The internal wire structs stay private, as `docs/schema-compatibility.md` requires.

use crate::{
    Color, ColorScheme, Dashboard, DataSource, FieldConfig, FieldOverride, GridPos,
    OverrideProperty, Panel, PanelKind, PrometheusFormat, Query, QueryEditorMode, QueryType, Row,
    ThresholdMode, Thresholds, Transformation, Unit,
};

/// A validated dashboard with every panel ID, query reference ID, fixed grid position, and inherited datasource resolved.
///
/// Created by [`Dashboard::resolve`]. The view borrows the dashboard it describes and reflects exactly what serialization emits for it: both are produced by one resolution pass, so the two cannot disagree.
///
/// [`ResolvedDashboard::panels`] visits every panel, including those inside collapsed rows. Grafana nests a collapsed row's panels inside the row object, so a walk over the top-level `panels` array of the JSON skips them; this view does not.
#[derive(Debug, Clone)]
pub struct ResolvedDashboard<'a> {
    pub(crate) backend: crate::grafana::Backend,
    pub(crate) dashboard: &'a Dashboard,
    pub(crate) items: Vec<ResolvedItem<'a>>,
}

impl<'a> ResolvedDashboard<'a> {
    /// The output model used during resolution.
    #[must_use]
    pub const fn format(&self) -> crate::GrafanaFormat {
        self.dashboard.format
    }

    /// The custom layout, if specified. Panels are always listed in authoring order.
    #[must_use]
    pub fn v2_layout(&self) -> Option<&'a crate::v2::Layout> {
        self.dashboard.layout.as_ref()
    }

    /// Returns the dashboard title.
    #[must_use]
    pub fn title(&self) -> &'a str {
        &self.dashboard.title
    }

    /// Returns the dashboard UID, if one is set.
    #[must_use]
    pub fn uid(&self) -> Option<&'a str> {
        self.dashboard.uid.as_deref()
    }

    /// Returns the dashboard-level datasource that panels and queries inherit when they set none.
    #[must_use]
    pub fn datasource(&self) -> Option<&'a DataSource> {
        self.dashboard.datasource.as_ref()
    }

    /// Returns the top-level rows and row-less panels in authored order.
    #[must_use]
    pub fn items(&self) -> &[ResolvedItem<'a>] {
        &self.items
    }

    /// Iterates over every row, collapsed or expanded, in authored order.
    pub fn rows(&self) -> impl Iterator<Item = &ResolvedRow<'a>> {
        self.items.iter().filter_map(|item| match item {
            ResolvedItem::Row(row) => Some(row),
            ResolvedItem::Panel(_) => None,
        })
    }

    /// Iterates over every panel in authored order, flattening rows.
    ///
    /// Panels inside collapsed rows are included. Row headers are not panels here; use [`ResolvedDashboard::rows`] for them.
    pub fn panels(&self) -> impl Iterator<Item = &ResolvedPanel<'a>> {
        self.items.iter().flat_map(|item| match item {
            ResolvedItem::Row(row) => row.panels.as_slice(),
            ResolvedItem::Panel(panel) => std::slice::from_ref(panel),
        })
    }
}

/// One top-level dashboard item after resolution.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum ResolvedItem<'a> {
    /// A row and the panels it owns.
    Row(ResolvedRow<'a>),
    /// A panel outside any row.
    Panel(ResolvedPanel<'a>),
}

/// A row with its assigned panel ID, header position, and resolved panels.
#[derive(Debug, Clone)]
pub struct ResolvedRow<'a> {
    pub(crate) row: &'a Row,
    pub(crate) id: u32,
    pub(crate) grid_pos: GridPos,
    pub(crate) panels: Vec<ResolvedPanel<'a>>,
}

impl<'a> ResolvedRow<'a> {
    /// Returns the row title.
    #[must_use]
    pub fn title(&self) -> &'a str {
        &self.row.title
    }

    /// Returns the panel ID Grafana gives the row header.
    #[must_use]
    pub const fn id(&self) -> u32 {
        self.id
    }

    /// Returns the row's identity key, if one is set.
    #[must_use]
    pub fn key(&self) -> Option<&'a str> {
        self.row.key.as_deref()
    }

    /// Returns whether Grafana initially collapses this row.
    #[must_use]
    pub fn collapsed(&self) -> bool {
        self.row.collapsed
    }

    /// Returns the position of the full-width, one-unit row header.
    #[must_use]
    pub const fn grid_pos(&self) -> GridPos {
        self.grid_pos
    }

    /// Returns the row's panels in authored order.
    #[must_use]
    pub fn panels(&self) -> &[ResolvedPanel<'a>] {
        &self.panels
    }
}

/// The row a [`ResolvedPanel`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelRow<'a> {
    pub(crate) title: &'a str,
    pub(crate) id: u32,
    pub(crate) collapsed: bool,
}

impl<'a> PanelRow<'a> {
    /// Returns the row title.
    #[must_use]
    pub const fn title(&self) -> &'a str {
        self.title
    }

    /// Returns the row header's panel ID.
    #[must_use]
    pub const fn id(&self) -> u32 {
        self.id
    }

    /// Returns whether the row is initially collapsed.
    #[must_use]
    pub const fn collapsed(&self) -> bool {
        self.collapsed
    }
}

/// A panel with its assigned ID, placement, row, inherited datasource, and resolved queries.
#[derive(Debug, Clone)]
pub struct ResolvedPanel<'a> {
    pub(crate) responsive: bool,
    pub(crate) layout_repeat: bool,
    pub(crate) panel: &'a Panel,
    pub(crate) id: u32,
    pub(crate) grid_pos: GridPos,
    pub(crate) row: Option<PanelRow<'a>>,
    pub(crate) datasource: Option<&'a DataSource>,
    pub(crate) queries: Vec<ResolvedQuery<'a>>,
    /// Query-derived overrides at their resolved reference IDs, then the panel's own, in emission order.
    pub(crate) overrides: Vec<FieldOverride>,
}

impl<'a> ResolvedPanel<'a> {
    /// Returns the panel ID, explicit or assigned.
    #[must_use]
    pub const fn id(&self) -> u32 {
        self.id
    }

    /// Returns the panel's identity key, if one is set.
    #[must_use]
    pub fn key(&self) -> Option<&'a str> {
        self.panel.key.as_deref()
    }

    /// Returns the panel kind.
    #[must_use]
    pub fn kind(&self) -> &'a PanelKind {
        &self.panel.kind
    }

    /// Returns the panel title.
    #[must_use]
    pub fn title(&self) -> &'a str {
        &self.panel.title
    }

    /// Returns the panel description, if one is set.
    #[must_use]
    pub fn description(&self) -> Option<&'a str> {
        self.panel.description.as_deref()
    }

    /// The position emitted for a fixed grid, local to its containing grid.
    /// Grafana determines responsive positions at display time.
    #[must_use]
    pub const fn fixed_grid_pos(&self) -> Option<GridPos> {
        if self.responsive {
            None
        } else {
            Some(self.grid_pos)
        }
    }

    /// Returns the fixed grid position. For a responsive tile this is the
    /// authored size at the origin. Use [Self::fixed_grid_pos] to distinguish it.
    #[must_use]
    pub const fn grid_pos(&self) -> GridPos {
        self.grid_pos
    }

    /// Returns the row that owns this panel, or `None` for a panel outside any row.
    #[must_use]
    pub const fn row(&self) -> Option<PanelRow<'a>> {
        self.row
    }

    /// Returns the panel datasource: the panel's own, else the dashboard's.
    #[must_use]
    pub const fn datasource(&self) -> Option<&'a DataSource> {
        self.datasource
    }

    /// Returns the panel-level minimum interval, if one is set.
    ///
    /// Each query's [`ResolvedQuery::interval`] already falls back to this value.
    #[must_use]
    pub fn min_interval(&self) -> Option<&'a str> {
        self.panel.query_options.min_interval.as_deref()
    }

    /// Returns the panel's queries in authored order, with reference IDs, datasources, and intervals resolved.
    #[must_use]
    pub fn queries(&self) -> &[ResolvedQuery<'a>] {
        &self.queries
    }

    /// Returns the panel's field defaults and resolved overrides.
    #[must_use]
    pub fn field_config(&self) -> ResolvedFieldConfig<'_> {
        ResolvedFieldConfig {
            config: &self.panel.field_config,
            overrides: &self.overrides,
        }
    }

    /// Returns the panel's transformations in the order Grafana applies them.
    #[must_use]
    pub fn transformations(&self) -> &'a [Transformation] {
        &self.panel.transformations
    }
}

/// A query with its reference ID and datasource resolved.
#[derive(Debug, Clone)]
pub struct ResolvedQuery<'a> {
    pub(crate) query: &'a Query,
    pub(crate) ref_id: String,
    pub(crate) datasource: Option<&'a DataSource>,
    pub(crate) source_panel_id: Option<u32>,
    pub(crate) panel_min_interval: Option<&'a str>,
}

impl<'a> ResolvedQuery<'a> {
    /// The resolved source panel ID of a [`crate::DashboardQuery`].
    #[must_use]
    pub const fn source_panel_id(&self) -> Option<u32> {
        self.source_panel_id
    }

    /// Returns the authored query, for matching on its datasource family.
    #[must_use]
    pub const fn query(&self) -> &'a Query {
        self.query
    }

    /// Returns the reference ID, explicit or assigned in `A`, `B`, … order.
    ///
    /// This is the ID a [`crate::OverrideMatcher::QueryRefId`] override or a ref-ID-scoped transformation matches.
    #[must_use]
    pub fn ref_id(&self) -> &str {
        &self.ref_id
    }

    /// Returns the query expression, or `None` for a shared result or [`crate::RawQuery`] built without one.
    #[must_use]
    pub fn expression(&self) -> Option<&'a str> {
        self.query.expression()
    }

    /// Returns the datasource the query runs against: its own, else the panel's, else the dashboard's.
    #[must_use]
    pub const fn datasource(&self) -> Option<&'a DataSource> {
        self.datasource
    }

    /// Returns the per-series legend template sent as `legendFormat`.
    #[must_use]
    pub fn legend_format(&self) -> Option<&'a str> {
        self.query.options().legend_format.as_deref()
    }

    /// Returns the explicit query interval or, if absent, the panel minimum.
    /// This describes authored settings. Grafana computes the runtime step.
    #[must_use]
    pub fn interval(&self) -> Option<&'a str> {
        self.explicit_interval().or(self.panel_min_interval)
    }

    /// Returns just the query's `interval`. For Prometheus this is Min step.
    /// Without it Grafana uses the datasource scrape interval as the scrape
    /// input to `$__rate_interval`, even if a panel minimum is configured.
    #[must_use]
    pub fn explicit_interval(&self) -> Option<&'a str> {
        self.query.options().interval.as_deref()
    }

    /// Returns the result format of a Prometheus query, or `None` for any other query.
    ///
    /// Grafana's Prometheus datasource reads an absent format as a time series, so a Prometheus query that sets none returns `Some(PrometheusFormat::TimeSeries)`.
    #[must_use]
    pub fn format(&self) -> Option<PrometheusFormat> {
        match self.query {
            Query::Prometheus(query) => Some(query.format.unwrap_or_default()),
            Query::Loki(_) | Query::Raw(_) | Query::Dashboard(_) => None,
        }
    }

    /// Returns the evaluation the query asks for, or `None` when it keeps the datasource's default.
    ///
    /// Prometheus and Loki default to a range query, but an unset type is not the same as [`QueryType::Range`]: only an explicit type is pinned in the emitted target.
    #[must_use]
    pub fn query_type(&self) -> Option<QueryType> {
        self.query.options().query_type
    }

    /// Returns whether the query is hidden from the visualization.
    #[must_use]
    pub fn hidden(&self) -> bool {
        self.query.options().hidden
    }

    /// Returns the Grafana query editor mode, if one is set.
    #[must_use]
    pub fn editor_mode(&self) -> Option<QueryEditorMode> {
        self.query.options().editor_mode
    }

    /// Returns the field properties set on the query itself, in authored order.
    ///
    /// They reach Grafana as one override matching this query's [`ResolvedQuery::ref_id`], which [`ResolvedFieldConfig::overrides`] includes.
    #[must_use]
    pub fn field_properties(&self) -> &'a [OverrideProperty] {
        &self.query.options().field_properties
    }
}

/// A panel's field defaults and resolved overrides.
#[derive(Debug, Clone, Copy)]
pub struct ResolvedFieldConfig<'a> {
    config: &'a FieldConfig,
    overrides: &'a [FieldOverride],
}

impl<'a> ResolvedFieldConfig<'a> {
    /// Returns the default unit, if one is set.
    #[must_use]
    pub fn unit(&self) -> Option<&'a Unit> {
        self.config.unit.as_ref()
    }

    /// Returns the default minimum, if one is set.
    #[must_use]
    pub const fn min(&self) -> Option<f64> {
        self.config.min
    }

    /// Returns the default maximum, if one is set.
    #[must_use]
    pub const fn max(&self) -> Option<f64> {
        self.config.max
    }

    /// Returns the default decimal count, if one is set.
    #[must_use]
    pub const fn decimals(&self) -> Option<u8> {
        self.config.decimals
    }

    /// Returns the default display-name template, if one is set.
    #[must_use]
    pub fn display_name(&self) -> Option<&'a str> {
        self.config.display_name.as_deref()
    }

    /// Returns the default color scheme, if one is set.
    ///
    /// `None` means the panel leaves the choice to Grafana's per-visualization default.
    #[must_use]
    pub fn color(&self) -> Option<&'a ColorScheme> {
        self.config.color.as_ref()
    }

    /// Returns the default thresholds, if any are set.
    ///
    /// `None` means the panel emits no thresholds, so Grafana substitutes its own default set.
    #[must_use]
    pub fn thresholds(&self) -> Option<ResolvedThresholds<'a>> {
        self.config
            .thresholds
            .as_ref()
            .map(ResolvedThresholds::from)
    }

    /// Returns the field overrides in the order Grafana applies them, where a later one wins.
    ///
    /// Field properties set on a query come first, each as an [`crate::OverrideMatcher::QueryRefId`] override at the query's resolved reference ID. The panel's own overrides follow in authored order.
    #[must_use]
    pub fn overrides(&self) -> &'a [FieldOverride] {
        self.overrides
    }
}

/// Thresholds as Grafana receives them: a base step with no value, then each authored step.
///
/// Thresholds inside an [`crate::OverrideProperty::Thresholds`] read the same way through `ResolvedThresholds::from`.
#[derive(Debug, Clone, Copy)]
pub struct ResolvedThresholds<'a> {
    thresholds: &'a Thresholds,
}

impl<'a> From<&'a Thresholds> for ResolvedThresholds<'a> {
    fn from(thresholds: &'a Thresholds) -> Self {
        Self { thresholds }
    }
}

impl<'a> ResolvedThresholds<'a> {
    /// Returns whether step values are absolute or percentages.
    #[must_use]
    pub const fn mode(&self) -> ThresholdMode {
        self.thresholds.mode
    }

    /// Iterates over the emitted steps, base step first.
    pub fn steps(&self) -> impl Iterator<Item = ResolvedThresholdStep<'a>> + use<'a> {
        let thresholds = self.thresholds;
        std::iter::once(ResolvedThresholdStep {
            color: &thresholds.base,
            value: None,
        })
        .chain(thresholds.steps.iter().map(|step| ResolvedThresholdStep {
            color: &step.color,
            value: Some(step.value),
        }))
    }
}

/// One emitted threshold step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedThresholdStep<'a> {
    color: &'a Color,
    value: Option<f64>,
}

impl<'a> ResolvedThresholdStep<'a> {
    /// Returns the step color.
    #[must_use]
    pub const fn color(&self) -> &'a Color {
        self.color
    }

    /// Returns the value at which the step starts, or `None` for the base step.
    #[must_use]
    pub const fn value(&self) -> Option<f64> {
        self.value
    }
}
