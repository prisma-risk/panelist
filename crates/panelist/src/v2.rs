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

//! Native layouts for Grafana V2. Each leaf names a panel by its authoring key.
//! Panels stay in the dashboard, so moving a panel across tabs keeps its ID.
//!
//! ```rust
//! use panelist::{prelude::*, v2::{AutoGrid, Group, Layout, Tile, Visibility, Condition}};
//!
//! let dashboard = Dashboard::new("Checkout")
//!     .uid("checkout")
//!     .format(GrafanaFormat::V2)
//!     .panel(Stat::new("Health").key("health").query(promql!("up")))
//!     .panel(Text::new("Runbook").key("help"))
//!     .v2_layout(Layout::tabs([
//!         Group::new("Overview", AutoGrid::new([
//!             Tile::new("health").visibility(Visibility::show([Condition::HasData(true)])),
//!         ])),
//!         Group::new("Help", Layout::grid(["help"])),
//!     ]));
//! dashboard.validate()?;
//! # Ok::<(), panelist::Error>(())
//! ```

/// A tree of ordered panel references. Each panel must occur exactly once.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Layout {
    /// A fixed 24-column grid in its own coordinate system.
    Grid(Vec<String>),
    /// A responsive grid laid out by Grafana.
    AutoGrid(AutoGrid),
    /// Collapsible groups.
    Rows(Vec<Group>),
    /// Tabbed groups. A tab cannot directly contain another tabs layout.
    Tabs(Vec<Group>),
}

impl Layout {
    /// Pack panels in key order using their widths, heights and explicit positions.
    #[must_use]
    pub fn grid(keys: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self::Grid(keys.into_iter().map(Into::into).collect())
    }

    /// Stack groups vertically as rows.
    #[must_use]
    pub fn rows(groups: impl IntoIterator<Item = Group>) -> Self {
        Self::Rows(groups.into_iter().collect())
    }

    /// Place groups on separate tabs.
    #[must_use]
    pub fn tabs(groups: impl IntoIterator<Item = Group>) -> Self {
        Self::Tabs(groups.into_iter().collect())
    }
}

/// A row or tab with its own layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub(crate) title: String,
    pub(crate) layout: Layout,
    pub(crate) collapsed: bool,
    pub(crate) repeat: Option<String>,
    pub(crate) visibility: Option<Visibility>,
}

impl Group {
    /// A named group, expanded by default.
    #[must_use]
    pub fn new(title: impl Into<String>, layout: impl Into<Layout>) -> Self {
        Self {
            title: title.into(),
            layout: layout.into(),
            collapsed: false,
            repeat: None,
            visibility: None,
        }
    }

    /// Start a row collapsed. Grafana cannot collapse a tab.
    #[must_use]
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }

    /// Repeat this group for each selected value of a dashboard variable.
    #[must_use]
    pub fn repeat(mut self, variable: impl Into<String>) -> Self {
        self.repeat = Some(variable.into());
        self
    }

    /// Apply a visibility rule to the entire group.
    #[must_use]
    pub fn visibility(mut self, rule: Visibility) -> Self {
        self.visibility = Some(rule);
        self
    }
}

/// A responsive layout. Grafana computes the size of each tile at display time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoGrid {
    pub(crate) tiles: Vec<Tile>,
    pub(crate) max_columns: u8,
    pub(crate) fill_screen: bool,
}

impl AutoGrid {
    /// Build a grid of panel keys or [Tile]s with up to three columns.
    #[must_use]
    pub fn new(tiles: impl IntoIterator<Item = impl Into<Tile>>) -> Self {
        Self {
            tiles: tiles.into_iter().map(Into::into).collect(),
            max_columns: 3,
            fill_screen: false,
        }
    }

    /// Limit the number of columns to a positive count.
    #[must_use]
    pub fn max_columns(mut self, count: u8) -> Self {
        self.max_columns = count;
        self
    }

    /// Expand tiles to use the available screen height.
    #[must_use]
    pub fn fill_screen(mut self, fill: bool) -> Self {
        self.fill_screen = fill;
        self
    }
}

impl From<AutoGrid> for Layout {
    fn from(grid: AutoGrid) -> Self {
        Self::AutoGrid(grid)
    }
}

/// A panel reference in an [AutoGrid].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub(crate) key: String,
    pub(crate) visibility: Option<Visibility>,
    pub(crate) repeat: Option<String>,
}

impl Tile {
    /// Refer to a dashboard panel by key.
    #[must_use]
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            visibility: None,
            repeat: None,
        }
    }

    /// Show or hide the tile conditionally.
    #[must_use]
    pub fn visibility(mut self, rule: Visibility) -> Self {
        self.visibility = Some(rule);
        self
    }

    /// Repeat the tile without specifying a fixed grid direction.
    #[must_use]
    pub fn repeat(mut self, variable: impl Into<String>) -> Self {
        self.repeat = Some(variable.into());
        self
    }
}

impl From<&str> for Tile {
    fn from(key: &str) -> Self {
        Self::new(key)
    }
}

impl From<String> for Tile {
    fn from(key: String) -> Self {
        Self::new(key)
    }
}

/// Show or hide an item when all or any of its conditions hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visibility {
    pub(crate) show: bool,
    pub(crate) any: bool,
    pub(crate) conditions: Vec<Condition>,
}

impl Visibility {
    /// Show the item if all conditions hold.
    #[must_use]
    pub fn show(conditions: impl IntoIterator<Item = Condition>) -> Self {
        Self {
            show: true,
            any: false,
            conditions: conditions.into_iter().collect(),
        }
    }

    /// Hide the item if all conditions hold.
    #[must_use]
    pub fn hide(conditions: impl IntoIterator<Item = Condition>) -> Self {
        Self {
            show: false,
            ..Self::show(conditions)
        }
    }

    /// Match if at least one condition holds.
    #[must_use]
    pub fn match_any(mut self) -> Self {
        self.any = true;
        self
    }
}

/// A predicate for [Visibility].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Condition {
    /// Compare a declared dashboard variable to a value.
    Variable {
        /// Variable name without the dollar sign.
        name: String,
        /// How to compare the value.
        operator: Operator,
        /// Value or regular expression.
        value: String,
    },
    /// Match the presence or absence of query results on an auto-grid tile.
    HasData(bool),
}

impl Condition {
    /// Compare a variable by name.
    #[must_use]
    pub fn variable(name: impl Into<String>, operator: Operator, value: impl Into<String>) -> Self {
        Self::Variable {
            name: name.into(),
            operator,
            value: value.into(),
        }
    }
}

/// A comparison in a variable visibility condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    /// The values are equal.
    Equals,
    /// The values differ.
    NotEquals,
    /// The variable matches a regular expression.
    Matches,
    /// The variable does not match a regular expression.
    NotMatches,
}
