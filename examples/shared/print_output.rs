//! What pmat printed, without the lines about its index.

pub(crate) fn print_output(output: &std::process::Output) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    // Skip index-building lines, show results
    for line in stdout.lines() {
        if !line.starts_with("Building index") && !line.starts_with("Loading index") {
            println!("{}", line);
        }
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.is_empty() {
            eprintln!("stderr: {}", stderr);
        }
    }
}
