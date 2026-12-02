//! The line of text at the top of the home page, and the tips under it.
//!
//! The words live in `assets/messages.txt`, which anyone can edit. This code only decides
//! which groups fit the moment and picks one line from them.

use chrono::{Datelike, Local, Timelike};
use std::collections::HashMap;

const MESSAGES: &str = include_str!("../../../assets/messages.txt");

/// The parts of the date and time that decide which greetings fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub hour: u32,
    /// Monday is 0.
    pub weekday: u32,
    /// January is 1.
    pub month: u32,
    pub day: u32,
}

impl Moment {
    pub fn now() -> Self {
        let now = Local::now();
        Self { hour: now.hour(), weekday: now.weekday().num_days_from_monday(), month: now.month(), day: now.day() }
    }

    fn time_of_day(self) -> &'static str {
        match self.hour {
            5..=11 => "morning",
            12..=16 => "afternoon",
            17..=21 => "evening",
            22..=23 => "night",
            _ => "smallhours",
        }
    }

    fn weekday_name(self) -> &'static str {
        ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"][self.weekday as usize % 7]
    }

    fn month_name(self) -> &'static str {
        const NAMES: [&str; 12] = [
            "january",
            "february",
            "march",
            "april",
            "may",
            "june",
            "july",
            "august",
            "september",
            "october",
            "november",
            "december",
        ];
        NAMES[(self.month as usize).saturating_sub(1) % 12]
    }

    /// Days that have greetings of their own.
    fn special_days(self) -> Vec<&'static str> {
        match (self.month, self.day) {
            (1, 1) => vec!["newyear"],
            (2, 14) => vec!["valentine"],
            (3, 14) => vec!["piday"],
            (4, 1) => vec!["aprilfools"],
            (5, 4) => vec!["maythefourth"],
            (10, 31) => vec!["halloween"],
            (12, 24..=26) => vec!["xmas"],
            (12, 31) => vec!["newyearseve"],
            _ => Vec::new(),
        }
    }
}

pub struct Messages {
    groups: HashMap<String, Vec<String>>,
}

impl Messages {
    pub fn parse(text: &str) -> Self {
        let mut groups: HashMap<String, Vec<String>> = HashMap::new();
        let mut current = String::new();
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                current = name.trim().to_ascii_lowercase();
            } else if !current.is_empty() {
                groups.entry(current.clone()).or_default().push(line.to_owned());
            }
        }
        Self { groups }
    }

    pub fn builtin() -> Self {
        Self::parse(MESSAGES)
    }

    fn group(&self, name: &str) -> &[String] {
        self.groups.get(name).map_or(&[], Vec::as_slice)
    }

    /// One greeting for this moment. `roll(n)` gives a number from 0 to n minus 1, and `last`
    /// is the greeting shown before, which is not repeated.
    pub fn greeting(&self, when: Moment, last: &str, roll: &mut dyn FnMut(usize) -> usize) -> String {
        let special: Vec<&String> = when.special_days().iter().flat_map(|d| self.group(d)).collect();
        let silly = self.group("silly");
        let mut pool: Vec<&String> = Vec::new();
        // Time of day counts double, so greetings that fit the hour come up most.
        for _ in 0..2 {
            pool.extend(self.group(when.time_of_day()));
        }
        pool.extend(self.group(when.weekday_name()));
        if when.weekday >= 5 {
            pool.extend(self.group("weekend"));
        }
        pool.extend(self.group(when.month_name()));
        pool.extend(self.group("any"));

        let chosen = if !special.is_empty() && roll(10) < 6 {
            special
        } else if !silly.is_empty() && roll(8) == 0 {
            silly.iter().collect()
        } else {
            pool
        };
        pick(&chosen, last, roll).unwrap_or_else(|| "Welcome to Markup.".to_owned())
    }

    pub fn tip(&self, last: &str, roll: &mut dyn FnMut(usize) -> usize) -> String {
        let tips: Vec<&String> = self.group("tips").iter().collect();
        pick(&tips, last, roll).unwrap_or_default()
    }
}

/// One of the lines, other than `last` when there is a choice.
fn pick(lines: &[&String], last: &str, roll: &mut dyn FnMut(usize) -> usize) -> Option<String> {
    if lines.is_empty() {
        return None;
    }
    let mut at = roll(lines.len()) % lines.len();
    if lines.len() > 1 && lines[at] == last {
        at = (at + 1) % lines.len();
    }
    Some(lines[at].clone())
}

/// A random number from 0 to n minus 1.
pub fn random(n: usize) -> usize {
    let mut bytes = [0u8; 8];
    // If the system cannot give random numbers, the first line is as good as any.
    let _ = getrandom::fill(&mut bytes);
    (u64::from_le_bytes(bytes) % n.max(1) as u64) as usize
}

