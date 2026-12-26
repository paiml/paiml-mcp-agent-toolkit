//! What a Rust file declares: its public items with their documentation, and the names of
//! all items (GH-2725).

use syn::visit::Visit;

/// Counts over the items of one file.
#[derive(Default)]
pub(super) struct RustSurface {
    public: usize,
    documented: usize,
    named: usize,
    conventional: usize,
}

/// How rustc wants a name to be written, by the kind of the item.
#[derive(Clone, Copy)]
enum Style {
    Snake,
    Camel,
    UpperSnake,
}

impl Style {
    /// The rule of rustc's lints `non_snake_case`, `non_camel_case_types` and
    /// `non_upper_case_globals`.
    fn fits(self, name: &str) -> bool {
        let name = name.trim_start_matches("r#").trim_matches('_');
        match self {
            Self::Snake => !name.chars().any(char::is_uppercase),
            Self::UpperSnake => !name.chars().any(char::is_lowercase),
            Self::Camel => {
                let letter = |c: char| c.is_alphabetic();
                let mut pairs = name.chars().zip(name.chars().skip(1));
                !name.starts_with(char::is_lowercase)
                    && !pairs.any(|(a, b)| (a == '_' && letter(b)) || (letter(a) && b == '_'))
            }
        }
    }
}

fn share(part: usize, whole: usize) -> Option<f32> {
    (whole > 0).then(|| part as f32 / whole as f32)
}

fn is_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        let cfg_test = |attr: &syn::Attribute| {
            let args = attr.parse_args::<syn::Path>();
            args.is_ok_and(|path| path.is_ident("test"))
        };
        attr.path().is_ident("cfg") && cfg_test(attr)
    })
}

impl RustSurface {
    pub(super) fn of(file: &syn::File) -> Self {
        let mut surface = Self::default();
        surface.visit_file(file);
        surface
    }

    /// The share of the public items that have documentation. `None` without public items.
    pub(super) fn documented_share(&self) -> Option<f32> {
        share(self.documented, self.public)
    }

    /// The share of the names that follow the conventions of Rust. `None` without names.
    pub(super) fn conventional_share(&self) -> Option<f32> {
        share(self.conventional, self.named)
    }

    fn item(&mut self, vis: &syn::Visibility, attrs: &[syn::Attribute]) {
        if matches!(vis, syn::Visibility::Public(_)) {
            self.public += 1;
            let documented = attrs.iter().any(|attr| attr.path().is_ident("doc"));
            self.documented += usize::from(documented);
        }
    }

    fn name(&mut self, ident: &syn::Ident, style: Style) {
        self.named += 1;
        self.conventional += usize::from(style.fits(&ident.to_string()));
    }
}

macro_rules! count_items {
    ($($visit:ident: $item:ident, $style:ident;)*) => {$(
        fn $visit(&mut self, node: &'ast syn::$item) {
            self.item(&node.vis, &node.attrs);
            self.name(&node.ident, Style::$style);
            syn::visit::$visit(self, node);
        }
    )*};
}

impl<'ast> Visit<'ast> for RustSurface {
    count_items! {
        visit_item_struct: ItemStruct, Camel;
        visit_item_enum: ItemEnum, Camel;
        visit_item_union: ItemUnion, Camel;
        visit_item_trait: ItemTrait, Camel;
        visit_item_type: ItemType, Camel;
        visit_item_const: ItemConst, UpperSnake;
        visit_item_static: ItemStatic, UpperSnake;
        visit_impl_item_const: ImplItemConst, UpperSnake;
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.item(&node.vis, &node.attrs);
        self.name(&node.sig.ident, Style::Snake);
        syn::visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.item(&node.vis, &node.attrs);
        self.name(&node.sig.ident, Style::Snake);
        syn::visit::visit_impl_item_fn(self, node);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        self.name(&node.sig.ident, Style::Snake);
        syn::visit::visit_trait_item_fn(self, node);
    }

    /// Modules count with their names only: their documentation is in their file. The
    /// tests of a file are not part of its surface.
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if !is_test(&node.attrs) {
            self.name(&node.ident, Style::Snake);
            syn::visit::visit_item_mod(self, node);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface(source: &str) -> RustSurface {
        RustSurface::of(&syn::parse_str(source).expect("Rust"))
    }

    #[test]
    fn public_items_count_with_their_documentation() {
        let half = surface("/// A.\npub fn a() {}\npub struct B;\nfn private() {}");
        assert_eq!(half.documented_share(), Some(0.5));
        assert_eq!(
            surface("impl X { pub fn new() {} }").documented_share(),
            Some(0.0)
        );
        let tests = "#[cfg(test)]\nmod tests { pub fn helper() {} }";
        assert_eq!(surface(tests).documented_share(), None);
        assert_eq!(surface("fn private() {}").documented_share(), None);
    }

    #[test]
    fn names_are_compared_with_the_conventions_of_rustc() {
        let good = "struct HttpServer2; const MAX_LEN: u8 = 1; fn read_all() {} mod a_b {} type r#Type = u8;";
        assert_eq!(surface(good).conventional_share(), Some(1.0));
        let bad = "struct http_server; const maxLen: u8 = 1; fn ReadAll() {} struct Http_Server;";
        assert_eq!(surface(bad).conventional_share(), Some(0.0));
        assert_eq!(surface("use std::fmt;").conventional_share(), None);
    }
}
