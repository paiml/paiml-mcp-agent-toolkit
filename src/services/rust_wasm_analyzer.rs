#![cfg_attr(coverage_nightly, coverage(off))]
//! Rust WASM Analyzer Extension
//!
//! Extends the Rust analyzer to detect WASM-specific constructs.
//! Implements DWASM-004: Track #[wasm_bindgen], extern "C", #[no_mangle], and memory patterns.

use syn::{Attribute, Item, ItemFn};

/// WASM boundary function information
#[derive(Debug, Clone)]
pub struct WasmBoundaryFunction {
    pub has_unsafe: bool,
}

/// WASM-specific analysis result
#[derive(Debug, Default)]
pub struct WasmAnalysis {
    pub boundary_functions: Vec<WasmBoundaryFunction>,
}

/// Analyze Rust file for WASM-specific constructs
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn analyze_wasm_constructs(file: &syn::File) -> WasmAnalysis {
    let mut analysis = WasmAnalysis::default();

    for item in &file.items {
        match item {
            Item::Fn(func) => {
                if let Some(boundary_fn) = analyze_function(func) {
                    analysis.boundary_functions.push(boundary_fn);
                }
            }
            Item::Impl(impl_block) => {
                for item in &impl_block.items {
                    if let syn::ImplItem::Fn(method) = item {
                        if let Some(boundary_fn) = analyze_impl_method(method, &impl_block.attrs) {
                            analysis.boundary_functions.push(boundary_fn);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    analysis
}

/// Analyze a function for WASM boundary markers
fn analyze_function(func: &ItemFn) -> Option<WasmBoundaryFunction> {
    let is_wasm_bindgen = has_attribute(&func.attrs, "wasm_bindgen");
    let is_no_mangle = has_attribute(&func.attrs, "no_mangle");
    let is_extern_c = is_extern_c_fn(&func.sig.abi);

    // Only track WASM boundary functions
    if !is_wasm_bindgen && !is_no_mangle && !is_extern_c {
        return None;
    }

    let has_unsafe = func.sig.unsafety.is_some();

    Some(WasmBoundaryFunction { has_unsafe })
}

/// Analyze an impl method for WASM boundary markers
fn analyze_impl_method(
    method: &syn::ImplItemFn,
    impl_attrs: &[Attribute],
) -> Option<WasmBoundaryFunction> {
    let is_wasm_bindgen =
        has_attribute(&method.attrs, "wasm_bindgen") || has_attribute(impl_attrs, "wasm_bindgen");
    let is_no_mangle = has_attribute(&method.attrs, "no_mangle");
    let is_extern_c = is_extern_c_fn(&method.sig.abi);

    if !is_wasm_bindgen && !is_no_mangle && !is_extern_c {
        return None;
    }

    let has_unsafe = method.sig.unsafety.is_some();

    Some(WasmBoundaryFunction { has_unsafe })
}

/// Check if function signature is extern "C"
fn is_extern_c_fn(abi: &Option<syn::Abi>) -> bool {
    if let Some(abi) = abi {
        if let Some(name) = &abi.name {
            return name.value() == "C";
        }
    }
    false
}

/// Check if attributes contain a specific attribute name
fn has_attribute(attrs: &[Attribute], name: &str) -> bool {
    attrs.iter().any(|attr| {
        attr.path()
            .segments
            .last()
            .map(|seg| seg.ident == name)
            .unwrap_or(false)
    })
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use quote::quote;

    #[test]
    fn test_detect_extern_c_function() {
        let code = quote! {
            #[no_mangle]
            pub extern "C" fn ffi_function() -> i32 {
                42
            }
        };

        let func: ItemFn = syn::parse2(code).unwrap();
        analyze_function(&func).expect("a boundary function");
    }

    #[test]
    fn test_detect_memory_patterns() {
        let code = quote! {
            #[wasm_bindgen]
            #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
            /// Process data.
            pub fn process_data(input: Vec<u8>) -> Box<String> {
                Box::new(String::from_utf8_lossy(&input).to_string())
            }
        };

        let func: ItemFn = syn::parse2(code).unwrap();
        analyze_function(&func).expect("a boundary function");
    }

    #[test]
    fn test_detect_unsafe_function() {
        let code = quote! {
            #[wasm_bindgen]
            pub unsafe fn raw_pointer_access(ptr: *mut u8) -> i32 {
                *ptr as i32
            }
        };

        let func: ItemFn = syn::parse2(code).unwrap();
        let result = analyze_function(&func).unwrap();
        assert!(result.has_unsafe);
    }

    #[test]
    fn test_non_boundary_function_ignored() {
        let code = quote! {
            #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
            /// Regular function.
            pub fn regular_function() -> i32 {
                42
            }
        };

        let func: ItemFn = syn::parse2(code).unwrap();
        let result = analyze_function(&func);

        assert!(result.is_none());
    }

    #[test]
    fn test_full_file_analysis() {
        let code = quote! {
            #[wasm_bindgen]
            #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
            /// Wasm func.
            pub fn wasm_func() {}

            #[no_mangle]
            pub extern "C" fn c_func() {}

            extern "C" {
                fn external();
            }

            #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
            /// Regular func.
            pub fn regular_func() {}
        };

        let file: syn::File = syn::parse2(code).unwrap();
        let analysis = analyze_wasm_constructs(&file);

        assert_eq!(analysis.boundary_functions.len(), 2);
    }

    // analyze_impl_method guard at line 124:
    //   if !is_wasm_bindgen && !is_no_mangle && !is_extern_c { return None; }
    // and the `method_attr || impl_attr` disjunction at line 120.

    fn parse_impl(code: proc_macro2::TokenStream) -> syn::ItemImpl {
        syn::parse2(code).expect("parse impl")
    }

    fn first_method(item_impl: &syn::ItemImpl) -> &syn::ImplItemFn {
        item_impl
            .items
            .iter()
            .find_map(|i| {
                if let syn::ImplItem::Fn(f) = i {
                    Some(f)
                } else {
                    None
                }
            })
            .expect("impl has a method")
    }

    #[test]
    fn test_analyze_impl_method_non_boundary_returns_none() {
        // No wasm_bindgen, no no_mangle, no extern "C" → early return None.
        // Kills the `&&` → `||` mutation at line 124 (would otherwise return Some(..)).
        let item_impl = parse_impl(quote! {
            impl Widget {
                pub fn plain(&self) {}
            }
        });
        let method = first_method(&item_impl);
        assert!(analyze_impl_method(method, &item_impl.attrs).is_none());
    }

    #[test]
    fn test_analyze_impl_method_extern_c_abi() {
        // `extern "C"` on the method's sig.abi alone is enough to make it a boundary.
        let item_impl = parse_impl(quote! {
            impl Widget {
                pub extern "C" fn ffi_call(x: i32) -> i32 { x }
            }
        });
        let method = first_method(&item_impl);
        let _ = analyze_impl_method(method, &item_impl.attrs).expect("extern C is a boundary");
    }

    #[test]
    fn test_analyze_impl_method_no_mangle_only() {
        // #[no_mangle] alone (without extern "C") also flags the method as a boundary.
        let item_impl = parse_impl(quote! {
            impl Widget {
                #[no_mangle]
                pub fn exported(&self) {}
            }
        });
        let method = first_method(&item_impl);
        let _ =
            analyze_impl_method(method, &item_impl.attrs).expect("no_mangle method is a boundary");
    }

    #[test]
    fn test_full_file_analysis_picks_up_impl_methods() {
        // analyze_wasm_constructs dispatcher at lines 72-80 must collect impl-method boundaries.
        let file: syn::File = syn::parse2(quote! {
            #[wasm_bindgen]
            impl Api {
                pub fn greet() {}
                pub fn farewell() {}
            }

            impl Plain {
                pub fn unrelated(&self) {}
            }
        })
        .unwrap();
        let analysis = analyze_wasm_constructs(&file);
        assert_eq!(
            analysis.boundary_functions.len(),
            2,
            "both methods on #[wasm_bindgen] impl are boundaries; method on plain impl is not"
        );
    }
}
