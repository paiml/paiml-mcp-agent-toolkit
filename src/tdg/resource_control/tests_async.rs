#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    async fn ask(
        controller: &PlatformResourceController,
        priority: OperationPriority,
        memory_mb: f64,
    ) -> Result<ResourceAllocation> {
        controller
            .request_resources(
                "op".to_string(),
                OperationType::Analysis,
                priority,
                memory_mb,
            )
            .await
    }

    fn with_100_mb() -> PlatformResourceController {
        PlatformResourceController::new(ResourceLimits {
            max_memory_mb: 100.0,
            ..Default::default()
        })
    }

    #[tokio::test]
    async fn a_request_over_the_memory_limit_is_refused() {
        let controller = with_100_mb();
        let refused = ask(&controller, OperationPriority::Medium, 150.0).await;
        let why = refused.err().map(|e| e.to_string()).unwrap_or_default();
        assert!(why.contains("Memory limit exceeded"), "{why:?}");
        assert!(ask(&controller, OperationPriority::Medium, 50.0)
            .await
            .is_ok());
    }

    #[tokio::test]
    async fn a_critical_request_passes_the_memory_limit() {
        let controller = with_100_mb();
        assert!(ask(&controller, OperationPriority::Critical, 150.0)
            .await
            .is_ok());
    }

    #[tokio::test]
    async fn every_decision_is_recorded() {
        let controller = with_100_mb();
        let _allowed = ask(&controller, OperationPriority::High, 50.0)
            .await
            .unwrap();
        assert!(ask(&controller, OperationPriority::Low, 150.0)
            .await
            .is_err());
        let history = controller.enforcement_history.read().await;
        let actions: Vec<_> = history.iter().map(|event| &event.action).collect();
        assert!(matches!(
            actions[..],
            [ResourceAction::Allow, ResourceAction::Reject { .. }]
        ));
    }
}
