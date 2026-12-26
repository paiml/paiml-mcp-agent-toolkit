//! Pure-Rust data models, color mapping, and filter predicates for the 3D
//! codebase showcase WASM cockpit (#2663).

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Palette for Louvain community coloring.
pub const COMM_COLORS: [&str; 6] = [
    "#38bdf8", "#34d399", "#f59e0b", "#a78bfa", "#f472b6", "#fb7185",
];

/// Six guided tour chapters (10s each at 60fps = 60s total).
pub const CHAPTER_NAMES: [&str; 6] = [
    "1/6 Overview & Risk Map",
    "2/6 Top Risk Hotspot Fly-To",
    "3/6 Blast Radius & Callers",
    "4/6 File Grade Sweep",
    "5/6 Architectural Spine",
    "6/6 Action Queue & Receipt",
];

/// TDG slider step labels and minimum debt rank (0=All, 4=F Only).
pub const TDG_STEPS: [(&str, u8); 5] = [
    ("All (A-F)", 0),
    ("B-F", 1),
    ("C-F", 2),
    ("D-F", 3),
    ("F Only", 4),
];

/// Per-node insight deserialized from `showcase-insights.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NodeInsightWasm {
    pub id: usize,
    pub path: String,
    #[serde(default)]
    pub short_name: String,
    #[serde(default)]
    pub tdg_grade: String,
    #[serde(default)]
    pub tdg_score: f32,
    #[serde(default)]
    pub tdg_ascii: u8,
    #[serde(default)]
    pub loc: u32,
    #[serde(default)]
    pub complexity: u32,
    #[serde(default)]
    pub satd: u32,
    #[serde(default)]
    pub churn: u32,
    #[serde(default)]
    pub dup_pct: f32,
    #[serde(default)]
    pub fan_in: u32,
    #[serde(default)]
    pub fan_out: u32,
    #[serde(default)]
    pub pagerank: f32,
    #[serde(default)]
    pub community: u16,
    #[serde(default)]
    pub risk_score: f32,
    #[serde(default)]
    pub pos: [f32; 3],
    #[serde(default)]
    pub action_title: String,
    #[serde(default)]
    pub action_cmd: String,
    #[serde(default)]
    pub symbols: Vec<String>,
    #[serde(default)]
    pub contract_bound: bool,
    #[serde(default)]
    pub lean_proven: bool,
    #[serde(default)]
    pub contracts: Vec<String>,
}

/// Top-level `showcase-insights.json` payload.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ShowcaseInsights {
    #[serde(default)]
    pub target_name: String,
    #[serde(default)]
    pub total_files: usize,
    #[serde(default)]
    pub total_repo_files: usize,
    #[serde(default)]
    pub total_edges: usize,
    #[serde(default)]
    pub edge_count: usize,
    #[serde(default)]
    pub community_count: usize,
    #[serde(default)]
    pub debt_hotspot_count: usize,
    #[serde(default)]
    pub contract_bound_count: usize,
    #[serde(default)]
    pub lean_proven_count: usize,
    #[serde(default)]
    pub nodes_insights: Vec<NodeInsightWasm>,
    #[serde(default)]
    pub top_actions: Vec<usize>,
    #[serde(default)]
    pub edges: Vec<[u32; 2]>,
}

/// Active multi-dimensional filter state for the 3D showcase.
#[derive(Debug, Clone, Default)]
pub struct FilterState {
    pub min_pr: f32,
    pub min_debt_rank: u8,
    pub min_churn: u32,
    pub min_satd: u32,
    pub min_dup: f32,
    pub min_loc: u32,
    pub min_cyc: u32,
    pub proof_filter: String,
    pub color_mode: String,
    pub max_repo_churn: u32,
    pub rag_subgraph: Option<HashSet<usize>>,
}

impl FilterState {
    /// Default unfiltered state (all A-F visible, TDG color mode).
    #[must_use]
    pub fn initial(max_repo_churn: u32) -> Self {
        Self {
            proof_filter: "all".to_string(),
            color_mode: "tdg".to_string(),
            max_repo_churn: max_repo_churn.max(10),
            ..Self::default()
        }
    }

