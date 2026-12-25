//! Pure-Rust DOM application controller for `pmat-showcase-wasm` (#2663).
//!
//! Replaces 1,042 lines of hand-written `boot.js` with `aprender-present`
//! Bricks (`ShowcaseWidgets`) + `aprender-present-scene3d` + `web-sys`.

#![forbid(unsafe_code)]

use crate::models::{
    card_html, inspector_html, is_node_visible, FilterState, NodeInsightWasm, ShowcaseInsights,
    CHAPTER_NAMES,
};
use crate::render_dom::{draw_canvas2d, draw_hud_labels, draw_webgl2, init_webgl2, WebGl2State};
use crate::widgets::ShowcaseWidgets;
use crate::ShowcaseExplorer3d;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    CanvasRenderingContext2d, Document, Element, HtmlCanvasElement, HtmlElement, PointerEvent,
    Response, WebGl2RenderingContext, WheelEvent, Window,
};

mod controls;
mod graph;

struct AppState {
    window: Window,
    doc: Document,
    canvas: HtmlCanvasElement,
    hud: HtmlCanvasElement,
    hud_ctx: CanvasRenderingContext2d,
    ctx2d: Option<CanvasRenderingContext2d>,
    gl: Option<WebGl2State>,
    explorer: ShowcaseExplorer3d,
    insights: ShowcaseInsights,
    filter: FilterState,
    widgets: ShowcaseWidgets,
    sel_idx: Option<usize>,
    callers: Vec<Vec<usize>>,
    callees: Vec<Vec<usize>>,
    last_labels: Vec<String>,
    last_coords: HashMap<usize, [f32; 2]>,
    tour_chapters: Vec<String>,
    gpu_errors: Vec<String>,
    app_errors: Vec<String>,
    /// The text in the search field. The list shows the files with it in their path.
    text: String,
}

fn el_by_id(doc: &Document, id: &str) -> Option<Element> {
    doc.get_element_by_id(id)
}

fn set_text(doc: &Document, id: &str, text: &str) {
    if let Some(el) = el_by_id(doc, id) {
        el.set_text_content(Some(text));
    }
}

fn build_adjacency(insights: &ShowcaseInsights) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let n = insights.nodes_insights.len();
    let mut callers = vec![Vec::new(); n];
    let mut callees = vec![Vec::new(); n];
    for &[src, dst] in &insights.edges {
        let (s, d) = (src as usize, dst as usize);
        if s < n && d < n {
            callees[s].push(d);
            callers[d].push(s);
        }
    }
    (callers, callees)
}

