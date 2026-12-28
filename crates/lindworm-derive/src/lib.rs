//! Derives for components and choices in Lindworm games.
//!
//! Use them through the `lindworm` crate, which the generated code refers to.

mod choice;
mod component;
mod files;

use proc_macro::TokenStream;
use syn::{Attribute, DeriveInput, Expr, ExprLit, Lit, Meta, parse_macro_input};

/// Makes a struct usable as a component.
///
/// It also implements `Default`, `Clone` and `StateHash`, so do not derive those
/// yourself. The comments on the struct and its fields are shown in the editor.
///
/// Fields may use these attributes:
///
/// - `#[default(4.5)]`: the value for a new component, instead of zero or empty.
/// - `#[range(0..=10)]`: the editor shows a slider. Rules may leave the range.
/// - `#[hidden]`: only for rules. It is not saved and can only be watched while
///   the game runs. Its type can be anything with `Default`, `Clone`,
///   `StateHash` and `Debug`.
/// - `#[name]`: a text that only rules read, such as the name of a door. The editor does
///   not offer it for translation.
#[proc_macro_derive(Component, attributes(default, range, hidden, later, name))]
pub fn component(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    component::derive(&input).unwrap_or_else(syn::Error::into_compile_error).into()
}

/// Makes a struct usable as a row of a table of data, such as an item with its price. Name
/// the table in `project!`.
///
/// As for a component, it implements `Default`, `Clone` and `StateHash`, the comments are
/// shown in the editor, `#[default(4.5)]` is for the value of a new row, and `#[name]` for a
/// text that nobody has to translate.
#[proc_macro_derive(Row, attributes(default, range, name))]
pub fn row(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    component::derive_row(&input).unwrap_or_else(syn::Error::into_compile_error).into()
}

/// Makes an enum without values usable as a field of a component.
///
/// It also implements `Clone`, `Copy`, `PartialEq`, `Eq` and `StateHash`. The
/// enum needs a `Default` too, which can be derived.
#[proc_macro_derive(Choice)]
pub fn choice(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    choice::derive(&input).unwrap_or_else(syn::Error::into_compile_error).into()
}

/// All PNG files in the folder `pictures` of the package that uses this, with their
/// names, as `&[(&str, &[u8])]`. They become part of the program.
#[proc_macro]
pub fn pictures(_: TokenStream) -> TokenStream {
    files::pictures().unwrap_or_else(syn::Error::into_compile_error).into()
}

/// The same for the WAV and OGG files in the folder `sounds`.
#[proc_macro]
pub fn sounds(_: TokenStream) -> TokenStream {
    files::sounds().unwrap_or_else(syn::Error::into_compile_error).into()
}

/// The same for the TTF and OTF files in the folder `fonts`.
#[proc_macro]
pub fn fonts(_: TokenStream) -> TokenStream {
    files::fonts().unwrap_or_else(syn::Error::into_compile_error).into()
}

/// All files in the folder `animations` of the package that uses this, with the
/// names of their pictures, as `&[(&str, &str)]`.
#[proc_macro]
pub fn animations(_: TokenStream) -> TokenStream {
    files::animations().unwrap_or_else(syn::Error::into_compile_error).into()
}

/// All files in the folder `tables` of the package that uses this, with the names of the
/// tables, as `&[(&str, &str)]`.
#[proc_macro]
pub fn tables(_: TokenStream) -> TokenStream {
    files::tables().unwrap_or_else(syn::Error::into_compile_error).into()
}

/// All files in the folder `languages` of the package that uses this, with the codes of the
/// languages, as `&[(&str, &str)]`.
#[proc_macro]
pub fn languages(_: TokenStream) -> TokenStream {
    files::languages().unwrap_or_else(syn::Error::into_compile_error).into()
}

/// The file `input.actions` of the package that uses this, as `Option<&str>`.
#[proc_macro]
pub fn actions(_: TokenStream) -> TokenStream {
    files::single("input.actions").unwrap_or_else(syn::Error::into_compile_error).into()
}

/// The same for the file `game.settings`.
#[proc_macro]
pub fn game_settings(_: TokenStream) -> TokenStream {
    files::single("game.settings").unwrap_or_else(syn::Error::into_compile_error).into()
}

/// The documentation comments, joined to one text.
fn doc(attributes: &[Attribute]) -> String {
    let mut text = String::new();
    for attribute in attributes {
        if let Meta::NameValue(pair) = &attribute.meta
            && pair.path.is_ident("doc")
            && let Expr::Lit(ExprLit { lit: Lit::Str(line), .. }) = &pair.value
        {
            let line = line.value();
            let line = line.trim();
            let separator = match (text.is_empty(), line.is_empty()) {
                (true, _) => "",
                (false, true) => "\n",
                (false, false) if text.ends_with('\n') => "",
                (false, false) => " ",
            };
            text.push_str(separator);
            text.push_str(line);
        }
    }
    text.trim().to_owned()
}

/// All files in the folder `scenes` of the package that uses this, with the names of
/// the scenes, as `&[(&str, &str)]`.
#[proc_macro]
pub fn scenes(_: TokenStream) -> TokenStream {
    files::scenes().unwrap_or_else(syn::Error::into_compile_error).into()
}
