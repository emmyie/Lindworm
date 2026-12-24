use std::path::{Path, PathBuf};
use std::{env, fs, io};

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Error, Result};

pub fn files() -> Result<TokenStream> {
    let problem = |text: String| Error::new(Span::call_site(), text);
    let project = env::var("CARGO_MANIFEST_DIR").map_err(|error| problem(error.to_string()))?;
    let folder = Path::new(&project).join("pictures");
    let mut found = Vec::new();
    if folder.is_dir() {
        find(&folder, "", &mut found)
            .map_err(|error| problem(format!("{}: {error}", folder.display())))?;
    }
    found.sort();
    let files = found.iter().map(|(name, path)| {
        let path = path.to_string_lossy();
        quote!((#name, ::core::include_bytes!(#path) as &[u8]))
    });
    // Rust only notices when one of these files changes. The editor lists them in
    // this variable, so that it also notices a new one.
    Ok(quote!({
        const _: ::core::option::Option<&str> = ::core::option_env!("LINDWORM_PICTURES");
        &[#( #files ),*]
    }))
}

/// Finds PNG files with their names relative to the first folder.
fn find(folder: &Path, before: &str, found: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let name = format!("{before}{name}");
        if path.is_dir() {
            find(&path, &format!("{name}/"), found)?;
        } else if name.to_lowercase().ends_with(".png") {
            found.push((name, path));
        }
    }
    Ok(())
}
