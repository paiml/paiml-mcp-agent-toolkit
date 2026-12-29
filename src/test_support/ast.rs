//! Items of a source file.

use crate::services::context::AstItem;

/// The block `impl trait_name for type_name` in `line`.
pub(crate) fn impl_item(type_name: &str, trait_name: Option<&str>, line: usize) -> AstItem {
    AstItem::Impl {
        type_name: type_name.to_string(),
        trait_name: trait_name.map(|s| s.to_string()),
        line,
    }
}
