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

use panelist::prelude::*;
use serde_json::json;

#[test]
fn nested_objects_are_stable_even_in_collapsed_rows() -> panelist::Result<()> {
    let extra = json!([{"z": 1, "a": {"d": 2, "c": 3}}, "second"]);
    let dashboard = Dashboard::new("Objects")
        .extra("plugin", extra.clone())
        .row(
            Row::new("Group").collapsed(true).panel(
                Timeseries::new("Query")
                    .option("plugin", extra.clone())
                    .extra("plugin", extra.clone())
                    .query(RawQuery::new().extra("plugin", extra)),
            ),
        );
    for target in [GrafanaTarget::V11_5, GrafanaTarget::V13] {
        let d = dashboard.clone().target(target);
        let compact = d.to_json()?;
        assert_eq!(
            compact
                .matches(r#""plugin":[{"a":{"c":3,"d":2},"z":1},"second"]"#)
                .count(),
            4
        );
        assert!(compact.starts_with(r#"{"id":null,"title":"Objects""#));
        assert_eq!(compact, serde_json::to_string(&d)?);
    }
    Ok(())
}
