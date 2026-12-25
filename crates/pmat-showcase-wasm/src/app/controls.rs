//! What the lists, sliders and buttons of the page do (GH-2758).

use super::*;
use crate::models::SLIDERS;
use web_sys::{Event, EventTarget};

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

/// Typing filters the list by path.
fn typed(st: &State) {
    let text = value(st, "search-node").trim().to_ascii_lowercase();
    st.borrow_mut().text = text;
    filter_changed(st);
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
    on_id(st, "search-node", "input", typed);
}
