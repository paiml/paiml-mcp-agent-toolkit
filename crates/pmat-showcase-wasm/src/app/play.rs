//! The tour, the video and the log of the page (GH-2758).

use super::controls::{on_id, say, update, State};
use super::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{AbortController, Blob, BlobPropertyBag, HtmlAnchorElement, Url};

/// One chapter of the tour, in milliseconds.
const CHAPTER_MS: f64 = 10_000.0;

fn show(st: &State, id: &str, shown: bool) {
    let element = el_by_id(&st.borrow().doc, id).and_then(|e| e.dyn_into::<HtmlElement>().ok());
    if let Some(element) = element {
        let display = if shown { "inline-block" } else { "none" };
        let _ = element.style().set_property("display", display);
    }
}

/// Lets the browser save `content` as the file `name`.
fn save(st: &State, content: &JsValue, kind: &str, name: &str) -> Result<(), JsValue> {
    let options = BlobPropertyBag::new();
    options.set_type(kind);
    let parts = js_sys::Array::of1(content);
    let blob = Blob::new_with_buffer_source_sequence_and_options(&parts, &options)?;
    let link = st.borrow().doc.create_element("a")?;
    let link: HtmlAnchorElement = link.dyn_into()?;
    link.set_href(&Url::create_object_url_with_blob(&blob)?);
    link.set_download(name);
    link.click();
    Ok(())
}

fn tour_ended(st: &State, text: &str) {
    set_text(&st.borrow().doc, "btn-tour", "Play 60s 3D Tour");
    say(st, text);
}

/// Turns the graph and selects the next file of the queue in every chapter.
async fn tour(st: State, number: u32) {
    let window = st.borrow().window.clone();
    let start = js_sys::Date::now();
    let mut chapter = usize::MAX;
    while st.borrow().tour == number {
        let now = ((js_sys::Date::now() - start) / CHAPTER_MS) as usize;
        let Some(name) = CHAPTER_NAMES.get(now) else {
            st.borrow_mut().tour += 1;
            return tour_ended(&st, "3D tour complete");
        };
        if now != chapter {
            chapter = now;
            {
                let mut s = st.borrow_mut();
                let files = s.insights.top_actions.iter().copied().cycle();
                s.sel_idx = files.skip(now).next().or(s.sel_idx);
            }
            update(&st);
            say(&st, name);
        }
        {
            let mut s = st.borrow_mut();
            s.explorer.orbit(0.012, 0.0, 0);
            render_frame(&mut s);
        }
        let frame = js_sys::Promise::new(&mut |done, _| {
            let _ = window.request_animation_frame(&done);
        });
        let _ = JsFuture::from(frame).await;
    }
}

/// An odd number means that the tour runs. A second click stops it.
fn start_or_stop_tour(st: &State) {
    let number = {
        let mut s = st.borrow_mut();
        s.tour += 1;
        s.tour
    };
    if number % 2 == 0 {
        return tour_ended(st, "3D tour stopped");
    }
    set_text(&st.borrow().doc, "btn-tour", "Stop 3D Tour");
    spawn_local(tour(Rc::clone(st), number));
}

async fn rendered_video(st: &State, abort: &AbortController) -> Result<JsValue, JsValue> {
    let window = st.borrow().window.clone();
    let answer = fetch(&window, "./api/export-mp4", Some(&abort.signal())).await?;
    JsFuture::from(answer.array_buffer()?).await
}

fn export_video(st: &State) {
    let Ok(abort) = AbortController::new() else {
        return;
    };
    if st.borrow().video.is_some() {
        return;
    }
    st.borrow_mut().video = Some(abort.clone());
    let show_progress = |st: &State, running: bool| {
        show(st, "btn-export-mp4", !running);
        show(st, "btn-cancel-mp4", running);
        show(st, "mp4-progress", running);
    };
    show_progress(st, true);
    say(st, "The server renders the video. This can take minutes.");
    let st = Rc::clone(st);
    spawn_local(async move {
        let video = rendered_video(&st, &abort).await;
        let name = format!("{}-tour-1080p60.mp4", st.borrow().insights.target_name);
        let saved =
            video.and_then(|bytes| save(&st, &js_sys::Uint8Array::new(&bytes), "video/mp4", &name));
        st.borrow_mut().video = None;
        show_progress(&st, false);
        match saved {
            Ok(()) => say(&st, &format!("Saved {name}")),
            Err(_) if abort.signal().aborted() => say(&st, "Video export cancelled"),
            Err(error) => {
                let error = format!("Video export failed: {error:?}");
                say(&st, &error);
                st.borrow_mut().errors.push(error);
            }
        }
    });
}

/// The events of the graph and the errors, as JSON.
fn logs(st: &State) -> String {
    let s = st.borrow();
    let errors = serde_json::to_string(&s.errors).unwrap_or_default();
    let events = s.explorer.export_logs_json();
    format!("{{\"events\":{events},\"errors\":{errors}}}")
}

fn show_or_hide_logs(st: &State) {
    let drawer = el_by_id(&st.borrow().doc, "log-drawer");
    let Some(drawer) = drawer.and_then(|e| e.dyn_into::<HtmlElement>().ok()) else {
        return;
    };
    let hidden = drawer.style().get_property_value("display");
    let hidden = hidden.unwrap_or_default() != "block";
    drawer.set_text_content(Some(&logs(st)));
    let display = if hidden { "block" } else { "none" };
    let _ = drawer.style().set_property("display", display);
    render_frame(&mut st.borrow_mut()); // the graph has less or more room
}

pub(super) fn bind(st: &State) {
    on_id(st, "btn-tour", "click", start_or_stop_tour);
    on_id(st, "btn-export-mp4", "click", export_video);
    on_id(st, "btn-cancel-mp4", "click", |st| {
        if let Some(abort) = &st.borrow().video {
            abort.abort();
        }
    });
    on_id(st, "btn-logs", "click", show_or_hide_logs);
    on_id(st, "btn-export-logs", "click", |st| {
        let _ = save(
            st,
            &logs(st).into(),
            "application/json",
            "pmat-showcase-logs.json",
        );
    });
}