    /// True if any numeric, proof, or RAG filter is actively narrowing nodes.
    #[must_use]
    pub fn has_active_filters(&self) -> bool {
        self.min_debt_rank > 0
            || self.min_churn > 0
            || self.min_satd > 0
            || self.min_dup > 0.0
            || self.min_loc > 0
            || self.min_cyc > 0
            || self.min_pr > 0.0
            || (self.proof_filter != "all" && !self.proof_filter.is_empty())
            || self.rag_subgraph.is_some()
    }

    /// Reset all filters back to defaults while preserving `max_repo_churn`.
    pub fn clear(&mut self) {
        self.min_pr = 0.0;
        self.min_debt_rank = 0;
        self.min_churn = 0;
        self.min_satd = 0;
        self.min_dup = 0.0;
        self.min_loc = 0;
        self.min_cyc = 0;
        self.proof_filter = "all".to_string();
        self.rag_subgraph = None;
    }
}

/// The sliders of the page: `churn-slider` shows its value in `churn-val`.
pub const SLIDERS: [&str; 7] = ["tdg", "churn", "satd", "dup", "loc", "cyc", "pr"];

impl FilterState {
    /// The limit that a slider for a count sets, and the unit of that count.
    fn least_count(&mut self, name: &str) -> (&mut u32, &'static str) {
        match name {
            "churn" => (&mut self.min_churn, " commits"),
            "satd" => (&mut self.min_satd, ""),
            "loc" => (&mut self.min_loc, " LOC"),
            _ => (&mut self.min_cyc, ""),
        }
    }

    /// Takes the value of a slider. Gives the text next to it, and the one for screen readers.
    pub fn set_slider(&mut self, name: &str, value: f32) -> (String, String) {
        let number = value.max(0.0) as u32;
        let (text, unit) = match name {
            "tdg" => {
                let step = TDG_STEPS[(number as usize).min(TDG_STEPS.len() - 1)];
                self.min_debt_rank = step.1;
                (step.0.to_string(), "")
            }
            "pr" => {
                self.min_pr = value.max(0.0) / 100.0;
                (format!("{:.3}", self.min_pr), "")
            }
            "dup" => {
                self.min_dup = number as f32;
                (format!("{number}%"), "")
            }
            _ => {
                let (field, unit) = self.least_count(name);
                *field = number;
                (number.to_string(), unit)
            }
        };
        let spoken = format!("{text}{unit}");
        (text, spoken)
    }
}

/// The answer of `/api/query`: the files found, and those together with their neighbours.
#[derive(Debug, Default, Deserialize)]
pub struct QueryAnswer {
    pub matches: Vec<QueryMatch>,
    pub subgraph_nodes: Vec<usize>,
}

#[derive(Debug, Default, Deserialize)]
pub struct QueryMatch {
    pub id: usize,
}

/// `text` for a place in HTML. File names can hold `<` and `&`.
fn escape_html(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;").replace('\'', "&#39;")
}

fn contract_mark(node: &NodeInsightWasm) -> &'static str {
    match (node.lean_proven, node.contract_bound) {
        (true, _) => " [CONTRACT NAMES LEAN]",
        (false, true) => " [CONTRACT]",
        _ => "",
    }
}

/// A file in the list. A click on it selects the file `data-file`.
#[must_use]
pub fn card_html(node: &NodeInsightWasm, selected: bool) -> String {
    format!(
        "<div class='card grade-{}{}' tabindex='0' data-file='{}'>\
         <div class='card-title'>{}</div>\
         <div class='card-meta'>Grade {} ({:.0}) · LOC {} · Cyc {} · Risk {:.1}{}</div></div>",
        escape_html(&node.tdg_grade),
        if selected { " active" } else { "" },
        node.id,
        escape_html(&node.path),
        escape_html(&node.tdg_grade),
        node.tdg_score,
        node.loc,
        node.complexity,
        node.risk_score,
        contract_mark(node),
    )
}

/// Buttons for the files that call the selected one, or that it calls.
fn neighbours_html(title: &str, files: &[&NodeInsightWasm]) -> String {
    let button = |file: &&NodeInsightWasm| {
        let (id, path) = (file.id, escape_html(&file.path));
        format!("<button type='button' class='chip' data-file='{id}'>{path}</button>")
    };
    let buttons: String = files.iter().take(12).map(button).collect();
    let count = files.len();
    format!("<div class='card-meta'>{title}: {count}</div><div class='chip-list'>{buttons}</div>")
}

