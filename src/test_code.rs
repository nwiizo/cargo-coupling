//! Keep dependency collection and design evidence on the same source items.

use syn::{Attribute, File, Item, ItemMod};

pub(crate) fn has_test_attribute(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path()
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "test")
    })
}

pub(crate) fn has_cfg_test_attribute(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .parse_args::<syn::Path>()
                .is_ok_and(|path| path.is_ident("test"))
    })
}

pub(crate) fn is_test_module(item: &ItemMod) -> bool {
    item.ident == "tests" || has_cfg_test_attribute(&item.attrs)
}

/// Filter before resolving imports and deduplicating references. Keeping the
/// original syntax nodes preserves the location of the first production use.
pub(crate) fn parse_source(source: &str, exclude_tests: bool) -> syn::Result<File> {
    let mut file = syn::parse_file(source)?;
    if exclude_tests {
        if has_cfg_test_attribute(&file.attrs) {
            file.items.clear();
        } else {
            file.items.retain_mut(keep_item);
        }
    }
    Ok(file)
}

fn keep_item(item: &mut Item) -> bool {
    let attrs = match item {
        Item::Mod(module) => {
            if is_test_module(module) {
                return false;
            }
            if let Some((_, items)) = &mut module.content {
                items.retain_mut(keep_item);
            }
            return true;
        }
        Item::Fn(function) if has_test_attribute(&function.attrs) => return false,
        Item::Impl(block) => {
            block.items.retain(|child| {
                !matches!(child, syn::ImplItem::Fn(method) if has_cfg_test_attribute(&method.attrs))
            });
            &block.attrs
        }
        Item::Trait(block) => {
            block.items.retain(|child| {
                !matches!(child, syn::TraitItem::Fn(method) if has_cfg_test_attribute(&method.attrs))
            });
            &block.attrs
        }
        Item::Fn(value) => &value.attrs,
        Item::Use(value) => &value.attrs,
        Item::Struct(value) => &value.attrs,
        Item::Enum(value) => &value.attrs,
        Item::Type(value) => &value.attrs,
        Item::Const(value) => &value.attrs,
        Item::Static(value) => &value.attrs,
        Item::Union(value) => &value.attrs,
        Item::Macro(value) => &value.attrs,
        Item::ExternCrate(value) => &value.attrs,
        Item::ForeignMod(value) => &value.attrs,
        Item::TraitAlias(value) => &value.attrs,
        _ => return true,
    };
    !has_cfg_test_attribute(attrs)
}
