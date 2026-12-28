use anyhow::Result;
use pmat::tdg::{AdaptiveThresholdFactory, TieredStorageFactory};

#[tokio::main]
async fn main() -> Result<()> {
    println!("TDG System Demonstration (Simplified)");
    println!("=====================================\n");

    demo_storage_backends().await?;
    demo_adaptive_thresholds().await?;

    println!("All TDG system components demonstrated successfully!");
    Ok(())
}

/// Demonstrate storage backends
async fn demo_storage_backends() -> Result<()> {
    println!("1. Storage Backends");
    println!("------------------");

    let temp_dir = tempfile::TempDir::new()?;
    let _storage = TieredStorageFactory::create_at_path(temp_dir.path())?;

    println!("✓ Tiered storage created successfully");
    println!("✓ Storage backend configured\n");

    Ok(())
}

/// Demonstrate adaptive thresholds
async fn demo_adaptive_thresholds() -> Result<()> {
    println!("2. Adaptive Thresholds");
    println!("---------------------");

    let _adaptive = AdaptiveThresholdFactory::create_default();
    println!("✓ Adaptive threshold manager created");
    println!("✓ Threshold management ready\n");

    Ok(())
}
