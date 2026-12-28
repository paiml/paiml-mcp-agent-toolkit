#![cfg_attr(coverage_nightly, coverage(off))]
//! Service Registry for Dependency Injection and Service Management
//!
//! This module provides a centralized service registry for managing and accessing
//! various analysis services. It follows the dependency injection pattern to
//! enable flexible service composition and testing.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Service registry for dependency injection
#[derive(Clone)]
pub struct ServiceRegistry {
    services: Arc<RwLock<HashMap<TypeId, Box<dyn Any + Send + Sync>>>>,
    service_names: Arc<RwLock<HashMap<TypeId, &'static str>>>,
}

impl ServiceRegistry {
    /// Create a new service registry
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self {
            services: Arc::new(RwLock::new(HashMap::new())),
            service_names: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

impl Default for ServiceRegistry {
    fn default() -> Self {
        Self::new()
    }
}
