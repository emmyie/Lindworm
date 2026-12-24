//! The macros that put the files of a game into its program. They read the folders
//! `pictures`, `sounds`, `animations` and `scenes` of the package that uses them, so this one
//! has a few small files in them.

#[test]
fn the_files_of_a_package_become_parts_of_it() {
    let pictures: &[(&str, &[u8])] = lindworm_derive::pictures!();
    // Neither other files nor hidden ones are pictures.
    assert_eq!(
        pictures,
        [("dot.png", &b"stands for a picture"[..]), ("night/Moon.PNG", &b"another one"[..]),]
    );
    let sounds: &[(&str, &[u8])] = lindworm_derive::sounds!();
    assert_eq!(sounds, [("Theme.OGG", &b"more"[..]), ("jump.wav", &b"stands for a sound"[..])]);
    // Animations are named after their picture, and scenes after their file.
    assert_eq!(lindworm_derive::animations!(), &[("dot.png", "lindworm-frames 1\n")]);
    assert_eq!(lindworm_derive::scenes!(), &[("main", "lindworm-scene 1\n")]);
}