/// Today's date in words, such as "Tuesday, 2 December".
pub fn date_line() -> String {
    Local::now().format("%A, %-d %B").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# note\n\n[morning]\nAM one\nAM two\n[evening]\nPM one\n[monday]\nMon one\n[weekend]\nWeekend one\n[any]\nAny one\n[silly]\nSilly one\n[halloween]\nBoo\n[tips]\nTip one\nTip two\n";

    fn moment(hour: u32, weekday: u32, month: u32, day: u32) -> Moment {
        Moment { hour, weekday, month, day }
    }

    /// A draw that always answers with the same number.
    fn always(n: usize) -> impl FnMut(usize) -> usize {
        move |limit| n % limit
    }

    #[test]
    fn the_file_is_read_into_groups_and_notes_are_ignored() {
        let m = Messages::parse(SAMPLE);
        assert_eq!(m.group("morning"), ["AM one", "AM two"]);
        assert_eq!(m.group("tips").len(), 2);
        assert!(m.group("note").is_empty());
        assert!(m.group("missing").is_empty());
    }

    #[test]
    fn hours_fall_into_the_right_part_of_the_day() {
        let tag = |h| moment(h, 2, 6, 10).time_of_day();
        assert_eq!(
            [tag(4), tag(5), tag(11), tag(12), tag(16), tag(17), tag(21), tag(22), tag(23), tag(0)],
            [
                "smallhours",
                "morning",
                "morning",
                "afternoon",
                "afternoon",
                "evening",
                "evening",
                "night",
                "night",
                "smallhours"
            ]
        );
    }

    #[test]
    fn a_greeting_fits_the_time_and_day() {
        let m = Messages::parse(SAMPLE);
        // Tuesday morning: the roll that skips the rare group gives morning or any lines.
        let mut seen = std::collections::HashSet::new();
        for n in 0..20 {
            let mut roll = |limit: usize| if limit == 8 { 1 } else { n % limit };
            seen.insert(m.greeting(moment(8, 1, 6, 10), "", &mut roll));
        }
        assert!(seen.contains("AM one") && seen.contains("AM two") && seen.contains("Any one"));
        assert!(!seen.iter().any(|g| g.starts_with("PM") || g.starts_with("Mon") || g.starts_with("Weekend")));
        // Monday and Saturday add their own lines.
        let mut found_monday = false;
        for n in 0..20 {
            let mut roll = |limit: usize| if limit == 8 { 1 } else { n % limit };
            found_monday |= m.greeting(moment(8, 0, 6, 10), "", &mut roll) == "Mon one";
        }
        assert!(found_monday);
        let mut roll = |limit: usize| if limit == 8 { 1 } else { 0 };
        assert_ne!(m.greeting(moment(20, 5, 6, 10), "", &mut roll), "AM one");
    }

    #[test]
    fn the_rare_group_comes_up_on_its_roll_only() {
        let m = Messages::parse(SAMPLE);
        let mut rare = |_: usize| 0;
        assert_eq!(m.greeting(moment(8, 1, 6, 10), "", &mut rare), "Silly one");
        let mut common = |limit: usize| if limit == 8 { 3 } else { 0 };
        assert_ne!(m.greeting(moment(8, 1, 6, 10), "", &mut common), "Silly one");
    }

    #[test]
    fn special_days_use_their_own_group_most_of_the_time() {
        let m = Messages::parse(SAMPLE);
        let mut own = |limit: usize| if limit == 10 { 0 } else { 3 % limit };
        assert_eq!(m.greeting(moment(8, 4, 10, 31), "", &mut own), "Boo");
        let mut ordinary = |limit: usize| {
            if limit == 10 {
                9
            } else if limit == 8 {
                1
            } else {
                0
            }
        };
        assert_ne!(m.greeting(moment(8, 4, 10, 31), "", &mut ordinary), "Boo");
        assert_eq!(moment(8, 1, 12, 25).special_days(), ["xmas"]);
        assert_eq!(moment(8, 1, 12, 27).special_days(), Vec::<&str>::new());
    }

    #[test]
    fn the_same_line_is_not_shown_twice_in_a_row() {
        let m = Messages::parse(SAMPLE);
        let mut roll = always(0);
        assert_eq!(m.tip("", &mut roll), "Tip one");
        let mut roll = always(0);
        assert_eq!(m.tip("Tip one", &mut roll), "Tip two");
        let single = Messages::parse("[tips]\nOnly\n");
        let mut roll = always(0);
        assert_eq!(single.tip("Only", &mut roll), "Only");
    }

    #[test]
    fn an_empty_file_still_greets() {
        let m = Messages::parse("");
        let mut roll = always(0);
        assert_eq!(m.greeting(moment(8, 1, 6, 10), "", &mut roll), "Welcome to Markup.");
        assert_eq!(m.tip("", &mut roll), "");
    }

    #[test]
    fn the_shipped_messages_cover_every_part_of_the_day_and_week() {
        let m = Messages::builtin();
        for group in [
            "morning",
            "afternoon",
            "evening",
            "night",
            "smallhours",
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
            "sunday",
            "weekend",
            "any",
            "silly",
            "tips",
        ] {
            assert!(!m.group(group).is_empty(), "{group} has no lines");
        }
        for day in ["newyear", "valentine", "piday", "aprilfools", "maythefourth", "halloween", "xmas", "newyearseve"] {
            assert!(!m.group(day).is_empty(), "{day} has no lines");
        }
        for line in m.groups.values().flatten() {
            assert!(!line.contains('\u{2014}') && !line.contains('\u{2013}') && !line.contains(" -- "), "{line}");
            assert!(line.chars().count() < 130, "too long for one line of the page: {line}");
        }
        // Every hour of every weekday produces something.
        for hour in 0..24 {
            for weekday in 0..7 {
                let mut roll = always(hour as usize + weekday as usize);
                assert!(!m.greeting(moment(hour, weekday, 6, 10), "", &mut roll).is_empty());
            }
        }
    }

    #[test]
    fn real_randomness_stays_in_range() {
        for n in [1usize, 2, 7, 100] {
            for _ in 0..50 {
                assert!(random(n) < n);
            }
        }
        assert!(!date_line().is_empty());
    }
}
