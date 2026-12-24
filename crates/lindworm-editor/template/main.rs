//! Everything this game is made of. The editor adds new components here.

lindworm::project! {
    components {
    }
    // They run one after the other, 60 times per second.
    systems {
        lindworm::physics,
    }
}

fn main() -> std::io::Result<()> {
    lindworm::run!(World, "../scenes/main.scene")
}
