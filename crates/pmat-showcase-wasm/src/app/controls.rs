//! What the lists, sliders, buttons and the search of the page do (GH-2758).

use super::*;
use crate::models::{QueryAnswer, SLIDERS};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Event, EventTarget, KeyboardEvent};

pub(super) type State = Rc<RefCell<AppState>>;

/// Runs `act` at each `event` of `target`.
pub(super) fn on<E: JsCast + 'static>(
    st: &State,
    target: &EventTarget,
    event: &str,
    act: impl Fn(&State, &E) + 'static,
) {
    let st = Rc::clone(st);
    let run = Closure::<dyn FnMut(Event)>::new(move |e: Event| act(&st, e.unchecked_ref()));
    let _ = target.add_event_listener_with_callback(event, run.as_ref().unchecked_ref());
    run.forget();
}

pub(super) fn on_id(st: &State, id: &str, event: &str, act: impl Fn(&State) + 'static) {
    let element = el_by_id(&st.borrow().doc, id);
    if let Some(element) = element {
        on::<Event>(st, &element, event, move |st, _| act(st));
    }
}

fn value(st: &State, id: &str) -> String {
    let element = el_by_id(&st.borrow().doc, id);
    let value = element.and_then(|e| js_sys::Reflect::get(&e, &"value".into()).ok());
    value.and_then(|v| v.as_string()).unwrap_or_default()
}

fn set_property(st: &State, id: &str, property: &str, value: &str) {
    if let Some(element) = el_by_id(&st.borrow().doc, id) {
        let _ = js_sys::Reflect::set(&element, &property.into(), &value.into());
    }
}

pub(super) fn say(st: &State, text: &str) {
    set_text(&st.borrow().doc, "sr-status", text);
}

/// Draws the graph, the list and the selected file again.
pub(super) fn update(st: &State) {
    {
        let mut s = st.borrow_mut();
        let filter = s.filter.clone();
        s.widgets.sync_from_filter(&filter);
        render_inspector(&mut s);
        render_frame(&mut s);
    }
    render_queue(st);
}

fn filter_changed(st: &State) {
    update(st);
    let s = st.borrow();
    let nodes = &s.insights.nodes_insights;
    let shown = nodes.iter().filter(|n| is_node_visible(&s.filter, n));
    let text = format!("{} of {} files shown", shown.count(), nodes.len());
    set_text(&s.doc, "sr-status", &text);
}

fn read_slider(st: &State, name: &str) {
    let id = format!("{name}-slider");
    let number = value(st, &id).parse().unwrap_or(0.0);
    let (text, spoken) = st.borrow_mut().filter.set_slider(name, number);
    let s = st.borrow();
    set_text(&s.doc, &format!("{name}-val"), &text);
    if let Some(slider) = el_by_id(&s.doc, &id) {
        let _ = slider.set_attribute("aria-valuetext", &spoken);
    }
}

fn clear_filters(st: &State) {
    {
        let mut s = st.borrow_mut();
        s.filter.clear();
        s.text.clear();
        s.request += 1;
    }
    for name in SLIDERS {
        set_property(st, &format!("{name}-slider"), "value", "0");
        read_slider(st, name);
    }
    set_property(st, "proof-filter", "value", "all");
    set_property(st, "search-node", "value", "");
    filter_changed(st);
    say(st, "All filters cleared");
}

/// Typing filters the list by path at once. After a pause the server is asked.
fn typed(st: &State) {
    let text = value(st, "search-node").trim().to_ascii_lowercase();
    let (window, request) = {
        let mut s = st.borrow_mut();
        s.filter.rag_subgraph = None;
        s.request += 1;
        s.text = text;
        (s.window.clone(), s.request)
    };
    filter_changed(st);
    let st = Rc::clone(st);
    spawn_local(async move {
        let pause = js_sys::Promise::new(&mut |done, _| {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&done, 220);
        });
        let _ = JsFuture::from(pause).await;
        if st.borrow().request == request && !st.borrow().text.is_empty() {
            ask(&st);
        }
    });
}

/// Asks the server of `pmat showcase --serve` and shows the files it names.
fn ask(st: &State) {
    let text = value(st, "search-node").trim().to_string();
    if text.is_empty() {
        return typed(st);
    }
    let (window, request) = {
        let mut s = st.borrow_mut();
        s.request += 1;
        (s.window.clone(), s.request)
    };
    let query = js_sys::encode_uri_component(&text);
    let url = format!("./api/query?q={query}&hops={}", value(st, "rag-hops"));
    let st = Rc::clone(st);
    spawn_local(async move {
        let answer = fetch_text(&window, &url).await;
        if st.borrow().request != request {
            return; // something else was typed or clicked in the meantime
        }
        let answer = answer.map_err(|e| format!("{e:?}"));
        let answer = answer.and_then(|a| {
            serde_json::from_str::<QueryAnswer>(&a).map_err(|error| error.to_string())
        });
        let said = match answer {
            Ok(answer) => {
                let mut s = st.borrow_mut();
                s.text.clear();
                s.sel_idx = answer.matches.first().map(|file| file.id).or(s.sel_idx);
                let (found, shown) = (answer.matches.len(), answer.subgraph_nodes.len());
                s.filter.rag_subgraph = Some(answer.subgraph_nodes.into_iter().collect());
                format!("\"{text}\": {found} files found, {shown} with their neighbours")
            }
            Err(error) => format!("The query needs `pmat showcase --serve`: {error}"),
        };
        update(&st);
        say(&st, &said);
    });
}

fn bind_search(st: &State) {
    on_id(st, "search-node", "input", typed);
    on_id(st, "btn-rag-query", "click", ask);
    on_id(st, "rag-hops", "change", ask);
    let doc = st.borrow().doc.clone();
    if let Some(field) = el_by_id(&doc, "search-node") {
        on::<KeyboardEvent>(st, &field, "keydown", |st, event| {
            if event.key() == "Enter" {
                ask(st);
            }
        });
    }
    if let Some(presets) = el_by_id(&doc, "rag-presets") {
        on::<Event>(st, &presets, "click", |st, event| {
            let button = event.target().and_then(|t| t.dyn_into::<Element>().ok());
            if let Some(text) = button.and_then(|b| b.get_attribute("data-rag-preset")) {
                set_property(st, "search-node", "value", &text);
                ask(st);
            }
        });
    }
}

pub(super) fn bind(st: &State) {
    on_id(st, "color-mode", "change", |st| {
        let mode = value(st, "color-mode");
        st.borrow_mut().filter.color_mode = mode;
        update(st);
    });
    on_id(st, "proof-filter", "change", |st| {
        let filter = value(st, "proof-filter");
        st.borrow_mut().filter.proof_filter = filter;
        filter_changed(st);
    });
    for name in SLIDERS {
        let id = format!("{name}-slider");
        let max = st.borrow().widgets.slider_max(name);
        set_property(st, &id, "max", &max.to_string());
        on_id(st, &id, "input", move |st| {
            read_slider(st, name);
            filter_changed(st);
        });
    }
    on_id(st, "btn-clear-filters", "click", clear_filters);
    on_id(st, "btn-reset", "click", |st| {
        st.borrow_mut().explorer.reset_camera(0);
        update(st);
    });
    bind_search(st);
}
