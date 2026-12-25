#![allow(unused)]
#![cfg_attr(coverage_nightly, coverage(off))]
//! Quality gate enforcement for roadmap tasks

use super::{DateTime, QualityGateConfig, Utc};
use anyhow::Result;
use serde::{Deserialize, Serialize};

// TaskQualityGate async validation methods and coverage parsing
include!("quality_validation.rs");

// QualityGateEnforcer implementation, QualityCheck::matches, and coverage extraction helpers

// Unit tests and property tests
