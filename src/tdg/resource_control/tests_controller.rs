#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod controller_coverage_tests {
    use super::*;

    // ============ ResourceEnforcementStats Tests ============

    // ============ Factory Tests ============

    // ============ PlatformResourceController Tests ============

    #[test]
    fn test_controller_new_with_custom_limits() {
        let limits = ResourceLimits {
            max_memory_mb: 4096.0,
            max_cpu_utilization: 0.95,
            max_concurrent_ops: 100,
            memory_warning_threshold: 0.5,
            cpu_warning_threshold: 0.4,
            check_interval_secs: 1,
        };
        let controller = PlatformResourceController::new(limits);
        assert_eq!(controller.limits.max_memory_mb, 4096.0);
        assert_eq!(controller.limits.max_concurrent_ops, 100);
    }

    #[tokio::test]
    async fn test_estimate_resource_wait_time_empty() {
        let controller = PlatformResourceController::new(ResourceLimits::default());
        let wait_time = controller.estimate_resource_wait_time().await;
        assert_eq!(wait_time, 100); // Minimum wait
    }

    #[tokio::test]
    async fn test_estimate_operation_wait_time_available_permits() {
        let controller = PlatformResourceController::new(ResourceLimits::default());
        let wait_time = controller.estimate_operation_wait_time().await;
        assert_eq!(wait_time, 100); // Has available permits
    }

    // ============ Pressure Level Calculation Tests ============
}
