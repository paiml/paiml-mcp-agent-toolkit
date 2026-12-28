// Core engine methods for QualityMonitorEngine
// Included by quality_monitor.rs - shares parent module scope

impl QualityMonitorEngine {
    /// Create new quality monitor
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new(config: QualityMonitorConfig) -> Self {
        Self {
            config,
            watchers: Arc::new(RwLock::new(HashMap::new())),
            metrics: Arc::new(RwLock::new(HashMap::new())),
            event_sender: None,
        }
    }

    /// Set event sender for quality notifications
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn set_event_sender(&mut self, sender: mpsc::Sender<QualityEvent>) {
        self.event_sender = Some(sender);
    }

}
