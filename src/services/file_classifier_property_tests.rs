#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use crate::services::file_classifier::*;
    use proptest::prelude::*;
    use std::path::PathBuf;

    // Strategy for generating file paths (avoiding vendor patterns)
    prop_compose! {
        fn arb_file_path()
            (
                segments in prop::collection::vec("[a-zA-Z0-9_]+", 1..3),
                extension in prop::option::of("[a-zA-Z0-9]+")
            )
            -> PathBuf
        {
            let mut path = segments.join("/");
            if let Some(ext) = extension {
                path.push('.');
                path.push_str(&ext);
            }
            // Ensure path doesn't accidentally match vendor patterns
            if path.contains("min") || path.contains("vendor") || path.contains("node_modules") {
                return PathBuf::from("src/safe_test_file.rs");
            }
            PathBuf::from(path)
        }
    }

    // Strategy for generating vendor-like paths
    prop_compose! {
        fn arb_vendor_path()
            (
                prefix in prop::option::of("[a-zA-Z0-9_/]+"),
                vendor_dir in prop::sample::select(vec![
                    "vendor", "node_modules", "third_party", "external",
                    ".yarn", "bower_components"
                ]),
                suffix in "[a-zA-Z0-9_/.-]+",
            )
            -> PathBuf
        {
            let mut path = String::new();
            if let Some(p) = prefix {
                path.push_str(&p);
                path.push('/');
            }
            path.push_str(vendor_dir);
            path.push('/');
            path.push_str(&suffix);
            PathBuf::from(path)
        }
    }

    // Strategy for generating build artifact paths
    prop_compose! {
        fn arb_build_artifact_path()
            (
                prefix in prop::option::of("[a-zA-Z0-9_/]+"),
                build_dir in prop::sample::select(vec![
                    "target/debug", "target/release", "build", "dist",
                    "__pycache__", "venv", ".tox", "cmake-build-debug", ".gradle"
                ]),
                suffix in "[a-zA-Z0-9_/.-]+",
            )
            -> PathBuf
        {
            let mut path = String::new();
            if let Some(p) = prefix {
                path.push_str(&p);
                path.push('/');
            }
            path.push_str(build_dir);
            path.push('/');
            path.push_str(&suffix);
            PathBuf::from(path)
        }
    }

    // Strategy for generating file content (reduced size for faster tests)
    prop_compose! {
        fn arb_file_content()
            (
                content_type in prop::sample::select(vec!["text", "binary", "mixed"]),
                size in 0usize..1000,  // Reduced from 10000
            )
            -> Vec<u8>
        {
            match content_type {
                "text" => {
                    let mut content = Vec::with_capacity(size);
                    for i in 0..size {
                        if i % 80 == 79 {
                            content.push(b'\n');
                        } else {
                            content.push(b'a' + ((i % 26) as u8));
                        }
                    }
                    content
                }
                "binary" => {
                    let mut content = Vec::with_capacity(size);
                    for i in 0..size {
                        content.push((i % 256) as u8);
                    }
                    content
                }
                _ => {
                    let mut content = Vec::with_capacity(size);
                    for i in 0..size {
                        if i % 100 < 80 {
                            content.push(b'a' + ((i % 26) as u8));
                        } else {
                            content.push((i % 256) as u8);
                        }
                    }
                    content
                }
            }
        }
    }

    // Strategy for generating minified-like content
    prop_compose! {
        fn arb_minified_content()
            (
                size in 100usize..500,  // Reduced from 5000
                has_signature in any::<bool>(),
            )
            -> Vec<u8>
        {
            let mut content = Vec::with_capacity(size);

            // Add minified signature if requested
            if has_signature {
                let signatures: Vec<&[u8]> = vec![
                    b"/*! jQuery",
                    b"/*! * Bootstrap",
                    b"!function(e,t){",
                    b"/*! For license information",
                    b"/** @license React",
                ];
                let sig = signatures[size % signatures.len()];
                content.extend_from_slice(sig);
            }

            // Generate high-entropy content with few newlines
            for i in 0..size {
                if i % 1000 == 999 {
                    content.push(b'\n');
                } else {
                    // High variety of characters for high entropy
                    let chars = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!@#$%^&*()_+-=[]{}|;:,.<>?";
                    content.push(chars[i % chars.len()]);
                }
            }

            content
        }
    }

    // Strategy for generating file classifier config
    prop_compose! {
        fn arb_file_classifier_config()
            (
                skip_vendor in any::<bool>(),
                max_line_length in 100usize..2000,  // Reduced from 20000
                max_file_size in 1000usize..50000,  // Reduced from 5000000
            )
            -> FileClassifierConfig
        {
            FileClassifierConfig {
                skip_vendor,
                max_line_length,
                max_file_size,
            }
        }
    }
}
