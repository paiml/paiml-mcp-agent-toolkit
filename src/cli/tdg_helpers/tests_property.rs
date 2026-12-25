#![cfg_attr(coverage_nightly, coverage(off))]

use crate::models::tdg::{TDGHotspot, TDGSummary};
use proptest::prelude::*;

prop_compose! {
    fn arb_hotspot()(
        path in "[a-z]{1,20}/[a-z]{1,20}\\.rs",
        score in 0.0..10.0f64,
        factor in "[a-z]{3,15}",
        hours in 0.0..100.0f64
    ) -> TDGHotspot {
        TDGHotspot {
            path,
            tdg_score: score,
            primary_factor: factor,
            estimated_hours: hours,
        }
    }
}

prop_compose! {
    fn arb_summary()(
        total_files in 0usize..1000,
        critical_files in 0usize..100,
        warning_files in 0usize..200,
        average_tdg in 0.0..5.0f64,
        p95_tdg in 0.0..8.0f64,
        p99_tdg in 0.0..10.0f64,
        estimated_debt_hours in 0.0..1000.0f64
    ) -> TDGSummary {
        TDGSummary {
            total_files,
            critical_files,
            warning_files,
            average_tdg,
            p95_tdg,
            p99_tdg,
            estimated_debt_hours,
            hotspots: vec![],
        }
    }
}
