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

//! Release benchmark. Compare the measured column across builds.
//! Run with cargo test --release -p panelist --test performance -- --ignored --nocapture.
//! Synthetic inputs must serialize and match direct serde output.
#![allow(clippy::print_stdout, clippy::unwrap_used)]

use panelist::DashboardSet;
use panelist::prelude::*;
use std::hint::black_box;
use std::time::Instant;

fn time(n: usize, mut run: impl FnMut()) -> f64 {
    let start = Instant::now();
    for _ in 0..n {
        run();
    }
    start.elapsed().as_secs_f64() * 1e6 / n as f64
}

fn compare(key: &str, n: usize, mut run: impl FnMut(), mut other: impl FnMut()) {
    let mut a = [0.0_f64; 11];
    let mut b = a;
    run();
    other();
    for i in 0..11 {
        if i % 2 == 0 {
            a[i] = time(n, &mut run);
            b[i] = time(n, &mut other);
        } else {
            b[i] = time(n, &mut other);
            a[i] = time(n, &mut run);
        }
    }
    a.sort_by(f64::total_cmp);
    b.sort_by(f64::total_cmp);
    println!(
        "{key} | measured {:.2} us | reference {:.2} us | {n} repetitions x 11 batches",
        a[5], b[5]
    );
}

#[test]
#[ignore = "manual release benchmark"]
fn rendering() {
    for count in [10, 100, 1000] {
        let d = Dashboard::new("bench")
            .uid("bench")
            .datasource(prometheus("default"))
            .panel_ids(PanelIds::Stable)
            .panels((0..count).map(|i| {
                Timeseries::new(format!("Requests for service #{i}"))
                    .width(12)
                    .query(
                        PrometheusQuery::new(
                            "sum by (job) (rate(http_requests_total[$__rate_interval]))",
                        )
                        .legend_format("{{job}}"),
                    )
                    .query(
                        PrometheusQuery::new(
                            "sum by (job) (rate(http_errors_total[$__rate_interval]))",
                        )
                        .legend_format("{{job}} errors"),
                    )
            }));
        let compact = d.to_json().unwrap();
        let pretty = d.to_json_pretty().unwrap();
        assert_eq!(compact, serde_json::to_string(&d).unwrap());
        assert_eq!(pretty, serde_json::to_string_pretty(&d).unwrap());
        println!(
            "{} panels: compact={} pretty={}",
            count,
            compact.len(),
            pretty.len()
        );
        compare(
            "compact",
            3000 / count,
            || {
                black_box(black_box(&d).to_json().unwrap());
            },
            || {
                black_box(serde_json::to_string(black_box(&d)).unwrap());
            },
        );
        let resource = d.clone().format(GrafanaFormat::V2);
        assert_eq!(
            resource.to_json().unwrap(),
            serde_json::to_string(&resource).unwrap()
        );
        compare(
            "V2 compact",
            3000 / count,
            || {
                black_box(black_box(&resource).to_json().unwrap());
            },
            || {
                black_box(serde_json::to_string(black_box(&resource)).unwrap());
            },
        );
        compare(
            "pretty",
            3000 / count,
            || {
                black_box(black_box(&d).to_json_pretty().unwrap());
            },
            || {
                black_box(serde_json::to_string_pretty(black_box(&d)).unwrap());
            },
        );
    }
    let mut panel = Timeseries::new("Heavy");
    for i in 0..50 {
        panel = panel.query(PrometheusQuery::new(format!("metric_{i}")));
    }
    let heavy = Dashboard::new("Heavy").panels((0..100).map(|_| panel.clone()));
    compare(
        "100 panels with 50 queries",
        3,
        || {
            black_box(black_box(&heavy).resolve().unwrap());
        },
        || {
            black_box(black_box(&heavy).to_json().unwrap());
        },
    );
    for count in [100, 1000, 5000] {
        let d: DashboardSet = (0..count)
            .map(|i| Dashboard::new("bench").uid(format!("service-{i:06}")))
            .collect();
        let dir = tempfile::tempdir().unwrap();
        d.write_dir(dir.path()).unwrap();
        compare(
            &format!("{count} files - check_dir vs render"),
            1,
            || {
                black_box(&d).check_dir(dir.path()).unwrap();
            },
            || {
                black_box(black_box(&d).render().unwrap());
            },
        );
    }
}
