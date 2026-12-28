#![cfg_attr(coverage_nightly, coverage(off))]
//! Daemon lifecycle management: creation, startup, shutdown.

use anyhow::Result;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;
use tokio::sync::{mpsc, RwLock};
use tracing::info;

use super::super::mcp_server::ClaudeCodeAgentMcpServer;
use super::super::state_persistence::StatePersistence;
use super::types::{DaemonConfig, DaemonState, DaemonStatus};

/// Background daemon for the Claude Code agent
pub struct AgentDaemon {
    /// Daemon configuration
    pub(super) config: DaemonConfig,

    /// MCP server instance
    pub(super) mcp_server: Option<ClaudeCodeAgentMcpServer>,

    /// Daemon state
    pub(super) state: Arc<RwLock<DaemonState>>,

    /// State persistence
    pub(super) persistence: Option<StatePersistence>,

    /// Shutdown signal sender
    pub(super) shutdown_tx: Option<mpsc::Sender<()>>,
}

impl AgentDaemon {
    /// Create new daemon instance
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new(config: DaemonConfig) -> Self {
        Self {
            config,
            mcp_server: None,
            state: Arc::new(RwLock::new(DaemonState {
                status: DaemonStatus::Stopped,
                started_at: SystemTime::now(),
                last_health_check: SystemTime::now(),
                active_projects: 0,
                memory_usage_mb: 0,
                restart_count: 0,
            })),
            persistence: None,
            shutdown_tx: None,
        }
    }

    /// Start the daemon
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn start(&mut self) -> Result<()> {
        info!(
            "Starting Claude Code Agent Daemon v{}",
            self.config.agent.version
        );

        // Update state
        {
            let mut state = self.state.write().await;
            state.status = DaemonStatus::Starting;
            state.started_at = SystemTime::now();
        }

        // Create shutdown channel
        let (shutdown_tx, shutdown_rx) = mpsc::channel(1);
        self.shutdown_tx = Some(shutdown_tx);

        // Initialize components
        self.initialize_components().await?;

        // Update state to running
        {
            let mut state = self.state.write().await;
            state.status = DaemonStatus::Running;
        }

        info!("Claude Code Agent Daemon started successfully");

        // Run main daemon loop
        self.run_daemon_loop(shutdown_rx).await
    }

    /// Initialize daemon components
    async fn initialize_components(&mut self) -> Result<()> {
        info!("Initializing daemon components");

        // Create MCP server
        let mcp_server = ClaudeCodeAgentMcpServer::new(self.config.agent.clone());

        // Initialize state persistence
        let state_dir = PathBuf::from(&self.config.daemon.working_directory).join(".pmat_state");
        let persistence = StatePersistence::new(&state_dir)?;
        persistence.start_auto_save().await;

        // Restore previous state if available
        let saved_state = persistence.get_state().await;
        info!(
            "Restored {} monitored projects from persistent state",
            saved_state.monitored_projects.len()
        );

        // Store components
        self.mcp_server = Some(mcp_server);
        self.persistence = Some(persistence);

        Ok(())
    }
}

#[cfg(test)]
impl AgentDaemon {
    /// Get current daemon state
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn get_state(&self) -> DaemonState {
        self.state.read().await.clone()
    }
}
