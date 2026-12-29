use std::path::{Path, PathBuf};
use std::{env, fs, io};

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Error, Result};

pub fn pictures() -> Result<TokenStream> {
    contents("pictures", |name| name.to_lowercase().ends_with(".png"))
}

pub fn sounds() -> Result<TokenStream> {
    contents("sounds", |name| {
        let name = name.to_lowercase();
        name.ends_with(".wav") || name.ends_with(".ogg")
    })
}

pub fn fonts() -> Result<TokenStream> {
    contents("fonts", |name| {
        let name = name.to_lowercase();
        name.ends_with(".ttf") || name.ends_with(".otf")
    })
}

/// The names of files, and what is in them.
fn contents(folder: &str, is_wanted: fn(&str) -> bool) -> Result<TokenStream> {
    let files = files(folder, is_wanted)?.into_iter();
    let files = files.map(|(name, path)| quote!((#name, ::core::include_bytes!(#path) as &[u8])));
    Ok(list(files))
}

pub fn animations() -> Result<TokenStream> {
    const ENDING: &str = ".frames";
    let files = files("animations", |name| name.to_lowercase().ends_with(ENDING))?;
    let files = files.into_iter().map(|(name, path)| {
        let picture = &name[..name.len() - ENDING.len()];
        quote!((#picture, ::core::include_str!(#path)))
    });
    Ok(list(files))
}

pub fn scenes() -> Result<TokenStream> {
    const ENDING: &str = ".scene";
    let files = files("scenes", |name| name.to_lowercase().ends_with(ENDING))?;
    let files = files.into_iter().map(|(name, path)| {
        let scene = &name[..name.len() - ENDING.len()];
        quote!((#scene, ::core::include_str!(#path)))
    });
    Ok(list(files))
}

pub fn languages() -> Result<TokenStream> {
    const ENDING: &str = ".language";
    let files = files("languages", |name| name.to_lowercase().ends_with(ENDING))?;
    let files = files.into_iter().map(|(name, path)| {
        let code = &name[..name.len() - ENDING.len()];
        quote!((#code, ::core::include_str!(#path)))
    });
    Ok(list(files))
}

pub fn tables() -> Result<TokenStream> {
    const ENDING: &str = ".table";
    let files = files("tables", |name| name.to_lowercase().ends_with(ENDING))?;
    let files = files.into_iter().map(|(name, path)| {
        let table = &name[..name.len() - ENDING.len()];
        quote!((#table, ::core::include_str!(#path)))
    });
    Ok(list(files))
}

/// A file right in the project, if it has one with this name.
pub fn single(name: &str) -> Result<TokenStream> {
    let path = project()?.join(name);
    let path = path.is_file().then(|| path.to_string_lossy().into_owned());
    let file = match path {
        Some(path) => quote!(::core::option::Option::Some(::core::include_str!(#path))),
        None => quote!(::core::option::Option::None),
    };
    Ok(noticed(file))
}

fn list(files: impl Iterator<Item = TokenStream>) -> TokenStream {
    noticed(quote!(&[#( #files ),*]))
}

/// Rust only notices when one of these files changes. The editor lists them in a
/// variable, so that it also notices a new one.
fn noticed(files: TokenStream) -> TokenStream {
    quote!({
        const _: ::core::option::Option<&str> = ::core::option_env!("LINDWORM_FILES");
        #files
    })
}

fn project() -> Result<PathBuf> {
    let folder = env::var("CARGO_MANIFEST_DIR");
    let folder = folder.map_err(|error| Error::new(Span::call_site(), error.to_string()))?;
    Ok(PathBuf::from(folder))
}

/// The files in a folder of the project, with their names relative to it.
fn files(folder: &str, is_wanted: fn(&str) -> bool) -> Result<Vec<(String, String)>> {
    let folder = project()?.join(folder);
    let found = files_in(&folder, is_wanted)
        .map_err(|error| Error::new(Span::call_site(), format!("{}: {error}", folder.display())))?;
    let files = found.into_iter().map(|(name, path)| (name, path.to_string_lossy().into_owned()));
    Ok(files.collect())
}

/// In the order of their names, because each disk lists them in another one.
fn files_in(folder: &Path, is_wanted: fn(&str) -> bool) -> io::Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    if folder.is_dir() {
        find(folder, "", is_wanted, &mut Vec::new(), &mut found)?;
    }
    found.sort();
    Ok(found)
}

/// `before` is what the names in this folder start with, and `around` are the folders
/// that it is in.
fn find(
    folder: &Path,
    before: &str,
    is_wanted: fn(&str) -> bool,
    around: &mut Vec<PathBuf>,
    found: &mut Vec<(String, PathBuf)>,
) -> io::Result<()> {
    let real = folder.canonicalize()?;
    if around.contains(&real) {
        // A link that leads back would never end.
        return Ok(());
    }
    around.push(real);
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Some programs keep files of their own next to those they open.
        if name.starts_with('.') {
            continue;
        }
        let name = format!("{before}{name}");
        if path.is_dir() {
            find(&path, &format!("{name}/"), is_wanted, around, found)?;
        } else if is_wanted(&name) && path.exists() {
            // The editor tells about links that lead nowhere.
            found.push((name, path));
        }
    }
    around.pop();
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::process;

    use super::*;

    /// Some disks list the oldest file first, some the newest, and others go by a number
    /// that is made from the name. So these are made in a mixed order.
    #[test]
    fn files_are_in_the_order_of_their_names_on_every_disk() {
        let folder = env::temp_dir().join(format!("lindworm-files-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        let names: Vec<String> = (10..60).map(|number| format!("{number}.scene")).collect();
        for index in 0..names.len() {
            let name = &names[index * 7 % names.len()];
            fs::write(folder.join(name), "").unwrap();
        }
        let found = files_in(&folder, |name| name.ends_with(".scene")).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert!(found.iter().map(|(name, _)| name).eq(&names), "{found:?}");
    }
}
