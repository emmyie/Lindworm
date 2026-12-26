use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::ParseStream;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{
    Attribute, Data, DeriveInput, Error, Expr, Field, Fields, Ident, Lit, Result, Token, Type,
};

use crate::doc;

struct Parsed<'a> {
    name: &'a Ident,
    label: String,
    kind: &'a Type,
    doc: String,
    default: TokenStream,
    range: TokenStream,
    is_hidden: bool,
    is_later: bool,
    is_name: bool,
}

/// A row is like a component that no object has.
pub fn derive_row(input: &DeriveInput) -> Result<TokenStream> {
    let (name, component) = (&input.ident, derive(input)?);
    Ok(quote! {
        #component
        impl ::lindworm::Row for #name {}
    })
}

pub fn derive(input: &DeriveInput) -> Result<TokenStream> {
    let Data::Struct(data) = &input.data else {
        return Err(Error::new_spanned(&input.ident, "a component or a row must be a struct"));
    };
    if !input.generics.params.is_empty() {
        return Err(Error::new_spanned(&input.generics, "a component or a row cannot be generic"));
    }
    let fields = match &data.fields {
        Fields::Named(fields) => fields.named.iter().map(parse).collect::<Result<Vec<_>>>()?,
        Fields::Unit => Vec::new(),
        Fields::Unnamed(fields) => {
            return Err(Error::new_spanned(
                fields,
                "the fields of a component or a row need names",
            ));
        }
    };

    let name = &input.ident;
    let about = doc(&input.attrs);
    let infos = fields.iter().map(info);
    let (names, defaults): (Vec<_>, Vec<_>) =
        fields.iter().map(|field| (field.name, &field.default)).unzip();
    let hashes = fields.iter().map(hash);
    let readers = fields.iter().map(reader);
    let writers = fields.iter().filter(|field| !field.is_hidden).map(writer);
    Ok(quote! {
        impl ::core::default::Default for #name {
            fn default() -> Self {
                Self { #( #names: #defaults, )* }
            }
        }
        impl ::core::clone::Clone for #name {
            fn clone(&self) -> Self {
                Self { #( #names: ::core::clone::Clone::clone(&self.#names), )* }
            }
        }
        impl ::lindworm::StateHash for #name {
            fn hash_into(&self, hasher: &mut ::lindworm::StateHasher) {
                #( #hashes )*
            }
        }
        impl ::lindworm::Component for #name {
            const DOC: &'static str = #about;
            const FIELDS: &'static [::lindworm::Field] = &[#( #infos ),*];

            fn read(
                &self,
                field: &str,
                objects: &::lindworm::Objects,
            ) -> ::core::option::Option<::lindworm::__private::String> {
                match field {
                    #( #readers )*
                    _ => ::core::option::Option::None,
                }
            }

            fn write(
                &mut self,
                field: &str,
                text: &str,
                objects: &::lindworm::Objects,
            ) -> ::core::result::Result<(), ::lindworm::__private::String> {
                match field {
                    #( #writers )*
                    _ => ::core::result::Result::Err(::lindworm::__private::unknown_field(field)),
                }
            }
        }
    })
}

fn parse(field: &Field) -> Result<Parsed<'_>> {
    let name =
        field.ident.as_ref().ok_or_else(|| Error::new_spanned(field, "a field needs a name"))?;
    let mut default = quote!(::core::default::Default::default());
    let mut range = quote!(::core::option::Option::None);
    let (mut is_hidden, mut is_later, mut is_name) = (false, false, false);
    for attribute in &field.attrs {
        if attribute.path().is_ident("default") {
            default = parse_default(attribute, &field.ty)?;
        } else if attribute.path().is_ident("range") {
            range = parse_range(attribute)?;
        } else if attribute.path().is_ident("hidden") {
            attribute.meta.require_path_only()?;
            is_hidden = true;
        } else if attribute.path().is_ident("later") {
            attribute.meta.require_path_only()?;
            is_later = true;
        } else if attribute.path().is_ident("name") {
            attribute.meta.require_path_only()?;
            is_name = true;
        }
    }
    let label = name.to_string();
    let label = label.strip_prefix("r#").unwrap_or(&label).to_owned();
    let (kind, doc) = (&field.ty, doc(&field.attrs));
    Ok(Parsed { name, label, kind, doc, default, range, is_hidden, is_later, is_name })
}

