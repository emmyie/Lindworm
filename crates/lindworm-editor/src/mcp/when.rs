//! Conditions such as `< 20`, and the ticks where a value fulfills one.

use std::cmp::Ordering;
use std::fmt::Write;

use super::values::summary;

const MOST_SPANS: usize = 30;

fn wrong(typed: &str) -> String {
    format!(
        "`when` is such as `< 20`, `= true`, `!= nothing` or, for a vector, `x > 3` or `y < -5`, \
         not `{typed}`."
    )
}

pub struct Condition {
    typed: String,
    /// For a vector, which of its numbers is meant.
    axis: Option<usize>,
    relation: &'static str,
    limit: String,
}

impl Condition {
    pub fn parse(typed: &str) -> Result<Condition, String> {
        let typed = typed.trim();
        let (axis, rest) = match typed.strip_prefix('x') {
            Some(rest) => (Some(0), rest),
            None => typed.strip_prefix('y').map_or((None, typed), |rest| (Some(1), rest)),
        };
        let rest = rest.trim_start();
        // The longer ones first, as `<` is the start of `<=`.
        let relation =
            ["<=", ">=", "!=", "<", ">", "="].into_iter().find(|it| rest.starts_with(it));
        let relation = relation.ok_or_else(|| wrong(typed))?;
        // Some write `==`.
        let limit = rest[relation.len()..].trim_start_matches('=').trim();
        let is_order = relation.starts_with(['<', '>']);
        if limit.is_empty() || is_order && limit.parse::<f64>().is_err() {
            return Err(wrong(typed));
        }
        let limit = if limit == "nothing" { "" } else { limit }.to_owned();
        Ok(Condition { typed: typed.to_owned(), axis, relation, limit })
    }

    /// A vector as a whole is neither larger nor smaller than a number.
    ///
    /// # Errors
    ///
    /// If it asks for that, and does not say which of the two numbers is meant.
    pub fn check_vector(&self) -> Result<(), String> {
        match self.axis.is_none() && self.relation.starts_with(['<', '>']) {
            true => Err(wrong(&self.typed)),
            false => Ok(()),
        }
    }

