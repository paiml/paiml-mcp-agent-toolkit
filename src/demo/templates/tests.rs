#![cfg_attr(coverage_nightly, coverage(off))]

#[cfg(test)]
mod tests {
    // use super::*; // Unused in simple tests

    #[test]
    fn test_templates_basic() {
        // Basic test
        assert_eq!(1 + 1, 2);
    }

    /// A clean build ships a placeholder for `gridjs.min.js`, so `gridjs` may be
    /// undefined. Every `new gridjs.Grid(` must sit in a function that first
    /// checks for the library, and the page must carry a plain-table fallback.
    #[test]
    fn demo_page_guards_gridjs_calls_when_library_is_absent() {
        let page = super::super::HTML_TEMPLATE;
        assert!(
            page.contains("function renderPlainTable("),
            "demo page has no plain-table fallback for a missing gridjs"
        );
        let mut from = 0;
        let mut calls = 0;
        while let Some(rel) = page[from..].find("new gridjs.Grid(") {
            let pos = from + rel;
            let fn_start = page[..pos]
                .rfind("function ")
                .expect("gridjs.Grid call must sit inside a function");
            assert!(
                page[fn_start..pos].contains("typeof gridjs === 'undefined'"),
                "unguarded gridjs.Grid call at byte {pos} of the demo page"
            );
            calls += 1;
            from = pos + 1;
        }
        assert!(
            calls >= 2,
            "expected at least two gridjs.Grid calls, found {calls}"
        );
    }
}
