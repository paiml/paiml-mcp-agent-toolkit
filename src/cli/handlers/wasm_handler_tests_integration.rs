// ==================== Integration Tests ====================

#[tokio::test]
async fn test_handle_analyze_wasm_minimal() {
    let file = create_wasm_temp_file(&minimal_wasm_module());
    let result = handle_analyze_wasm(
        file.path().to_path_buf(),
        WasmOutputFormat::Summary,
        false,
        false,
        false,
        None,
        None,
        false,
    )
    .await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn test_handle_analyze_wasm_with_all_options() {
    let file = create_wasm_temp_file(&simple_function_wasm());
    let output_file = NamedTempFile::new().expect("Failed to create temp file");

    let result = handle_analyze_wasm(
        file.path().to_path_buf(),
        WasmOutputFormat::Json,
        true, // verify
        true, // security
        true, // profile
        None, // baseline
        Some(output_file.path().to_path_buf()),
        true, // verbose
    )
    .await;

    assert!(result.is_ok());

    // Verify output was written
    let contents = std::fs::read_to_string(output_file.path()).expect("Failed to read output");
    assert!(!contents.is_empty());
}

/// Without `--security` the SARIF report was empty, as if a scan had found nothing.
#[tokio::test]
async fn test_a_sarif_report_always_has_the_findings_of_the_scan() {
    let mut binary = b"\0asm\x01\0\0\0".to_vec();
    binary.extend([0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03, 0x02, 0x01, 0x00]);
    binary.extend([0x05, 0x03, 0x01, 0x00, 0x01]);
    // (drop (memory.grow (i32.const 1)))
    binary.extend([0x0a, 0x09, 0x01, 0x07, 0x00, 0x41, 0x01, 0x40, 0x00, 0x1a, 0x0b]);
    let file = create_wasm_temp_file(&binary);
    let report = NamedTempFile::new().expect("report");
    let (wasm, output) = (file.path().to_path_buf(), report.path().to_path_buf());
    let sarif = WasmOutputFormat::Sarif;
    handle_analyze_wasm(wasm, sarif, false, false, false, None, Some(output), false)
        .await
        .expect("no critical finding");
    let text = std::fs::read_to_string(report.path()).expect("report");
    assert!(text.contains("unchecked-memory-growth"), "{text}");
}

#[tokio::test]
async fn test_handle_analyze_wasm_file_not_found() {
    let result = handle_analyze_wasm(
        PathBuf::from("/nonexistent/file.wasm"),
        WasmOutputFormat::Summary,
        false,
        false,
        false,
        None,
        None,
        false,
    )
    .await;

    assert!(result.is_err());
}

#[tokio::test]
async fn test_handle_analyze_wasm_with_baseline() {
    let main_file = create_wasm_temp_file(&minimal_wasm_module());
    let baseline_file = create_wasm_temp_file(&minimal_wasm_module());

    let result = handle_analyze_wasm(
        main_file.path().to_path_buf(),
        WasmOutputFormat::Summary,
        false,
        false,
        false,
        Some(baseline_file.path().to_path_buf()),
        None,
        false,
    )
    .await;

    assert!(result.is_ok());
}
