use std::fmt::{self, Write};

use lindworm_sim::{Game, Input};

const HEADER: &str = "lindworm-replay 1";

/// The seed and every input of one run, which is enough to repeat it exactly.
///
/// The text form starts with a header. Each line after `inputs` says how many
/// ticks in a row used the same inputs, then gives one hexadecimal input per
/// player. This is an early format and will change.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Replay {
    pub game: String,
    /// The engine version that made the recording.
    pub engine: String,
    pub seed: u64,
    pub players: u32,
    /// Inputs for tick 0, then tick 1, and so on, one per player.
    inputs: Vec<u64>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ParseError {
    pub line: usize,
    pub problem: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "replay line {}: {}", self.line, self.problem)
    }
}

impl std::error::Error for ParseError {}

impl Replay {
    pub fn new<G: Game>(seed: u64) -> Replay {
        Replay {
            game: G::NAME.to_owned(),
            engine: env!("CARGO_PKG_VERSION").to_owned(),
            seed,
            players: G::PLAYERS,
            inputs: Vec::new(),
        }
    }

    /// Adds one tick.
    ///
    /// # Panics
    ///
    /// If `inputs` does not hold one input per player.
    pub fn push<I: Input>(&mut self, inputs: &[I]) {
        assert_eq!(inputs.len(), self.players as usize, "a replay needs one input per player");
        self.inputs.extend(inputs.iter().map(|input| input.to_bits()));
    }

    /// The inputs that were given during one tick, or `None` after the end.
    pub fn inputs_at<I: Input>(&self, tick: u32) -> Option<Vec<I>> {
        let inputs = self.inputs.chunks_exact(self.players as usize).nth(tick as usize)?;
        Some(inputs.iter().map(|bits| I::from_bits(*bits)).collect())
    }

    /// Keeps only the first `ticks` ticks.
    pub fn truncate(&mut self, ticks: u32) {
        self.inputs.truncate(ticks as usize * self.players as usize);
    }

    /// The inputs of each tick, in order.
    pub fn ticks<I: Input>(&self) -> impl Iterator<Item = Vec<I>> {
        self.inputs
            .chunks_exact(self.players as usize)
            .map(|tick| tick.iter().map(|bits| I::from_bits(*bits)).collect())
    }

    pub fn to_text(&self) -> String {
        let Replay { game, engine, seed, players, inputs } = self;
        let mut text = format!(
            "{HEADER}\ngame {game}\nengine {engine}\nseed {seed}\nplayers {players}\ninputs\n"
        );
        let ticks: Vec<&[u64]> = inputs.chunks_exact(*players as usize).collect();
        for run in ticks.chunk_by(|a, b| a == b) {
            write!(text, "{}", run.len()).expect("writing to a string cannot fail");
            for bits in run[0] {
                write!(text, " {bits:x}").expect("writing to a string cannot fail");
            }
            text.push('\n');
        }
        text
    }

    /// Reads the text written by [`Replay::to_text`].
    ///
    /// # Errors
    ///
    /// If the text is not a valid recording. The error names the line.
    pub fn parse(text: &str) -> Result<Replay, ParseError> {
        let mut lines = text.lines().zip(1..);
        let mut field = |name: &str| -> Result<String, ParseError> {
            let (line, number) = lines.next().unwrap_or(("", 0));
            match line.strip_prefix(name) {
                Some(value) => Ok(value.trim().to_owned()),
                None => Err(error(number, format!("expected `{name}`, found `{line}`"))),
            }
        };
        field(HEADER)?;
        let game = field("game ")?;
        let engine = field("engine ")?;
        let seed = number(&field("seed ")?, 4)?;
        let players = number(&field("players ")?, 5)?;
        if players == 0 {
            return Err(error(5, "a replay needs at least one player".to_owned()));
        }
        field("inputs")?;

        let mut inputs = Vec::new();
        for (line, line_number) in lines {
            let mut words = line.split_whitespace();
            let repeat: u32 = number(words.next().unwrap_or(""), line_number)?;
            let tick = words
                .map(|word| u64::from_str_radix(word, 16))
                .collect::<Result<Vec<u64>, _>>()
                .map_err(|_| error(line_number, format!("inputs must be hexadecimal: `{line}`")))?;
            if tick.len() != players as usize {
                let found = tick.len();
                return Err(error(
                    line_number,
                    format!("expected {players} inputs, found {found}"),
                ));
            }
            (0..repeat).for_each(|_| inputs.extend(&tick));
        }
        Ok(Replay { game, engine, seed, players, inputs })
    }
}

fn error(line: usize, problem: String) -> ParseError {
    ParseError { line, problem }
}

fn number<T: std::str::FromStr>(text: &str, line: usize) -> Result<T, ParseError> {
    text.parse().map_err(|_| error(line, format!("expected a whole number, found `{text}`")))
}
