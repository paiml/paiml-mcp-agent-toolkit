// Tests for temp_file module - included by temp_file.rs

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_worker_temp_file_creation() {
        let temp_file = WorkerTempFile::new(1, 2, None);
        assert!(temp_file
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains("pmat_w1_2.rs"));
    }

    #[tokio::test]
    async fn test_worker_temp_file_with_custom_extension() {
        let temp_file = WorkerTempFile::new(1, 2, Some("txt"));
        assert!(temp_file
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains("pmat_w1_2.txt"));

        #[tokio::test]
        async fn test_worker_temp_file_with_path() {
            let path = std::env::temp_dir().join("custom_temp_file.txt");
            let temp_file = WorkerTempFile::with_path(path.clone());
            assert_eq!(temp_file.path(), &path);
        }
    }
}