/// Plain numbers and texts are turned into the type of the field.
fn parse_default(attribute: &Attribute, kind: &Type) -> Result<TokenStream> {
    let values = attribute.parse_args_with(Punctuated::<Expr, Token![,]>::parse_terminated)?;
    let values: Vec<&Expr> = values.iter().collect();
    let type_name = match kind {
        Type::Path(path) => path.path.segments.last().map(|last| last.ident.to_string()),
        _ => None,
    };
    Ok(match (type_name.as_deref(), values.as_slice()) {
        (Some("Fx"), [value]) if is_literal(value) => quote!(::lindworm::fx!(#value)),
        (Some("Vec2"), [x, y]) if is_literal(x) && is_literal(y) => {
            quote!(::lindworm::Vec2::new(::lindworm::fx!(#x), ::lindworm::fx!(#y)))
        }
        (Some("Angle"), [value]) if is_literal(value) => quote!(::lindworm::Angle::degrees(#value)),
        (Some("Color"), [value]) if is_literal(value) => quote!(::lindworm::Color::hex(#value)),
        (Some("Timer"), [value]) if is_literal(value) => {
            quote!(::lindworm::Timer::of(::lindworm::fx!(#value)))
        }
        (Some("String" | "RowOf"), [value]) => quote!(::core::convert::From::from(#value)),
        (_, [value]) => quote!(#value),
        _ => {
            return Err(Error::new(
                attribute.span(),
                "expected one value, such as #[default(4.5)]",
            ));
        }
    })
}

fn is_literal(value: &Expr) -> bool {
    match value {
        Expr::Lit(_) => true,
        Expr::Unary(unary) => matches!(*unary.expr, Expr::Lit(_)),
        _ => false,
    }
}

fn parse_range(attribute: &Attribute) -> Result<TokenStream> {
    // Not as an `Expr`: that would take in the whole range, but only if another
    // crate switches on the feature `full` of `syn`.
    let number = |input: ParseStream| -> Result<TokenStream> {
        let minus: Option<Token![-]> = input.parse()?;
        let number: Lit = input.parse()?;
        Ok(quote!(#minus #number))
    };
    let ends = attribute.parse_args_with(|input: ParseStream| {
        let start = number(input)?;
        input.parse::<Token![..=]>()?;
        Ok((start, number(input)?))
    });
    let (start, end) = ends.map_err(|_| {
        Error::new(attribute.span(), "expected two numbers, such as #[range(0..=10)]")
    })?;
    Ok(quote! {
        ::core::option::Option::Some([::lindworm::fx!(#start), ::lindworm::fx!(#end)])
    })
}

/// A field that came later is only in the hash if it is used, so that games keep the hashes
/// that they stored before.
fn hash(field: &Parsed) -> TokenStream {
    let Parsed { name, label, default, is_later, .. } = field;
    let hash = quote!(::lindworm::StateHash::hash_into(&self.#name, hasher););
    if !is_later {
        return hash;
    }
    quote! {
        if self.#name != #default {
            hasher.write(#label.as_bytes());
            #hash
        }
    }
}

fn info(field: &Parsed) -> TokenStream {
    let Parsed { label, kind, doc, range, is_hidden, is_name, .. } = field;
    let kind = if *is_hidden {
        quote!(::lindworm::Kind::Hidden)
    } else if *is_name {
        quote!(<#kind as ::lindworm::FieldValue>::KIND.as_name())
    } else {
        quote!(<#kind as ::lindworm::FieldValue>::KIND)
    };
    quote!(::lindworm::Field { name: #label, doc: #doc, kind: #kind, range: #range })
}

fn reader(field: &Parsed) -> TokenStream {
    let Parsed { name, label, is_hidden, .. } = field;
    let text = if *is_hidden {
        quote!(::lindworm::__private::format!("{:?}", self.#name))
    } else {
        quote!(::lindworm::FieldValue::to_text(&self.#name, objects))
    };
    quote!(#label => ::core::option::Option::Some(#text),)
}

fn writer(field: &Parsed) -> TokenStream {
    let Parsed { name, label, .. } = field;
    quote!(#label => ::lindworm::__private::write_field(&mut self.#name, text, objects),)
}