/// What the page says about the selected file.
#[must_use]
pub fn inspector_html(
    node: &NodeInsightWasm,
    callers: &[&NodeInsightWasm],
    callees: &[&NodeInsightWasm],
) -> String {
    let contracts = match node.contracts.is_empty() {
        true => "none".to_string(),
        false => escape_html(&node.contracts.join(", ")),
    };
    format!(
        "<div class='card-title'>{} ({} {:.0}){}</div>\
         <div class='card-meta'>LOC {} · Cyc {} · Churn {} · SATD {} · Dup {:.1}% · Contracts: {contracts}</div>\
         {}{}\
         <div class='card-action'>{}</div>\
         <div class='cmd-box'><code tabindex='0'>{}</code></div>",
        escape_html(&node.path),
        escape_html(&node.tdg_grade),
        node.tdg_score,
        contract_mark(node),
        node.loc,
        node.complexity,
        node.churn,
        node.satd,
        node.dup_pct,
        neighbours_html("Called by", callers),
        neighbours_html("Calls", callees),
        escape_html(&node.action_title),
        escape_html(&node.action_cmd),
    )
}

/// Debt severity rank for a TDG letter grade (`A=0 .. F=4`).
#[must_use]
pub fn tdg_debt_rank(grade: &str) -> u8 {
    match grade.as_bytes().first().copied().unwrap_or(b'A') {
        b'F' => 4,
        b'D' => 3,
        b'C' => 2,
        b'B' => 1,
        _ => 0,
    }
}

/// Hex color for a TDG letter grade.
#[must_use]
pub fn tdg_color_hex(grade: &str) -> &'static str {
    const TABLE: [(u8, &str); 5] = [
        (b'A', "#34d399"),
        (b'B', "#38bdf8"),
        (b'C', "#f59e0b"),
        (b'D', "#f97316"),
        (b'F', "#ef4444"),
    ];
    let b = grade.as_bytes().first().copied().unwrap_or(b'B');
    TABLE
        .iter()
        .find(|&&(k, _)| k == b)
        .map_or("#38bdf8", |&(_, v)| v)
}

/// Threshold-based traffic-light hex color.
#[must_use]
pub fn tier_color_by_thresholds(val: f32, high: f32, mid: f32, low: f32) -> &'static str {
    if val >= high {
        "#ef4444"
    } else if val >= mid {
        "#f59e0b"
    } else if val > low {
        "#38bdf8"
    } else {
        "#34d399"
    }
}

fn proof_color_hex(ins: &NodeInsightWasm) -> &'static str {
    if ins.lean_proven {
        "#fde047"
    } else if ins.contract_bound {
        "#34d399"
    } else {
        "#475569"
    }
}

/// Compute node fill hex color according to the active `color_mode`.
#[must_use]
pub fn metric_color_hex(filter: &FilterState, ins: &NodeInsightWasm, comm_id: u16) -> &'static str {
    match filter.color_mode.as_str() {
        "community" => COMM_COLORS[(comm_id as usize) % COMM_COLORS.len()],
        "churn" => {
            let max_c = filter.max_repo_churn.max(4) as f32;
            tier_color_by_thresholds(ins.churn as f32, max_c * 0.6, max_c * 0.25, 0.0)
        }
        "satd" => tier_color_by_thresholds(ins.satd as f32, 3.0, 1.0, 0.0),
        "dup" => tier_color_by_thresholds(ins.dup_pct, 20.0, 8.0, 2.0),
        "loc" => tier_color_by_thresholds(ins.loc as f32, 600.0, 300.0, 150.0),
        "complexity" => tier_color_by_thresholds(ins.complexity as f32, 30.0, 15.0, 5.0),
        "proof" => proof_color_hex(ins),
        _ => tdg_color_hex(&ins.tdg_grade),
    }
}

/// True if `ins` matches the active proof filter (`all`, `contract`, `lean`, `unproven`).
#[must_use]
pub fn matches_proof_filter(proof_filter: &str, ins: &NodeInsightWasm) -> bool {
    match proof_filter {
        "contract" => ins.contract_bound,
        "lean" => ins.lean_proven,
        "unproven" => !ins.contract_bound && !ins.lean_proven,
        _ => true,
    }
}

