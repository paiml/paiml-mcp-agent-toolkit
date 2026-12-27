//! The web page of `pmat demo`: plain HTML without scripts, and the report as JSON.

use super::{Check, Context, DemoReport, Result};
use axum::{response::Html, routing::get, Json, Router};
use std::sync::Arc;

const STYLE: &str = "body{font:16px/1.5 system-ui,sans-serif;max-width:60rem;margin:2rem auto;\
padding:0 1rem;color-scheme:light dark}table{border-collapse:collapse;display:block;\
overflow-x:auto}th,td{text-align:left;padding:.2rem .8rem .2rem 0}section{margin:2rem 0}";

fn escape(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;").replace('"', "&quot;")
}

fn section(check: &Check) -> String {
    let mut out = format!("<section>\n<h2>{}</h2>\n", escape(check.title));
    if let Some(why) = &check.not_measured {
        out += &format!("<p>Not measured: {}</p>\n", escape(why));
    }
    for (name, value) in check.facts() {
        out += &format!("<p>{}: <strong>{}</strong></p>\n", name, escape(&value));
    }
    if let Some((headings, rows)) = check.table() {
        let cells = |tag: &str, cells: Vec<String>| {
            let cell = |text: &String| format!("<{tag}>{}</{tag}>", escape(text));
            format!("<tr>{}</tr>\n", cells.iter().map(cell).collect::<String>())
        };
        out += "<table>\n";
        out += &cells("th", headings.iter().map(ToString::to_string).collect());
        for row in rows {
            out += &cells("td", row);
        }
        out += "</table>\n";
    }
    let time = check.duration_ms;
    out + &format!(
        "<p>{time} ms. More: <code>{}</code></p>\n</section>\n",
        check.command
    )
}

pub(super) fn html(report: &DemoReport) -> String {
    let project = escape(&report.project);
    let sections: String = report.checks.iter().map(section).collect();
    let version = report.pmat_version;
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>pmat: {project}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n\
         <h1>{project}</h1>\n<p>Measured by pmat {version}. \
         <a href=\"/report.json\">All results as JSON</a></p>\n{sections}</body>\n</html>\n"
    )
}

pub(super) fn router(report: DemoReport) -> Router {
    let page = html(&report);
    let report = Arc::new(report);
    Router::new()
        .route("/", get(move || async move { Html(page) }))
        .route(
            "/report.json",
            get(move || async move { Json(report.as_ref().clone()) }),
        )
}

/// Serves the page on this computer only, until Ctrl+C.
pub(super) async fn serve(report: DemoReport, port: Option<u16>, open: bool) -> Result<()> {
    let address = ("127.0.0.1", port.unwrap_or(0));
    let listener = tokio::net::TcpListener::bind(address).await;
    let listener = listener.with_context(|| format!("port {} is not free", address.1))?;
    let url = format!("http://{}", listener.local_addr()?);
    println!("The report is at {url} (stop with Ctrl+C)");
    if open {
        if let Err(why) = open_browser(&url) {
            eprintln!("No browser could be opened: {why}");
        }
    }
    let stop = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let server = axum::serve(listener, router(report));
    Ok(server.with_graceful_shutdown(stop).await?)
}

fn open_browser(url: &str) -> std::io::Result<()> {
    let (program, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("open", &[])
    } else if cfg!(target_os = "windows") {
        ("cmd", &["/c", "start"])
    } else {
        ("xdg-open", &[])
    };
    let mut browser = std::process::Command::new(program);
    browser.args(args).arg(url).spawn().map(drop)
}
