use crate::demo::assets::{decompress_asset, get_asset};
use crate::demo::showcase::ShowcaseGallery;
use crate::models::dag::DependencyGraph;
use crate::services::mermaid_generator::{MermaidGenerator, MermaidOptions};
use crate::services::recommendation_engine::{
    ComplexityTier, RecommendationEngine, RepositoryRecommendation,
};
use anyhow::Result;
use bytes::Bytes;
use dashmap::DashMap;
use http::{Response, StatusCode};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use super::templates::HTML_TEMPLATE;

use parking_lot::RwLock;

use bytes::BytesMut;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

// --- Struct and type definitions ---
include!("server_types.rs");

// --- HTTP server, connection handling, request/response parsing ---
include!("server_http.rs");

// --- Dashboard and static asset endpoints (incl. non-demo stubs) ---
include!("server_endpoints.rs");

// --- JSON API endpoints (summary, metrics, recommendations, etc.) ---
include!("server_api.rs");

// --- Diagram, architecture, statistics, and analysis data endpoints ---
include!("server_analysis.rs");

// --- DemoContent impl, spawn_sync, Default impls ---
include!("server_content.rs");

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
