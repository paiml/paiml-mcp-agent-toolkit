//! Embedded WebGPU / Canvas2D 3D codebase explorer bundle for `pmat showcase --webgpu` (#2632).
//!
//! Embeds the gzip-compressed `pmat-showcase-wasm` binary (33 KB gzipped, zero `unsafe`),
//! its `wasm-bindgen` loader, `index.html` template, and `boot.js` so `pmat showcase --webgpu`
//! works 100% offline with zero external CDN or toolchain dependencies.

use anyhow::Result;
use flate2::read::GzDecoder;
use std::io::Read;
use std::path::Path;

const EMBEDDED_WASM_GZ: &[u8] = include_bytes!("../assets/showcase/pmat_showcase_wasm_bg.wasm.gz");
const EMBEDDED_WASM_JS_GZ: &[u8] = include_bytes!("../assets/showcase/pmat_showcase_wasm.js.gz");
const INDEX_HTML_TEMPLATE: &str = include_str!("../assets/showcase/index.html");
const BOOT_JS: &str = include_str!("../assets/showcase/boot.js");

fn gunzip_bytes(gz: &[u8], cap: usize) -> Result<Vec<u8>> {
    let mut dec = GzDecoder::new(gz);
    let mut out = Vec::with_capacity(cap);
    dec.read_to_end(&mut out)?;
    Ok(out)
}

/// Decompress the embedded `pmat-showcase-wasm` binary.
pub fn gunzip_showcase_wasm() -> Result<Vec<u8>> {
    gunzip_bytes(EMBEDDED_WASM_GZ, 96 * 1024)
}

/// Write `pmat_showcase_wasm_bg.wasm`, `pmat_showcase_wasm.js`, `boot.js`, and `index.html`.
#[provable_contracts_macros::contract("repo-showcase-v1.yaml", equation = "webgpu_bundle_write")]
pub fn write_webgpu_explorer_files(
    out_dir: &Path,
    target_name: &str,
    svg_poster: &str,
) -> Result<()> {
    let wasm_bytes = gunzip_showcase_wasm()?;
    let wasm_len = wasm_bytes.len();
    let wasm_js = gunzip_bytes(EMBEDDED_WASM_JS_GZ, 24 * 1024)?;
    std::fs::write(out_dir.join("pmat_showcase_wasm_bg.wasm"), wasm_bytes)?;
    std::fs::write(out_dir.join("pmat_showcase_wasm.js"), wasm_js)?;
    std::fs::write(out_dir.join("boot.js"), BOOT_JS)?;
    let html = build_explorer_index_html(target_name, svg_poster);
    std::fs::write(out_dir.join("index.html"), html)?;
    tracing::info!(
        out_dir = %out_dir.display(),
        target = target_name,
        wasm_bytes = wasm_len,
        "wrote WebGPU/Canvas2D showcase explorer bundle"
    );
    Ok(())
}

fn build_explorer_index_html(target_name: &str, svg_poster: &str) -> String {
    let safe_title = target_name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    INDEX_HTML_TEMPLATE
        .replace("{{TITLE}}", &safe_title)
        .replace("{{SVG_POSTER}}", svg_poster)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedded_wasm_gunzip_valid_magic_and_size() {
        let bytes = gunzip_showcase_wasm().expect("gunzip embedded showcase wasm");
        assert!(bytes.len() > 1024, "decompressed wasm must be non-trivial");
        assert_eq!(&bytes[..4], b"\0asm", "must start with WebAssembly magic");
        assert!(
            EMBEDDED_WASM_GZ.len() <= 160 * 1024,
            "gzipped wasm must stay <= 160 KB, got {}",
            EMBEDDED_WASM_GZ.len()
        );
    }
}