fn passes_numeric_thresholds(filter: &FilterState, ins: &NodeInsightWasm) -> bool {
    tdg_debt_rank(&ins.tdg_grade) >= filter.min_debt_rank
        && ins.pagerank >= filter.min_pr
        && ins.churn >= filter.min_churn
        && ins.satd >= filter.min_satd
        && ins.dup_pct >= filter.min_dup
        && ins.loc >= filter.min_loc
        && ins.complexity >= filter.min_cyc
}

/// True if `ins` passes all active filters in `filter`.
#[must_use]
pub fn is_node_visible(filter: &FilterState, ins: &NodeInsightWasm) -> bool {
    let in_rag = filter
        .rag_subgraph
        .as_ref()
        .map_or(true, |sub| sub.contains(&ins.id));
    in_rag
        && matches_proof_filter(&filter.proof_filter, ins)
        && passes_numeric_thresholds(filter, ins)
}

/// Convert `#rrggbb` hex into normalized `[r, g, b]` floats in `[0.0, 1.0]`.
#[must_use]
pub fn hex_to_rgb01(hex: &str) -> [f32; 3] {
    let h = hex.strip_prefix('#').unwrap_or(hex);
    if h.len() != 6 {
        return [0.22, 0.74, 0.97];
    }
    let v = u32::from_str_radix(h, 16).unwrap_or(0x38bdf8);
    [
        ((v >> 16) & 0xff) as f32 / 255.0,
        ((v >> 8) & 0xff) as f32 / 255.0,
        (v & 0xff) as f32 / 255.0,
    ]
}

