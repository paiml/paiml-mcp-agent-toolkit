/// State persistence manager
pub struct StatePersistence {
    /// Path to state file
    state_file: PathBuf,

    /// Current state
    state: Arc<RwLock<AgentState>>,

    /// Auto-save interval in seconds
    auto_save_interval: u64,
}

impl StatePersistence {
    /// Create new state persistence manager
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(state_dir: impl AsRef<Path>) -> Result<Self> {
        let state_file = state_dir.as_ref().join("agent_state.json");

        let state = if state_file.exists() {
            Self::load_from_file(&state_file)?
        } else {
            AgentState::default()
        };

        Ok(Self {
            state_file,
            state: Arc::new(RwLock::new(state)),
            auto_save_interval: 60, // Save every minute
        })
    }

    /// Load state from file
    fn load_from_file(path: &Path) -> Result<AgentState> {
        let contents = std::fs::read_to_string(path).context("Failed to read state file")?;

        serde_json::from_str(&contents).context("Failed to deserialize state")
    }

    /// Start auto-save task
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn start_auto_save(&self) {
        let state_file = self.state_file.clone();
        let state = self.state.clone();
        let interval = self.auto_save_interval;

        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(interval));

            loop {
                interval.tick().await;

                // Save state
                if let Ok(state) = state.read().await.to_json() {
                    if let Err(e) = fs::write(&state_file, state).await {
                        tracing::error!("Failed to auto-save state: {}", e);
                    } else {
                        tracing::debug!("State auto-saved");
                    }
                }
            }
        });
    }

    /// Get current state
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn get_state(&self) -> AgentState {
        self.state.read().await.clone()
    }

}
