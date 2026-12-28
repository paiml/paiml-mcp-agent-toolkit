// MCP Server Quality Gates & Monitor - included by mcp_server.rs

impl ClaudeCodeAgentMcpServer {

    /// Run quality monitoring background task
    async fn run_quality_monitor(
        mut self,
        mut rx: mpsc::Receiver<QualityMonitorCommand>,
    ) -> Result<()> {
        info!("Starting quality monitoring background task");

        let mut monitoring_tasks: HashMap<String, tokio::task::JoinHandle<()>> = HashMap::new();

        while let Some(command) = rx.recv().await {
            match command {
                QualityMonitorCommand::StartMonitoring {
                    project_path,
                    config,
                } => {
                    info!("Monitor: Starting monitoring for {:?}", project_path);
                    self.monitored_projects
                        .insert(config.name.clone(), (*config).clone());

                    let project_id = config.name.clone();
                    let path = project_path.clone();
                    let analysis_service = self.analysis_service.clone();
                    let _quality_gate_service = self.quality_gate_service.clone();

                    let task = tokio::spawn(async move {
                        let mut interval =
                            tokio::time::interval(tokio::time::Duration::from_secs(60));
                        loop {
                            interval.tick().await;
                            let input = AnalysisInput {
                                operation: AnalysisOperation::All,
                                path: path.clone(),
                                options: AnalysisOptions::default(),
                            };
                            if let Ok(_result) = analysis_service.process(input).await {
                                info!("Monitor: Analysis completed for {}", project_id);
                            }
                        }
                    });

                    monitoring_tasks.insert(config.name.clone(), task);
                }
                QualityMonitorCommand::StopMonitoring { project_id } => {
                    info!("Monitor: Stopping monitoring for {}", project_id);
                    self.monitored_projects.remove(&project_id);
                    if let Some(task) = monitoring_tasks.remove(&project_id) {
                        task.abort();
                    }
                }
                QualityMonitorCommand::GetStatus {
                    project_id,
                    response_tx,
                } => {
                    debug!("Monitor: Getting status for {}", project_id);
                    let result = self
                        .monitored_projects
                        .get(&project_id)
                        .and_then(|p| p.last_analysis.clone());
                    let _ = (*response_tx).send(result);
                }
                QualityMonitorCommand::Shutdown => {
                    info!("Monitor: Shutting down");
                    for (_id, task) in monitoring_tasks {
                        task.abort();
                    }
                    break;
                }
            }
        }

        Ok(())
    }
}
