use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Error, Fields, Result};

pub fn derive(input: &DeriveInput) -> Result<TokenStream> {
    let Data::Enum(data) = &input.data else {
        return Err(Error::new_spanned(&input.ident, "a choice must be an enum"));
    };
    let name = &input.ident;
    let mut variants = Vec::new();
    for variant in &data.variants {
        if !matches!(variant.fields, Fields::Unit) {
            return Err(Error::new_spanned(variant, "the variants of a choice cannot hold values"));
        }
        variants.push(&variant.ident);
    }
    let names: Vec<String> = variants.iter().map(ToString::to_string).collect();
    let numbers = 0_u32..;
    Ok(quote! {
        impl ::core::clone::Clone for #name {
            fn clone(&self) -> Self {
                *self
            }
        }
        impl ::core::marker::Copy for #name {}
        impl ::core::cmp::PartialEq for #name {
            fn eq(&self, other: &Self) -> bool {
                ::core::mem::discriminant(self) == ::core::mem::discriminant(other)
            }
        }
        impl ::core::cmp::Eq for #name {}
        impl ::lindworm::StateHash for #name {
            fn hash_into(&self, hasher: &mut ::lindworm::StateHasher) {
                let number: u32 = match self { #( Self::#variants => #numbers, )* };
                ::lindworm::StateHash::hash_into(&number, hasher);
            }
        }
        impl ::lindworm::FieldValue for #name {
            const KIND: ::lindworm::Kind = ::lindworm::Kind::Choice(&[#( #names ),*]);

            fn to_text(&self, _: &::lindworm::Objects) -> ::lindworm::__private::String {
                let name = match self { #( Self::#variants => #names, )* };
                ::lindworm::__private::String::from(name)
            }

            fn from_text(text: &str, _: &::lindworm::Objects) -> ::core::option::Option<Self> {
                match text {
                    #( #names => ::core::option::Option::Some(Self::#variants), )*
                    _ => ::core::option::Option::None,
                }
            }
        }
    })
}
