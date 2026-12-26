//! Sovereign `aprender-present-widgets` Brick cockpit for the 3D showcase
//! sidebar & KPI header (#2663).
//!
//! Instantiates real `presentar_widgets` Bricks (`Slider`, `TextInput`,
//! `Button`, `DataCard`) backed by `presentar_core::Brick` so all interactive
//! controls are governed by Presentar's Brick Architecture in pure Rust.

#![forbid(unsafe_code)]

use crate::models::{FilterState, NodeInsightWasm, ShowcaseInsights};
use presentar_core::Brick;
use presentar_widgets::{Button, DataCard, Slider, TextInput};

/// Presentar Brick registry backing the showcase cockpit UI.
pub struct ShowcaseWidgets {
    max_churn: f32,
    max_satd: f32,
    max_loc: f32,
    max_cyc: f32,
    pub tdg_slider: Slider,
    pub churn_slider: Slider,
    pub satd_slider: Slider,
    pub dup_slider: Slider,
    pub loc_slider: Slider,
    pub cyc_slider: Slider,
    pub pr_slider: Slider,
    pub rag_input: TextInput,
    pub btn_query: Button,
    pub btn_tour: Button,
    pub btn_export_mp4: Button,
    pub btn_clear: Button,
    pub inspector_card: DataCard,
}

impl ShowcaseWidgets {
    /// Construct the full Presentar widget tree initialized from `insights`.
    #[must_use]
    pub fn from_insights(insights: &ShowcaseInsights) -> Self {
        let max_churn = insights
            .nodes_insights
            .iter()
            .map(|n| n.churn)
            .max()
            .unwrap_or(10)
            .max(10) as f32;
        let max_satd = insights
            .nodes_insights
            .iter()
            .map(|n| n.satd)
            .max()
            .unwrap_or(5)
            .max(5) as f32;
        let max_loc = insights
            .nodes_insights
            .iter()
            .map(|n| n.loc)
            .max()
            .unwrap_or(200)
            .max(200) as f32;
        let max_cyc = insights
            .nodes_insights
            .iter()
            .map(|n| n.complexity)
            .max()
            .unwrap_or(20)
            .max(20) as f32;

        Self {
            max_churn,
            max_satd,
            max_loc,
            max_cyc,
            tdg_slider: Slider::new().min(0.0).max(4.0).step(1.0).value(0.0),
            churn_slider: Slider::new().min(0.0).max(max_churn).step(1.0).value(0.0),
            satd_slider: Slider::new().min(0.0).max(max_satd).step(1.0).value(0.0),
            dup_slider: Slider::new().min(0.0).max(100.0).step(1.0).value(0.0),
            loc_slider: Slider::new().min(0.0).max(max_loc).step(25.0).value(0.0),
            cyc_slider: Slider::new().min(0.0).max(max_cyc).step(1.0).value(0.0),
            pr_slider: Slider::new().min(0.0).max(100.0).step(1.0).value(0.0),
            rag_input: TextInput::new()
                .placeholder("Real-time pmat query (e.g. satd, lean, contract, cli)..."),
            btn_query: Button::new("Query"),
            btn_tour: Button::new("Play 60s 3D Tour"),
            btn_export_mp4: Button::new("Export 1080p60 MP4"),
            btn_clear: Button::new("Clear Filters"),
            inspector_card: DataCard::new("Select a 3D node or hotspot below"),
        }
    }

    /// The highest value of a slider of the page, so that it can hide every file but the top one.
    #[must_use]
    pub fn slider_max(&self, name: &str) -> f32 {
        let known = [
            ("tdg", 4.0),
            ("churn", self.max_churn),
            ("satd", self.max_satd),
            ("loc", (self.max_loc / 25.0).ceil() * 25.0),
            ("cyc", self.max_cyc),
        ];
        let found = known.iter().find(|(slider, _)| *slider == name);
        found.map_or(100.0, |(_, max)| *max)
    }

    /// Synchronize Presentar widget values from the active `FilterState`.
    pub fn sync_from_filter(&mut self, filter: &FilterState) {
        self.tdg_slider = Slider::new()
            .min(0.0)
            .max(4.0)
            .step(1.0)
            .value(f32::from(filter.min_debt_rank));
        self.churn_slider = Slider::new()
            .min(0.0)
            .max(self.max_churn)
            .step(1.0)
            .value(filter.min_churn as f32);
        self.satd_slider = Slider::new()
            .min(0.0)
            .max(self.max_satd)
            .step(1.0)
            .value(filter.min_satd as f32);
        self.dup_slider = Slider::new()
            .min(0.0)
            .max(100.0)
            .step(1.0)
            .value(filter.min_dup);
        self.loc_slider = Slider::new()
            .min(0.0)
            .max(self.max_loc)
            .step(25.0)
            .value(filter.min_loc as f32);
        self.cyc_slider = Slider::new()
            .min(0.0)
            .max(self.max_cyc)
            .step(1.0)
            .value(filter.min_cyc as f32);
        self.pr_slider = Slider::new()
            .min(0.0)
            .max(100.0)
            .step(1.0)
            .value(filter.min_pr * 100.0);
    }

    /// Update the Presentar `DataCard` brick for the selected node.
    pub fn set_inspector_node(&mut self, node: &NodeInsightWasm) {
        self.inspector_card = DataCard::new(&node.path)
            .description(&node.action_title)
            .metadata_entry(
                "grade",
                format!("{} ({:.0})", node.tdg_grade, node.tdg_score),
            )
            .metadata_entry("loc", node.loc.to_string())
            .metadata_entry("complexity", node.complexity.to_string());
    }

    /// Verify every Presentar Brick in the cockpit (`PROBAR-SPEC-009`).
    #[must_use]
    pub fn verify_all_bricks(&self) -> (usize, usize) {
        let bricks: [&dyn Brick; 13] = [
            &self.tdg_slider,
            &self.churn_slider,
            &self.satd_slider,
            &self.dup_slider,
            &self.loc_slider,
            &self.cyc_slider,
            &self.pr_slider,
            &self.rag_input,
            &self.btn_query,
            &self.btn_tour,
            &self.btn_export_mp4,
            &self.btn_clear,
            &self.inspector_card,
        ];
        let passed = bricks.iter().filter(|b| b.verify().is_valid()).count();
        (passed, bricks.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_presentar_widgets_bricks_all_valid() {
        let ins = ShowcaseInsights {
            nodes_insights: vec![NodeInsightWasm {
                id: 0,
                path: "src/lib.rs".to_string(),
                tdg_grade: "A".to_string(),
                tdg_score: 96.0,
                loc: 320,
                complexity: 12,
                churn: 18,
                satd: 2,
                action_title: "Healthy root".to_string(),
                ..NodeInsightWasm::default()
            }],
            ..ShowcaseInsights::default()
        };
        let mut widgets = ShowcaseWidgets::from_insights(&ins);
        let (passed, total) = widgets.verify_all_bricks();
        assert_eq!(total, 13);
        assert_eq!(passed, 13, "all 13 Presentar Bricks must verify cleanly");

        let mut f = FilterState::initial(18);
        f.min_debt_rank = 2;
        f.min_loc = 200;
        widgets.sync_from_filter(&f);
        widgets.set_inspector_node(&ins.nodes_insights[0]);
        assert_eq!(widgets.verify_all_bricks(), (13, 13));
    }
}
