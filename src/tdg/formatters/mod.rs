#![cfg_attr(coverage_nightly, coverage(off))]

pub(crate) mod boxdraw;
pub(crate) mod helpers;
mod human;
mod json;
mod markdown;
mod project;
pub(crate) mod ungraded;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tests_coverage;

pub use human::format_human;
pub use json::format_json;
pub use markdown::format_markdown;
pub use project::format_project;
