#[cfg(not(target_family = "wasm"))]
mod headless;
mod view;

use view::ArenaView;

#[cfg(target_family = "wasm")]
fn main() {
    if let Err(problem) = lindworm_app::run(ArenaView::default()) {
        panic!("{problem}");
    }
}

#[cfg(not(target_family = "wasm"))]
const USAGE: &str = "\
arena-app                                   play in a window
arena-app bot <seed>                        let the bot play, and print the recording
arena-app hashes <replay>                   print the state hash of every tick
arena-app picture <replay> <tick> <file>    save what a tick looked like as a PNG";

#[cfg(not(target_family = "wasm"))]
fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        [] => lindworm_app::run(ArenaView::default()).map(|()| String::new()),
        ["bot", seed] => number(seed).map(|seed| headless::record_bot(seed).to_text()),
        ["hashes", replay] => headless::hashes(replay),
        ["picture", replay, tick, output] => {
            number(tick).and_then(|tick| headless::picture(replay, tick, output))
        }
        _ => Err(USAGE.to_owned()),
    };
    match result {
        Ok(output) => {
            print!("{output}");
            std::process::ExitCode::SUCCESS
        }
        Err(problem) => {
            eprintln!("{problem}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn number<T: std::str::FromStr>(text: &str) -> Result<T, String> {
    text.parse().map_err(|_| format!("expected a whole number, not `{text}`"))
}
