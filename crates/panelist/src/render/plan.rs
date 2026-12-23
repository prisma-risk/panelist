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

use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::{Path, PathBuf},
};

use super::{DashboardSet, RenderError, read_existing, write::Prepared};
use crate::PanelIds;

/// A sorted, read-only preview. Formatting it gives a line-oriented review.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DirectoryPlan(Vec<DirectoryChange>);

/// An operation on a dashboard file. Rename suggestions are advisory only.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DirectoryChange {
    /// Write a missing file.
    Create(PathBuf),
    /// Update existing bytes.
    Replace {
        /// File to replace.
        path: PathBuf,
        /// Human-readable review notes. Byte comparison remains authoritative.
        details: Vec<String>,
    },
    /// A unique create/delete pair with identical parsed content except UID.
    RenameCandidate {
        /// Old file that would be pruned.
        from: PathBuf,
        /// New file that would be written.
        to: PathBuf,
    },
    /// Prune an orphan.
    Delete(PathBuf),
}

impl DirectoryPlan {
    /// Changes ordered by destination path, using the old path for deletions.
    #[must_use]
    pub fn changes(&self) -> &[DirectoryChange] {
        &self.0
    }

    /// Whether no files would change.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for DirectoryPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for change in &self.0 {
            match change {
                DirectoryChange::Create(path) => writeln!(f, "create {}", path.display())?,
                DirectoryChange::Delete(path) => writeln!(f, "delete {}", path.display())?,
                DirectoryChange::RenameCandidate { from, to } => {
                    writeln!(f, "rename candidate {} -> {}", from.display(), to.display())?
                }
                DirectoryChange::Replace { path, details } => {
                    writeln!(f, "replace {}", path.display())?;
                    for detail in details {
                        writeln!(f, "  {detail}")?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn signature(path: &Path, bytes: &[u8]) -> Option<String> {
    let Value::Object(object) = serde_json::from_slice(bytes).ok()? else {
        return None;
    };
    let mut value = Value::Object(object);
    let uid = if is_v2(&value) {
        value["metadata"].as_object_mut()?.remove("name")?
    } else {
        value.get("panels")?.as_array()?;
        value.as_object_mut()?.remove("uid")?
    };
    if uid.as_str()? != path.file_stem()?.to_str()? {
        return None;
    }
    value.sort_all_objects();
    Some(value.to_string())
}

pub(super) fn describe(
    set: &DashboardSet,
    prep: Prepared<'_>,
) -> Result<DirectoryPlan, RenderError> {
    let stable: BTreeSet<_> = set
        .dashboards
        .iter()
        .filter(|d| d.panel_ids == PanelIds::Stable)
        .filter_map(|d| d.uid.as_deref())
        .collect();
    let mut changes = BTreeMap::new();
    let mut created = BTreeMap::<String, Vec<&PathBuf>>::new();
    let mut deleted = BTreeMap::<String, Vec<&PathBuf>>::new();
    for (path, previous) in &prep.changes {
        let bytes = prep.contents(path).as_bytes();
        let change = if let Some(old) = previous {
            let ids = path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|uid| stable.contains(uid));
            DirectoryChange::Replace {
                path: path.clone(),
                details: review(old, bytes, ids),
            }
        } else {
            if !prep.obsolete.is_empty()
                && let Some(key) = signature(path, bytes)
            {
                created.entry(key).or_default().push(path);
            }
            DirectoryChange::Create(path.clone())
        };
        changes.insert(path, change);
    }
    for path in &prep.obsolete {
        changes.insert(path, DirectoryChange::Delete(path.clone()));
        if !created.is_empty()
            && let Some(old) = read_existing(path)?
            && let Some(key) = signature(path, &old)
            && created.contains_key(&key)
        {
            deleted.entry(key).or_default().push(path);
        }
    }
    for (key, old) in deleted {
        if let ([from], [to]) = (old.as_slice(), created[&key].as_slice()) {
            changes.remove(*from);
            changes.insert(
                *to,
                DirectoryChange::RenameCandidate {
                    from: (*from).clone(),
                    to: (*to).clone(),
                },
            );
        }
    }
    Ok(DirectoryPlan(changes.into_values().collect()))
}

fn review(before: &[u8], after: &[u8], stable: bool) -> Vec<String> {
    let (Ok(mut old), Ok(mut new)) = (
        serde_json::from_slice::<Value>(before),
        serde_json::from_slice::<Value>(after),
    ) else {
        return vec!["could not compare JSON".into()];
    };
    if old == new {
        return vec!["formatting only".into()];
    }
    match (is_v2(&old), is_v2(&new)) {
        (true, true) => return review_v2(old, new, stable),
        (true, false) | (false, true) if old["panels"].is_array() || new["panels"].is_array() => {
            return vec!["dashboard format changed".into()];
        }
        (false, true) => return vec!["existing JSON is not a V2 resource".into()],
        _ => {}
    }
    let mut notes = Vec::new();
    if !old.is_object() || !old["panels"].is_array() {
        return vec!["existing JSON is not a Classic dashboard".into()];
    }
    let a = old["panels"].take();
    let b = new["panels"].take();
    if old != new {
        notes.push("dashboard settings changed".into());
    }
    if a == b {
        return notes;
    }
    let (Some(left), Some(right)) = (index(&a), index(&b)) else {
        notes.push("panel IDs missing or ambiguous, inspect the JSON diff".into());
        return notes;
    };
    let initial = notes.len();
    for id in left
        .keys()
        .chain(right.keys())
        .copied()
        .collect::<BTreeSet<_>>()
    {
        let previous = left.get(&id);
        let next = right.get(&id);
        if previous == next {
            continue;
        }
        if stable && let (Some(old), Some(new)) = (previous, next) {
            let mut fields = Vec::new();
            for (key, label) in [
                ("gridPos", "moved or resized"),
                ("datasource", "datasource changed"),
                ("title", "title changed"),
                ("fieldConfig", "field settings changed"),
                ("transformations", "transformations changed"),
            ] {
                if old[key] != new[key] {
                    fields.push(label.to_owned());
                }
            }
            if old["targets"] != new["targets"] {
                fields.extend(query_changes(old, new));
            }
            if fields.is_empty() {
                fields.push("settings changed".into());
            }
            notes.push(format!(
                "panel {id} {} — {}",
                new["title"],
                fields.join(", ")
            ));
        } else {
            if let Some(old) = previous {
                notes.push(format!("remove panel {id} {}", old["title"]));
            }
            if let Some(new) = next {
                notes.push(format!("add panel {id} {}", new["title"]));
            }
        }
    }
    if notes.len() == initial {
        notes.push("panel order or row membership changed".into());
    }
    notes
}

fn is_v2(value: &Value) -> bool {
    value["kind"] == "Dashboard"
        && value["apiVersion"] == crate::target::V2_API_VERSION
        && value["spec"]["elements"].is_object()
        && value["spec"]["layout"].is_object()
}

fn review_v2(mut old: Value, mut new: Value, stable: bool) -> Vec<String> {
    let mut notes = Vec::new();
    if old["spec"]["layout"].take() != new["spec"]["layout"].take() {
        notes.push("dashboard layout changed".into());
    }
    let (a, b) = (
        old["spec"]["elements"].take(),
        new["spec"]["elements"].take(),
    );
    if old != new {
        notes.push("dashboard settings changed".into());
    }
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else {
        return notes;
    };
    for name in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
        let (left, right) = (a.get(name), b.get(name));
        if left == right {
            continue;
        }
        if stable && let (Some(x), Some(y)) = (left, right) {
            let (x, y) = (&x["spec"], &y["spec"]);
            let mut fields = Vec::new();
            for (key, label) in [
                ("title", "title changed"),
                ("vizConfig", "visualization changed"),
                ("data", "queries or transformations changed"),
            ] {
                if x[key] != y[key] {
                    fields.push(label);
                }
            }
            if fields.is_empty() {
                fields.push("settings changed");
            }
            notes.push(format!(
                "element {name} {} — {}",
                y["title"],
                fields.join(", ")
            ));
        } else {
            if let Some(x) = left {
                notes.push(format!("remove element {name} {}", x["spec"]["title"]));
            }
            if let Some(y) = right {
                notes.push(format!("add element {name} {}", y["spec"]["title"]));
            }
        }
    }
    notes
}

fn index(panels: &Value) -> Option<BTreeMap<u64, &Value>> {
    fn visit<'a>(list: &'a Value, items: &mut BTreeMap<u64, &'a Value>) -> Option<()> {
        for panel in list.as_array()? {
            if items.insert(panel["id"].as_u64()?, panel).is_some() {
                return None;
            }
            if let Some(children) = panel.get("panels") {
                visit(children, items)?;
            }
        }
        Some(())
    }
    let mut items = BTreeMap::new();
    visit(panels, &mut items)?;
    Some(items)
}

fn query_changes(old: &Value, new: &Value) -> Vec<String> {
    fn targets(p: &Value) -> BTreeMap<&str, &Value> {
        p["targets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|q| Some((q["refId"].as_str()?, q)))
            .collect()
    }
    let (a, b) = (targets(old), targets(new));
    let mut notes = Vec::new();
    for id in a.keys().chain(b.keys()).copied().collect::<BTreeSet<_>>() {
        match (a.get(id), b.get(id)) {
            (Some(x), Some(y)) if x != y => {
                if x["datasource"] != y["datasource"] {
                    notes.push(format!("query {id} datasource changed"));
                }
                if x["expr"] != y["expr"] {
                    notes.push(format!("query {id} expression changed"));
                } else if x["datasource"] == y["datasource"] {
                    notes.push(format!("query {id} options changed"));
                }
            }
            (Some(_), None) => notes.push(format!("query {id} removed")),
            (None, Some(_)) => notes.push(format!("query {id} added")),
            _ => {}
        }
    }
    if notes.is_empty() {
        notes.push("targets changed".into());
    }
    notes
}
