//! Clicks and keys on the files in the lists (GH-2758).

use super::controls::{on, update, State};
use super::*;
use web_sys::{Event, KeyboardEvent};

fn select(st: &State, id: usize) {
    if id < st.borrow().insights.nodes_insights.len() {
        st.borrow_mut().sel_idx = Some(id);
        update(st);
    }
}

/// The file that a card in the list or a button in the inspector stands for.
fn file_of(event: &Event) -> Option<usize> {
    let target = event.target()?.dyn_into::<Element>().ok()?;
    let card = target.closest("[data-file]").ok()??;
    card.get_attribute("data-file")?.parse().ok()
}

pub(super) fn bind(st: &State) {
    let doc = st.borrow().doc.clone();
    for id in ["action-queue", "inspector"] {
        let Some(list) = el_by_id(&doc, id) else {
            continue;
        };
        on::<Event>(st, &list, "click", |st, event| {
            if let Some(id) = file_of(event) {
                select(st, id);
            }
        });
        on::<KeyboardEvent>(st, &list, "keydown", |st, event| {
            let id = file_of(event).filter(|_| ["Enter", " "].contains(&event.key().as_str()));
            if let Some(id) = id {
                event.prevent_default();
                select(st, id);
            }
        });
    }
}