    fn part<'a>(&self, text: &'a str) -> &'a str {
        self.axis.map_or(text, |axis| text.split(' ').nth(axis).unwrap_or_default())
    }

    fn holds(&self, text: &str) -> bool {
        let text = self.part(text);
        let order = match (text.parse::<f64>(), self.limit.parse::<f64>()) {
            (Ok(value), Ok(limit)) => value.partial_cmp(&limit),
            _ => (text == self.limit).then_some(Ordering::Equal),
        };
        match self.relation {
            "<" => order == Some(Ordering::Less),
            "<=" => matches!(order, Some(Ordering::Less | Ordering::Equal)),
            ">" => order == Some(Ordering::Greater),
            ">=" => matches!(order, Some(Ordering::Greater | Ordering::Equal)),
            "!=" => order != Some(Ordering::Equal),
            _ => order == Some(Ordering::Equal),
        }
    }

    /// Lists when it holds. `values` has one entry for each tick from `first` on, or
    /// nothing where the object or its component was not there.
    pub fn tell(&self, title: &str, values: &[Option<&str>], first: u32) -> String {
        let mut text = format!("{title} {}: ", self.typed);
        let spans = self.spans(values);
        if spans.is_empty() {
            let there: Vec<&str> = values.iter().flatten().map(|text| self.part(text)).collect();
            let known = if there.is_empty() { "not there".to_owned() } else { summary(&there) };
            let _ = writeln!(text, "never. Over these ticks, it was: {known}.");
            return text;
        }
        let _ = writeln!(text, "{}", if spans.len() == 1 { "once" } else { "several times" });
        for (start, end) in spans.iter().take(MOST_SPANS) {
            let value = self.part(values[*start].unwrap_or_default());
            let value = if value.is_empty() { "nothing" } else { value };
            let ticks = match (start == end, end + 1 == values.len()) {
                (_, true) => format!("from tick {} to the end", first as usize + start),
                (true, _) => format!("in tick {}", first as usize + start),
                _ => format!("from tick {} to {}", first as usize + start, first as usize + end),
            };
            let _ = writeln!(text, "  {ticks}, beginning with {value}");
        }
        if spans.len() > MOST_SPANS {
            let last = first as usize + spans[spans.len() - 1].0;
            let rest = spans.len() - MOST_SPANS;
            let _ = writeln!(text, "  ... and {rest} more times, the last from tick {last} on");
        }
        text
    }

    /// The first and the last place of each time that it holds.
    fn spans(&self, values: &[Option<&str>]) -> Vec<(usize, usize)> {
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for (place, value) in values.iter().enumerate() {
            if !value.is_some_and(|text| self.holds(text)) {
                continue;
            }
            match spans.last_mut() {
                Some((_, end)) if *end + 1 == place => *end = place,
                _ => spans.push((place, place)),
            }
        }
        spans
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(condition: &str, values: &[&str]) -> String {
        let there = values.iter().map(|text| (*text != "gone").then_some(*text));
        let values: Vec<Option<&str>> = there.collect();
        Condition::parse(condition).unwrap().tell("Hero.life.now", &values, 100)
    }

    #[test]
    fn it_lists_each_time_that_it_holds() {
        assert_eq!(
            told("< 20", &["30", "19.5", "3", "20", "100", "9", "gone", "-1", "0"]),
            "Hero.life.now < 20: several times\n  from tick 101 to 102, beginning with 19.5\n  \
             in tick 105, beginning with 9\n  from tick 107 to the end, beginning with -1\n"
        );
        assert_eq!(
            told(">=100", &["99", "100", "0"]),
            "Hero.life.now >=100: once\n  in tick 101, beginning with 100\n"
        );
    }

    #[test]
    fn it_works_with_texts_and_parts_of_vectors() {
        let starts = |text: &str| text.matches("beginning with").count();
        assert_eq!(starts(&told("== true", &["false", "true", "false", "true"])), 2);
        assert_eq!(starts(&told("!= nothing", &["", "Moth", ""])), 1);
        assert_eq!(starts(&told("= 1", &["1.0", "1"])), 1, "numbers are not compared as texts");
        let low = told("y < -5", &["1 0", "2 -5.5"]);
        assert!(low.contains("from tick 101 to the end, beginning with -5.5"), "{low}");
        assert_eq!(starts(&told("x > 1", &["1 9", "2 9"])), 1);
    }

    #[test]
    fn it_tells_what_there_was_instead() {
        let never = told("< 20", &["30", "50", "40"]);
        assert!(never.ends_with("it was: smallest 30, middle 40, largest 50.\n"), "{never}");
        assert!(told("= 1", &["gone"]).ends_with("it was: not there.\n"));
        // A vector is no number.
        assert!(told("< 20", &["1 2"]).ends_with("it was: 1 2 in 1.\n"));
    }

    #[test]
    fn long_lists_are_cut() {
        let values: Vec<&str> = ["0", "1"].into_iter().cycle().take(100).collect();
        let told = told("= 1", &values);
        assert_eq!(told.lines().count(), 1 + MOST_SPANS + 1);
        assert!(told.ends_with("  ... and 20 more times, the last from tick 199 on\n"), "{told}");
    }

    #[test]
    fn a_vector_needs_to_say_which_number_is_compared() {
        let check = |typed: &str| Condition::parse(typed).unwrap().check_vector();
        assert!(check("> 3").unwrap_err().contains("`x > 3`"));
        assert_eq!((check("x > 3"), check("y <= 0"), check("= 1 2")), (Ok(()), Ok(()), Ok(())));
    }

    #[test]
    fn wrong_conditions_are_explained() {
        for wrong in ["", "20", "below 20", "< fast", "<", "x", "y ="] {
            let problem = Condition::parse(wrong).err().expect(wrong);
            assert!(problem.contains("such as `< 20`"), "{problem}");
        }
    }
}
