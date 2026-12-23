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

use panelist::ValidationError;
use panelist::prelude::*;

#[test]
fn metric_modifiers_and_literals_use_an_explicit_name_matcher() {
    for name in [
        "on",
        "BOOL",
        "gRoUp_LeFt",
        "group_right",
        "ignoring",
        "NaN",
        "iNF",
    ] {
        let metric = Selector::metric(name);
        assert_eq!(metric.to_string(), format!("{{__name__=\"{name}\"}}"));
        assert_eq!(
            metric.eq("job", "api").range("5m").to_string(),
            format!("{{__name__=\"{name}\",job=\"api\"}}[5m]")
        );
    }
    assert_eq!(Selector::metric("online").to_string(), "online");
}

#[test]
fn data_link_parameters_precede_fragments() -> panelist::Result<()> {
    for (url, prefix) in [
        ("/d/b#part?x", "/d/b?"),
        ("/d/b?q=1#part?x", "/d/b?q=1&"),
        ("/d/b?#part?x", "/d/b?"),
    ] {
        let d = Dashboard::new("Link").panel(
            Stat::new("Panel").link(DataLink::new("Go", url).keep_time(true).include_vars(true)),
        );
        assert!(d.to_json()?.contains(&format!(
            "{prefix}$__url_time_range&$__all_variables#part?x"
        )));
    }
    Ok(())
}

#[test]
fn reports_first_unrepresentable_position_including_row_headers() {
    let full = Dashboard::new("Tall").panel(Stat::new("First").width(24).height(u16::MAX));
    let end = full.clone().panel(Stat::new("Last").width(24).height(1));
    assert!(end.validate().is_ok());
    for d in [
        end.clone().panel(Stat::new("Overflow")),
        end.row(Row::new("Overflow")),
        full.row(
            Row::new("Header")
                .collapsed(true)
                .panel(Stat::new("Overflow")),
        ),
        Dashboard::new("Pinned")
            .panel(Stat::new("Pin").grid_pos(GridPos::new(0, u16::MAX, 24, 1)))
            .panel(Stat::new("Overflow")),
    ] {
        assert!(
            matches!(d.resolve(), Err(panelist::ValidationErrors(errors)) if matches!(errors.as_slice(), [ValidationError::LayoutOverflow{title,y:65536}] if title == "Overflow"))
        );
    }
}
