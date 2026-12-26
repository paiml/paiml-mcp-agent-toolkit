//! Clicks, keys and the mouse wheel on the graph, and clicks on the files in the lists (GH-2758).

use super::controls::{on, update, State};
use super::*;
use std::cell::Cell;
use web_sys::{Event, KeyboardEvent};

fn select(st: &State, id: usize) {
    if id < st.borrow().insights.nodes_insights.len() {
        st.borrow_mut().sel_idx = Some(id);
        update(st);
    }
}

fn draw(st: &State, turn: impl FnOnce(&mut ShowcaseExplorer3d)) {
    let mut s = st.borrow_mut();
    turn(&mut s.explorer);
    render_frame(&mut s);
}

/// Selects the file whose ball is at this place of the canvas.
fn pick(st: &State, x: f32, y: f32) {
    let picked = {
        let mut s = st.borrow_mut();
        let (w, h) = (s.canvas.width() as f32, s.canvas.height() as f32);
        let picked = usize::try_from(s.explorer.pick_node(x, y, w, h, 0)).ok();
        picked.filter(|id| {
            let node = s.insights.nodes_insights.get(*id);
            node.is_some_and(|node| is_node_visible(&s.filter, node))
        })
    };
    if let Some(id) = picked {
        select(st, id);
    }
}

fn turn_by_key(st: &State, e: &KeyboardEvent) {
    let (yaw, pitch) = match e.key().as_str() {
        "ArrowLeft" => (-0.14, 0.0),
        "ArrowRight" => (0.14, 0.0),
        "ArrowUp" => (0.0, -0.14),
        "ArrowDown" => (0.0, 0.14),
        _ => return,
    };
    e.prevent_default();
    draw(st, |g| g.orbit(yaw, pitch, 0));
}

fn bind_canvas(st: &State) {
    let canvas = st.borrow().canvas.clone();
    // The last place of the pressed pointer, and whether it moved since it was pressed.
    let drag: Rc<Cell<Option<(i32, i32, bool)>>> = Rc::default();
    let pressed = Rc::clone(&drag);
    let captured = canvas.clone();
    on::<PointerEvent>(st, &canvas, "pointerdown", move |_, e| {
        pressed.set(Some((e.client_x(), e.client_y(), false)));
        let _ = captured.set_pointer_capture(e.pointer_id());
    });
    let pressed = Rc::clone(&drag);
    on::<PointerEvent>(st, &canvas, "pointermove", move |st, e| {
        let Some((x, y, moved)) = pressed.get() else {
            return;
        };
        let (dx, dy) = (e.client_x() - x, e.client_y() - y);
        if moved || dx.abs() + dy.abs() > 3 {
            pressed.set(Some((e.client_x(), e.client_y(), true)));
            draw(st, |g| g.orbit(dx as f32 * -0.008, dy as f32 * 0.008, 0));
        }
    });
    let pressed = Rc::clone(&drag);
    on::<PointerEvent>(st, &canvas, "pointerup", move |st, e| {
        if let Some((_, _, false)) = pressed.take() {
            pick(st, e.offset_x() as f32, e.offset_y() as f32);
        }
    });
    on::<PointerEvent>(st, &canvas, "pointercancel", move |_, _| drag.set(None));
    on::<WheelEvent>(st, &canvas, "wheel", |st, e| {
        e.prevent_default();
        draw(st, |g| {
            g.zoom(if e.delta_y() > 0.0 { 1.1 } else { 0.91 }, 0)
        });
    });
    on::<KeyboardEvent>(st, &canvas, "keydown", turn_by_key);
    let window = st.borrow().window.clone();
    on::<Event>(st, &window, "resize", |st, _| {
        render_frame(&mut st.borrow_mut());
    });
}

/// The file that a card in the list or a button in the inspector stands for.
fn file_of(event: &Event) -> Option<usize> {
    let target = event.target()?.dyn_into::<Element>().ok()?;
    let card = target.closest("[data-file]").ok()??;
    card.get_attribute("data-file")?.parse().ok()
}

pub(super) fn bind(st: &State) {
    bind_canvas(st);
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
