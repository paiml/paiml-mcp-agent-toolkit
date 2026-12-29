//! Fixtures that the tests of more than one module use.

mod ast;
mod cargo;
mod files;
mod git;
mod github;
mod kani;
mod roadmap;
#[cfg(feature = "typescript-ast-swc")]
mod typescript;
mod wasm;

pub(crate) use ast::impl_item;
pub(crate) use cargo::{write_crate, write_rust_project};
pub(crate) use files::{folder_with, write_crate_with_test};
pub(crate) use files::{read_source, rust_files_below, write_file, write_work_file};
pub(crate) use git::git;
pub(crate) use github::Answers;
pub(crate) use kani::check_kani_claim;
pub(crate) use roadmap::{
    add_ticket, edit_title, line_of_nth_occurrence, project_with_roadmap, project_with_two_tickets,
    roadmap_path, write_roadmap, TWO_TICKETS,
};
#[cfg(feature = "typescript-ast-swc")]
pub(crate) use typescript::parse_typescript;
pub(crate) use wasm::{mixed_instructions_wasm, push_section, push_u32_leb, simple_function_wasm};