/// Axis-aligned bounding-box overlap check for HUD floating labels.
#[must_use]
pub fn rects_overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_node(id: usize, grade: &str, loc: u32, satd: u32, lean: bool) -> NodeInsightWasm {
        NodeInsightWasm {
            id,
            path: format!("src/mod_{id}.rs"),
            tdg_grade: grade.to_string(),
            loc,
            satd,
            churn: 12,
            dup_pct: 10.0,
            complexity: 18,
            pagerank: 0.25,
            community: (id % 6) as u16,
            contract_bound: lean,
            lean_proven: lean,
            ..NodeInsightWasm::default()
        }
    }

    #[test]
    fn test_filter_state_defaults_and_clear() {
        let mut f = FilterState::initial(20);
        assert!(!f.has_active_filters());
        f.min_debt_rank = 2;
        assert!(f.has_active_filters());
        f.clear();
        assert!(!f.has_active_filters());
        assert_eq!(f.proof_filter, "all");
    }

    #[test]
    fn test_tdg_rank_and_colors() {
        assert_eq!(tdg_debt_rank("A"), 0);
        assert_eq!(tdg_debt_rank("B"), 1);
        assert_eq!(tdg_debt_rank("C"), 2);
        assert_eq!(tdg_debt_rank("D"), 3);
        assert_eq!(tdg_debt_rank("F"), 4);
        assert_eq!(tdg_color_hex("F"), "#ef4444");
        assert_eq!(tdg_color_hex("A"), "#34d399");
        assert_eq!(tdg_color_hex("Z"), "#38bdf8");
    }

    #[test]
    fn test_metric_color_modes() {
        let n = sample_node(0, "F", 700, 4, true);
        for mode in [
            "tdg",
            "community",
            "churn",
            "satd",
            "dup",
            "loc",
            "complexity",
            "proof",
        ] {
            let mut f = FilterState::initial(15);
            f.color_mode = mode.to_string();
            let c = metric_color_hex(&f, &n, 1);
            assert!(c.starts_with('#') && c.len() == 7);
        }
        let mut f = FilterState::initial(15);
        f.color_mode = "proof".to_string();
        assert_eq!(metric_color_hex(&f, &n, 0), "#fde047");
        let mut n2 = sample_node(1, "A", 100, 0, false);
        n2.contract_bound = true;
        assert_eq!(metric_color_hex(&f, &n2, 0), "#34d399");
        n2.contract_bound = false;
        assert_eq!(metric_color_hex(&f, &n2, 0), "#475569");
    }

    #[test]
    fn test_visibility_and_proof_filters() {
        let mut f = FilterState::initial(20);
        let n_lean = sample_node(1, "F", 500, 2, true);
        let n_unp = sample_node(2, "A", 50, 0, false);
        assert!(is_node_visible(&f, &n_lean));
        assert!(is_node_visible(&f, &n_unp));

        f.proof_filter = "lean".to_string();
        assert!(is_node_visible(&f, &n_lean));
        assert!(!is_node_visible(&f, &n_unp));

        f.proof_filter = "unproven".to_string();
        assert!(!is_node_visible(&f, &n_lean));
        assert!(is_node_visible(&f, &n_unp));

        f.proof_filter = "all".to_string();
        f.rag_subgraph = Some(HashSet::from([1]));
        assert!(is_node_visible(&f, &n_lean));
        assert!(!is_node_visible(&f, &n_unp));
    }

    #[test]
    fn every_slider_sets_its_own_limit() {
        let node = sample_node(0, "C", 700, 2, false); // churn 12, dup 10, cyc 18, pr 0.25
        let cases = [
            ("tdg", 2.0, 3.0, "C-F", "C-F"),
            ("churn", 12.0, 13.0, "12", "12 commits"),
            ("satd", 2.0, 3.0, "2", "2"),
            ("dup", 10.0, 11.0, "10%", "10%"),
            ("loc", 700.0, 725.0, "700", "700 LOC"),
            ("cyc", 18.0, 19.0, "18", "18"),
            ("pr", 25.0, 26.0, "0.250", "0.250"),
        ];
        assert_eq!(cases.map(|case| case.0), SLIDERS);
        for (name, shows, hides, text, spoken) in cases {
            let mut filter = FilterState::initial(20);
            let texts = filter.set_slider(name, shows);
            assert_eq!(texts, (text.to_string(), spoken.to_string()), "{name}");
            assert!(is_node_visible(&filter, &node), "{name}");
            filter.set_slider(name, hides);
            assert!(!is_node_visible(&filter, &node), "{name}");
            filter.set_slider(name, 0.0);
            assert!(!filter.has_active_filters(), "{name}");
        }
    }

    #[test]
    fn the_answer_of_the_server_is_read() {
        let answer = r#"{"query":"a","matches":[{"id":3,"score":1.5}],"subgraph_nodes":[3,4]}"#;
        let answer: QueryAnswer = serde_json::from_str(answer).expect("answer");
        assert_eq!(answer.matches[0].id, 3);
        assert_eq!(answer.subgraph_nodes, [3, 4]);
    }

    #[test]
    fn a_file_name_is_no_html() {
        let mut node = sample_node(7, "C", 10, 0, true);
        node.path = "<img src='a'>&.rs".to_string();
        let name = "&lt;img src=&#39;a&#39;&gt;&amp;.rs";
        let card = card_html(&node, true);
        assert!(card.contains(&format!("<div class='card-title'>{name}</div>")));
        assert!(card.starts_with("<div class='card grade-C active' tabindex='0' data-file='7'>"));
        assert!(!card_html(&node, false).contains("active"));

        let other = sample_node(2, "A", 10, 0, false);
        let html = inspector_html(&node, &[&other, &node], &[]);
        assert!(html.contains(&format!("{name} (C 0) [CONTRACT NAMES LEAN]")));
        assert!(html.contains("Called by: 2") && html.contains("Calls: 0"));
        assert!(html.contains("data-file='2'>src/mod_2.rs</button>"));
        assert!(html.contains(&format!("data-file='7'>{name}</button>")));
        assert!(html.contains("Contracts: none") && !html.contains("<img"));
        node.contracts = vec!["a<b".to_string()];
        assert!(inspector_html(&node, &[], &[]).contains("Contracts: a&lt;b"));
    }

    #[test]
    fn test_hex_to_rgb01_and_rects_overlap() {
        let rgb = hex_to_rgb01("#ff0080");
        assert!((rgb[0] - 1.0).abs() < 0.01);
        assert!(rgb[1].abs() < 0.01);
        assert!((rgb[2] - 0.502).abs() < 0.01);
        assert_eq!(hex_to_rgb01("bad"), [0.22, 0.74, 0.97]);
        assert!(rects_overlap(
            [0.0, 0.0, 10.0, 10.0],
            [5.0, 5.0, 15.0, 15.0]
        ));
        assert!(!rects_overlap([0.0, 0.0, 5.0, 5.0], [6.0, 6.0, 10.0, 10.0]));
    }
}
