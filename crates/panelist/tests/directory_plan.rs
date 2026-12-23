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

use panelist::{DashboardSet, prelude::*, render::DirectoryChange};
use std::fs;
type Test = Result<(), Box<dyn std::error::Error>>;

fn set(uid: &str) -> DashboardSet {
    DashboardSet::new().dashboard(Dashboard::new("Service").uid(uid))
}

#[test]
fn preflight_prevents_partial_replacement_and_pruning() -> Test {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    fs::write(p.join("old.json"), "keep")?;
    fs::write(p.join("a.json"), "before")?;
    fs::create_dir(p.join("new.json"))?;
    let d = set("a").dashboard(Dashboard::new("New").uid("new"));
    assert!(d.plan_dir(p).is_err());
    assert!(d.write_dir(p).is_err());
    assert_eq!(fs::read_to_string(p.join("old.json"))?, "keep");
    assert_eq!(fs::read_to_string(p.join("a.json"))?, "before");
    assert_eq!(fs::read_dir(p)?.count(), 3);
    Ok(())
}

#[test]
fn plan_is_read_only_and_shared_writes_keep_orphans() -> Test {
    let dir = tempfile::tempdir()?;
    let p = dir.path().join("nested");
    assert!(matches!(
        set("one").plan_dir(&p)?.changes(),
        [DirectoryChange::Create(_)]
    ));
    assert!(!p.exists());
    set("one").write_dir(&p)?;
    fs::write(p.join(".two.json.tmp"), "other writer")?;
    let d = set("two");
    assert!(
        matches!(d.plan_dir(&p)?.changes(),[DirectoryChange::RenameCandidate{from,to}] if from.ends_with("one.json") && to.ends_with("two.json"))
    );
    d.write_dir_keep_orphans(&p)?;
    assert_eq!(fs::read_to_string(p.join(".two.json.tmp"))?, "other writer");
    assert!(matches!(
        d.plan_dir(&p)?.changes(),
        [DirectoryChange::Delete(_)]
    ));
    assert!(d.check_dir(&p).is_err());
    d.write_dir(&p)?;
    d.check_dir(&p)?;
    assert!(d.plan_dir(&p)?.is_empty());
    assert_eq!(fs::read_dir(&p)?.count(), 2);
    Ok(())
}

#[test]
fn ambiguous_matches_stay_separate_and_case_renames_keep_the_new_file() -> Test {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    set("ops").write_dir(p)?;
    let ambiguous = set("first")
        .dashboard(Dashboard::new("Service").uid("second"))
        .plan_dir(p)?;
    assert_eq!(ambiguous.changes().len(), 3);
    assert!(!ambiguous.to_string().contains("rename"));
    let new = set("Ops");
    assert!(matches!(
        new.plan_dir(p)?.changes(),
        [DirectoryChange::RenameCandidate { .. }]
    ));
    new.write_dir(p)?;
    new.check_dir(p)?;
    assert_eq!(fs::read_dir(p)?.count(), 1);
    Ok(())
}

#[test]
fn compare_stable_nested_panels_and_use_conservative_positional_diffs() -> Test {
    let d = |mode, x, expr, ds| {
        DashboardSet::new().dashboard(
            Dashboard::new("Metrics")
                .uid("metrics")
                .panel_ids(mode)
                .row(
                    Row::new("Hidden").collapsed(true).panel(
                        Timeseries::new("Rates")
                            .key("rates")
                            .grid_pos(GridPos::new(x, 2, 6, 6))
                            .query(PrometheusQuery::new(expr).datasource(prometheus(ds))),
                    ),
                ),
        )
    };
    let dir = tempfile::tempdir()?;
    for mode in [PanelIds::Stable, PanelIds::Positional] {
        d(mode, 0, "a", "prod").write_dir(dir.path())?;
        let plan = d(mode, 6, "b", "test").plan_dir(dir.path())?.to_string();
        if mode == PanelIds::Stable {
            for detail in [
                "moved or resized",
                "query A datasource changed",
                "query A expression changed",
            ] {
                assert!(plan.contains(detail), "{plan}");
            }
        } else {
            assert!(plan.contains("remove panel") && plan.contains("add panel"));
            assert!(!plan.contains("moved"));
        }
    }
    Ok(())
}

#[test]
fn byte_drift_and_invalid_json_remain_reviewable() -> Test {
    let dir = tempfile::tempdir()?;
    let d = set("one");
    let path = dir.path().join("one.json");
    for old in ["false", "null", "not JSON", "{}"] {
        fs::write(&path, old)?;
        assert!(matches!(
            d.plan_dir(dir.path())?.changes(),
            [DirectoryChange::Replace { .. }]
        ));
    }
    fs::write(&path, d.render()?["one.json"].trim())?;
    assert!(
        d.plan_dir(dir.path())?
            .to_string()
            .contains("formatting only")
    );
    Ok(())
}

#[test]
#[cfg(unix)]
fn preflight_rejects_nonregular_targets_without_reading_through_them() -> Test {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    let d = set("new");
    fs::write(p.join("old.json"), &d.render()?["new.json"])?;
    std::os::unix::fs::symlink("old.json", p.join("new.json"))?;
    assert!(d.plan_dir(p).is_err());
    assert!(d.check_dir(p).is_err());
    assert!(d.write_dir(p).is_err());
    assert!(p.join("old.json").is_file());
    assert!(p.join("new.json").is_symlink());
    Ok(())
}
