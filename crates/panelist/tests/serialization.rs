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

use panelist::{Dashboard, Error, Text};

#[test]
fn helpers_preserve_structured_errors_and_serde_bytes() -> panelist::Result<()> {
    let bad = Dashboard::new("");
    for result in [bad.to_json(), bad.to_json_pretty()] {
        assert!(matches!(result, Err(Error::Validation(_))));
    }
    let good = Dashboard::new("Example").panel(Text::new("Hello"));
    assert_eq!(good.to_json()?, serde_json::to_string(&good)?);
    assert_eq!(good.to_json_pretty()?, serde_json::to_string_pretty(&good)?);
    Ok(())
}

#[test]
fn refs_follow_data_panels_across_rows() -> panelist::Result<()> {
    use panelist::{PrometheusQuery, Row, Timeseries};
    let d = Dashboard::new("Rows")
        .panel(Text::new("No targets"))
        .row(
            Row::new("Group").collapsed(true).panel(
                Timeseries::new("Middle")
                    .query(PrometheusQuery::new("up"))
                    .query(PrometheusQuery::new("down").ref_id("A")),
            ),
        )
        .panel(Timeseries::new("Last").query(PrometheusQuery::new("other").ref_id("Z")));
    let resolved = d.resolve()?;
    let ids: Vec<_> = resolved
        .panels()
        .map(|p| p.queries().iter().map(|q| q.ref_id()).collect::<Vec<_>>())
        .collect();
    assert_eq!(ids, [vec![], vec!["B", "A"], vec!["Z"]]);
    Ok(())
}
