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

fn main() {
    let _ = dashboard! {
        title: "Keyed tables";
        keyed_table "No key" {
            column "RPS" => promql!("sum by (route) (rate(requests_total[5m]))");
        }
        keyed_table "Routes" by "route" {
            key_nam: "Route";
            column "RPS" => promql!("sum by (route) (rate(requests_total[5m]))") {
                unti: reqps;
            }
            trend lst "Trend" => promql!("sum by (route) (rate(requests_total[5m]))");
        }
    };
}