async fn fetch_bytes(win: &Window, url: &str) -> Result<Vec<u8>, JsValue> {
    let resp: Response = JsFuture::from(win.fetch_with_str(url)).await?.dyn_into()?;
    if !resp.ok() {
        return Err(JsValue::from_str(&format!(
            "HTTP {} for {url}",
            resp.status()
        )));
    }
    let buf = JsFuture::from(resp.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

async fn fetch_text(win: &Window, url: &str) -> Result<String, JsValue> {
    let resp: Response = JsFuture::from(win.fetch_with_str(url)).await?.dyn_into()?;
    if !resp.ok() {
        return Err(JsValue::from_str(&format!(
            "HTTP {} for {url}",
            resp.status()
        )));
    }
    let txt = JsFuture::from(resp.text()?).await?;
    Ok(txt.as_string().unwrap_or_default())
}

fn render_frame(st: &mut AppState) {
    let w = st.canvas.width().max(1) as f32;
    let h = st.canvas.height().max(1) as f32;
    let t0 = st.window.performance().map(|p| p.now()).unwrap_or(0.0);
    if let Some(ref gl) = st.gl {
        draw_webgl2(gl, &st.explorer, &st.insights, &st.filter, st.sel_idx, w, h);
    } else if let Some(ref ctx) = st.ctx2d {
        draw_canvas2d(
            ctx,
            &st.explorer,
            &st.insights,
            &st.filter,
            st.sel_idx,
            w,
            h,
        );
    }
    let (labels, coords) = draw_hud_labels(
        &st.hud_ctx,
        &st.explorer,
        &st.insights,
        &st.filter,
        st.sel_idx,
        w,
        h,
    );
    st.last_labels = labels;
    st.last_coords = coords;
    let dt = st.window.performance().map(|p| p.now() - t0).unwrap_or(0.0);
    set_text(&st.doc, "fps-badge", &format!("cpu: {dt:.1} ms"));
    let vis = st
        .insights
        .nodes_insights
        .iter()
        .filter(|n| is_node_visible(&st.filter, n))
        .count();
    let total = st.insights.nodes_insights.len();
    set_text(
        &st.doc,
        "stats-badge",
        &format!(
            "files: {vis}/{total} (repo {})",
            st.insights.total_repo_files
        ),
    );
}

fn resize_canvas(st: &mut AppState) {
    if let Some(host) = el_by_id(&st.doc, "canvas-host") {
        let rect = host.get_bounding_client_rect();
        let w = (rect.width().max(320.0)) as u32;
        let h = (rect.height().max(240.0)) as u32;
        st.canvas.set_width(w);
        st.canvas.set_height(h);
        st.hud.set_width(w);
        st.hud.set_height(h);
    }
    render_frame(st);
}

fn render_inspector(st: &mut AppState) {
    let node = st.sel_idx.and_then(|i| st.insights.nodes_insights.get(i));
    let Some(node) = node.cloned() else {
        return;
    };
    st.widgets.set_inspector_node(&node);
    let files = |neighbours: &[Vec<usize>]| -> Vec<&NodeInsightWasm> {
        let nodes = &st.insights.nodes_insights;
        let ids = neighbours.get(node.id).into_iter().flatten();
        ids.filter_map(|id| nodes.get(*id)).collect()
    };
    let html = inspector_html(&node, &files(&st.callers), &files(&st.callees));
    if let Some(inspector) = el_by_id(&st.doc, "inspector") {
        inspector.set_inner_html(&html);
    }
}

/// The files with the highest risk that the filters and the search field leave.
fn render_queue(st: &Rc<RefCell<AppState>>) {
    let s = st.borrow();
    let mut nodes: Vec<&NodeInsightWasm> = s
        .insights
        .nodes_insights
        .iter()
        .filter(|n| is_node_visible(&s.filter, n))
        .filter(|n| n.path.to_ascii_lowercase().contains(&s.text))
        .collect();
    nodes.sort_by(|a, b| b.risk_score.total_cmp(&a.risk_score));
    let cards = nodes.iter().take(40);
    let cards: String = cards
        .map(|node| card_html(node, s.sel_idx == Some(node.id)))
        .collect();
    if let Some(queue) = el_by_id(&s.doc, "action-queue") {
        queue.set_inner_html(&cards);
    }
}

fn bind_controls(st: &Rc<RefCell<AppState>>) {
    // Pointer orbit & wheel zoom
    let canvas = st.borrow().canvas.clone();
    let dragging = Rc::new(RefCell::new((false, 0.0_f64, 0.0_f64)));
    {
        let drag = Rc::clone(&dragging);
        let cb = Closure::<dyn FnMut(PointerEvent)>::new(move |e: PointerEvent| {
            *drag.borrow_mut() = (true, f64::from(e.client_x()), f64::from(e.client_y()));
        });
        let _ = canvas.add_event_listener_with_callback("pointerdown", cb.as_ref().unchecked_ref());
        cb.forget();
    }
    {
        let drag = Rc::clone(&dragging);
        let st_c = Rc::clone(st);
        let cb = Closure::<dyn FnMut(PointerEvent)>::new(move |e: PointerEvent| {
            let (is_down, lx, ly) = *drag.borrow();
            if !is_down {
                return;
            }
            let dx = f64::from(e.client_x()) - lx;
            let dy = f64::from(e.client_y()) - ly;
            *drag.borrow_mut() = (true, f64::from(e.client_x()), f64::from(e.client_y()));
            let mut s = st_c.borrow_mut();
            s.explorer
                .orbit((-dx * 0.008) as f32, (dy * 0.008) as f32, 0);
            render_frame(&mut s);
        });
        let _ = canvas.add_event_listener_with_callback("pointermove", cb.as_ref().unchecked_ref());
        cb.forget();
    }
    {
        let drag = Rc::clone(&dragging);
        let cb = Closure::<dyn FnMut()>::new(move || {
            drag.borrow_mut().0 = false;
        });
        let _ = canvas.add_event_listener_with_callback("pointerup", cb.as_ref().unchecked_ref());
        cb.forget();
    }
    {
        let st_c = Rc::clone(st);
        let cb = Closure::<dyn FnMut(WheelEvent)>::new(move |e: WheelEvent| {
            e.prevent_default();
            let mut s = st_c.borrow_mut();
            s.explorer
                .zoom(if e.delta_y() > 0.0 { 1.1 } else { 0.91 }, 0);
            render_frame(&mut s);
        });
        let _ = canvas.add_event_listener_with_callback("wheel", cb.as_ref().unchecked_ref());
        cb.forget();
    }
}

fn expose_hooks(st: &Rc<RefCell<AppState>>) {
    let win = st.borrow().window.clone();
    let hooks = js_sys::Object::new();
    let tier = st.borrow().explorer.active_tier();
    let vis_count = st
        .borrow()
        .insights
        .nodes_insights
        .iter()
        .filter(|n| is_node_visible(&st.borrow().filter, n))
        .count();
    let _ = js_sys::Reflect::set(&hooks, &"tier".into(), &tier.into());
    let _ = js_sys::Reflect::set(&hooks, &"visibleCount".into(), &(vis_count as u32).into());
    let (passed, total) = st.borrow().widgets.verify_all_bricks();
    let _ = js_sys::Reflect::set(
        &hooks,
        &"bricksVerified".into(),
        &format!("{passed}/{total}").into(),
    );
    let _ = js_sys::Reflect::set(
        &hooks,
        &"tourChapters".into(),
        &JsValue::from(
            CHAPTER_NAMES
                .iter()
                .map(|s| JsValue::from_str(s))
                .collect::<js_sys::Array>(),
        ),
    );
    let _ = js_sys::Reflect::set(&win, &"__pmatShowcase".into(), &hooks);
}

/// Mount the pure-Rust `aprender-present` 3D codebase showcase cockpit.
#[wasm_bindgen]
pub async fn mount_showcase() -> Result<(), JsValue> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let doc = window
        .document()
        .ok_or_else(|| JsValue::from_str("no document"))?;
    let canvas: HtmlCanvasElement = el_by_id(&doc, "graph-3d")
        .ok_or("no #graph-3d")?
        .dyn_into()?;
    let hud: HtmlCanvasElement = el_by_id(&doc, "hud-overlay")
        .ok_or("no #hud-overlay")?
        .dyn_into()?;
    let hud_ctx: CanvasRenderingContext2d =
        hud.get_context("2d")?.ok_or("no hud 2d")?.dyn_into()?;

    let bin = fetch_bytes(&window, "./graph.pmat-graph.bin").await?;
    let ins_txt = fetch_text(&window, "./showcase-insights.json")
        .await
        .unwrap_or_default();
    let insights: ShowcaseInsights = serde_json::from_str(&ins_txt).unwrap_or_default();

    let mut gpu_errors = Vec::new();
    let gl = canvas
        .get_context("webgl2")
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into::<WebGl2RenderingContext>().ok())
        .and_then(|ctx| match init_webgl2(ctx) {
            Ok(g) => Some(g),
            Err(e) => {
                gpu_errors.push(e);
                None
            }
        });
    let ctx2d = if gl.is_none() {
        canvas
            .get_context("2d")?
            .and_then(|c| c.dyn_into::<CanvasRenderingContext2d>().ok())
    } else {
        None
    };
    let tier_name = if gl.is_some() { "webgl2" } else { "canvas2d" };
    let mut explorer = ShowcaseExplorer3d::new(tier_name);
    explorer.load_graph_bin(&bin, 0)?;

    if let Some(poster) =
        el_by_id(&doc, "poster-wrap").and_then(|e| e.dyn_into::<HtmlElement>().ok())
    {
        let _ = poster.style().set_property("display", "none");
    }
    let widgets = ShowcaseWidgets::from_insights(&insights);
    let max_churn = insights
        .nodes_insights
        .iter()
        .map(|n| n.churn)
        .max()
        .unwrap_or(10);
    let (callers, callees) = build_adjacency(&insights);
    let sel_idx = insights
        .top_actions
        .first()
        .copied()
        .or(if insights.nodes_insights.is_empty() {
            None
        } else {
            Some(0)
        });
    let (passed, total) = widgets.verify_all_bricks();

    set_text(
        &doc,
        "tier-badge",
        &format!("tier: {tier_name} (wasm+presentar)"),
    );
    set_text(
        &doc,
        "debt-badge",
        &format!("debt hotspots: {}", insights.debt_hotspot_count),
    );
    set_text(
        &doc,
        "proof-badge",
        &format!(
            "files with a contract: {} · naming Lean: {}",
            insights.contract_bound_count, insights.lean_proven_count
        ),
    );
    set_text(
        &doc,
        "sr-status",
        &format!("Pure-Rust WASM cockpit active ({tier_name}, {passed}/{total} Presentar bricks)"),
    );

    let st = Rc::new(RefCell::new(AppState {
        window: window.clone(),
        doc,
        canvas,
        hud,
        hud_ctx,
        ctx2d,
        gl,
        explorer,
        insights,
        filter: FilterState::initial(max_churn),
        widgets,
        sel_idx,
        callers,
        callees,
        last_labels: Vec::new(),
        last_coords: HashMap::new(),
        tour_chapters: CHAPTER_NAMES.iter().map(|s| (*s).to_string()).collect(),
        gpu_errors,
        app_errors: Vec::new(),
        text: String::new(),
    }));
    controls::bind(&st);
    graph::bind(&st);
    bind_controls(&st);
    {
        let mut s = st.borrow_mut();
        render_inspector(&mut s);
        resize_canvas(&mut s);
    }
    render_queue(&st);
    expose_hooks(&st);
    let _ = HashSet::<usize>::new();
    Ok(())
}
