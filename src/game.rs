//! Game rules and state, independent of rendering and platform.

use crate::pack::{Flag, Region};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    MultipleChoice,
    Typing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn next(self) -> Theme {
        match self {
            Theme::System => Theme::Light,
            Theme::Light => Theme::Dark,
            Theme::Dark => Theme::System,
        }
    }
}

/// Choices for "Flags per game"; 0 means every flag.
pub const LENGTHS: [usize; 4] = [10, 25, 50, 0];
pub const CHOICES: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub mode: Mode,
    /// Index into [`LENGTHS`].
    pub length: usize,
    pub theme: Theme,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: Mode::MultipleChoice,
            length: 1,
            theme: Theme::System,
        }
    }
}

impl Settings {
    pub fn flags_per_game(&self, total: usize) -> usize {
        match LENGTHS[self.length] {
            0 => total,
            n => n.min(total),
        }
    }
}

/// Small, fast PRNG (xorshift64*). Seeded from the OS once at start-up.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed | 1)
    }

    pub fn from_os() -> Rng {
        use std::hash::{BuildHasher, Hasher};
        // RandomState is seeded by the OS (getrandom on Android).
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(0x9e37_79b9_7f4a_7c15);
        Rng::new(h.finish())
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }

    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

/// What happened to one flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Correct,
    Wrong,
    Skipped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub mode: Mode,
    /// Flag indices in the order they are asked.
    pub order: Vec<usize>,
    /// Position of the current flag in `order`.
    pub current: usize,
    pub score: usize,
    /// Flags answered wrongly or skipped, in order.
    pub missed: Vec<usize>,
    /// Multiple-choice options for the current flag (flag indices).
    pub options: Vec<usize>,
    /// Set once the current flag has been answered.
    pub answered: Option<Answer>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub outcome: Outcome,
    /// The option tapped in multiple choice.
    pub picked: Option<usize>,
}

impl Game {
    pub fn new(flags: &[Flag], settings: &Settings, rng: &mut Rng) -> Game {
        let mut order: Vec<usize> = (0..flags.len()).collect();
        rng.shuffle(&mut order);
        order.truncate(settings.flags_per_game(flags.len()));
        let mut game = Game {
            mode: settings.mode,
            order,
            current: 0,
            score: 0,
            missed: Vec::new(),
            options: Vec::new(),
            answered: None,
        };
        game.deal(flags, rng);
        game
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn is_finished(&self) -> bool {
        self.current >= self.order.len()
    }

    pub fn flag(&self) -> usize {
        self.order[self.current]
    }

    /// Picks the multiple-choice options for the current flag: the answer
    /// plus three others, preferably from the same region, so the choice
    /// is between flags that are plausibly confused.
    pub fn deal(&mut self, flags: &[Flag], rng: &mut Rng) {
        self.options.clear();
        self.answered = None;
        if self.is_finished() || self.mode != Mode::MultipleChoice {
            return;
        }
        let answer = self.flag();
        let region: Region = flags[answer].region;
        let mut pool: Vec<usize> = (0..flags.len())
            .filter(|&i| i != answer && flags[i].region == region)
            .collect();
        rng.shuffle(&mut pool);
        if pool.len() < CHOICES - 1 {
            let mut rest: Vec<usize> = (0..flags.len())
                .filter(|&i| i != answer && !pool.contains(&i))
                .collect();
            rng.shuffle(&mut rest);
            pool.extend(rest);
        }
        self.options.push(answer);
        self.options.extend(pool.into_iter().take(CHOICES - 1));
        rng.shuffle(&mut self.options);
    }

    fn record(&mut self, outcome: Outcome, picked: Option<usize>) -> Outcome {
        if let Some(answer) = &self.answered {
            return answer.outcome;
        }
        match outcome {
            Outcome::Correct => self.score += 1,
            _ => self.missed.push(self.flag()),
        }
        self.answered = Some(Answer { outcome, picked });
        outcome
    }

    pub fn pick(&mut self, option: usize) -> Outcome {
        let outcome = if option == self.flag() {
            Outcome::Correct
        } else {
            Outcome::Wrong
        };
        self.record(outcome, Some(option))
    }

    pub fn submit(&mut self, flags: &[Flag], typed: &str) -> Outcome {
        let outcome = if matches(flags, self.flag(), typed) {
            Outcome::Correct
        } else {
            Outcome::Wrong
        };
        self.record(outcome, None)
    }

    pub fn skip(&mut self) -> Outcome {
        self.record(Outcome::Skipped, None)
    }

    /// Moves to the next flag. Returns false when the game is over.
    pub fn advance(&mut self, flags: &[Flag], rng: &mut Rng) -> bool {
        if self.answered.is_none() {
            return true;
        }
        self.current += 1;
        self.deal(flags, rng);
        !self.is_finished()
    }
}

/// Lower-case ASCII words: accents folded, punctuation treated as a space,
/// so "São Tomé" → "sao tome" and "Guinea-Bissau" → "guinea bissau".
pub fn normalize(s: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    for c in s.chars() {
        let c = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => {
                'a'
            }
            'ç' | 'Ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => 'i',
            'ñ' | 'Ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => 'u',
            c => c,
        };
        if c.is_ascii_alphabetic() {
            words.last_mut().unwrap().push(c.to_ascii_lowercase());
        } else if c == '\'' || c == '’' {
            // "Cote d'Ivoire" == "cote divoire"
        } else if !words.last().unwrap().is_empty() {
            words.push(String::new());
        }
    }
    words.retain(|w| !w.is_empty());
    words
}

/// Joins the words of an answer, ignoring a leading "the", the word "and",
/// and treating "saint" and "st" alike.
fn canonical(words: Vec<String>) -> String {
    let skip_the = words.len() > 1 && words[0] == "the";
    words
        .into_iter()
        .skip(skip_the as usize)
        .filter(|w| w != "and")
        .map(|w| if w == "saint" { "st".to_string() } else { w })
        .collect()
}

fn edit_distance(a: &[u8], b: &[u8]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + (ca != cb) as usize)
                .min(prev[j + 1] + 1)
                .min(cur[j] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

fn distance_to(flag: &Flag, typed: &str) -> usize {
    flag.answers()
        .map(|answer| {
            let answer = canonical(normalize(answer));
            if answer == typed {
                0
            } else if answer.len() >= 7 {
                edit_distance(answer.as_bytes(), typed.as_bytes())
            } else {
                usize::MAX
            }
        })
        .min()
        .unwrap_or(usize::MAX)
}

/// Whether a typed answer names `flags[index]`: any accepted name, ignoring
/// case, accents, spaces and punctuation. One typo is forgiven in longer
/// names, but only when no other country is that close ("Ireland" is never
/// a typo for "Iceland").
pub fn matches(flags: &[Flag], index: usize, typed: &str) -> bool {
    let typed = canonical(normalize(typed));
    if typed.is_empty() {
        return false;
    }
    match distance_to(&flags[index], &typed) {
        0 => true,
        1 => flags
            .iter()
            .enumerate()
            .all(|(i, f)| i == index || distance_to(f, &typed) > 1),
        _ => false,
    }
}

/// Best score for one combination of settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Best {
    pub mode: Mode,
    pub length: usize,
    pub score: usize,
    pub out_of: usize,
}

/// Everything that survives a restart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    pub settings: Settings,
    pub best: Vec<Best>,
    pub game: Option<Game>,
}

impl Saved {
    pub fn best_for(&self, settings: &Settings) -> Option<Best> {
        self.best
            .iter()
            .copied()
            .find(|b| b.mode == settings.mode && b.length == settings.length)
    }

    /// Records a finished game. Returns true for a new best.
    pub fn finish(&mut self, settings: &Settings, game: &Game) -> bool {
        let entry = Best {
            mode: game.mode,
            length: settings.length,
            score: game.score,
            out_of: game.len(),
        };
        match self
            .best
            .iter_mut()
            .find(|b| b.mode == game.mode && b.length == settings.length)
        {
            Some(b) if b.score >= game.score => false,
            Some(b) => {
                *b = entry;
                true
            }
            None => {
                self.best.push(entry);
                true
            }
        }
    }

    /// A small line-based format: easy to read, and tolerant of fields
    /// being added or removed between versions.
    pub fn serialize(&self) -> String {
        let mode = |m: Mode| {
            if m == Mode::Typing {
                "typing"
            } else {
                "choice"
            }
        };
        let list = |v: &[usize]| v.iter().map(usize::to_string).collect::<Vec<_>>().join(",");
        let mut s = String::new();
        s += &format!("mode={}\n", mode(self.settings.mode));
        s += &format!("length={}\n", self.settings.length);
        let theme = match self.settings.theme {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        };
        s += &format!("theme={theme}\n");
        for b in &self.best {
            s += &format!(
                "best={},{},{},{}\n",
                mode(b.mode),
                b.length,
                b.score,
                b.out_of
            );
        }
        if let Some(g) = &self.game {
            s += &format!("game.mode={}\n", mode(g.mode));
            s += &format!("game.order={}\n", list(&g.order));
            // An answered flag is already scored, so resume on the next one.
            let current = g.current + g.answered.is_some() as usize;
            s += &format!("game.current={current}\n");
            s += &format!("game.score={}\n", g.score);
            s += &format!("game.missed={}\n", list(&g.missed));
            if g.answered.is_none() {
                s += &format!("game.options={}\n", list(&g.options));
            }
        }
        s
    }

    pub fn deserialize(text: &str, flag_count: usize) -> Saved {
        let mut saved = Saved::default();
        let mode = |v: &str| {
            if v == "typing" {
                Mode::Typing
            } else {
                Mode::MultipleChoice
            }
        };
        let list = |v: &str| -> Vec<usize> {
            v.split(',')
                .filter_map(|x| x.parse().ok())
                .filter(|&i: &usize| i < flag_count)
                .collect()
        };
        let mut game = Game {
            mode: Mode::MultipleChoice,
            order: vec![],
            current: 0,
            score: 0,
            missed: vec![],
            options: vec![],
            answered: None,
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k {
                "mode" => saved.settings.mode = mode(v),
                "length" => saved.settings.length = v.parse().unwrap_or(1).min(LENGTHS.len() - 1),
                "theme" => {
                    saved.settings.theme = match v {
                        "light" => Theme::Light,
                        "dark" => Theme::Dark,
                        _ => Theme::System,
                    }
                }
                "best" => {
                    let f: Vec<&str> = v.split(',').collect();
                    if let [m, l, s, o] = f[..]
                        && let (Ok(length), Ok(score), Ok(out_of)) =
                            (l.parse(), s.parse(), o.parse())
                        && length < LENGTHS.len()
                    {
                        saved.best.push(Best {
                            mode: mode(m),
                            length,
                            score,
                            out_of,
                        });
                    }
                }
                "game.mode" => game.mode = mode(v),
                "game.order" => game.order = list(v),
                "game.current" => game.current = v.parse().unwrap_or(0),
                "game.score" => game.score = v.parse().unwrap_or(0),
                "game.missed" => game.missed = list(v),
                "game.options" => game.options = list(v),
                _ => {}
            }
        }
        if !game.order.is_empty() && game.current < game.order.len() {
            saved.game = Some(game);
        }
        saved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::Pack;

    fn ok(pack: &Pack, name: &str, typed: &str) -> bool {
        let i = pack.flags.iter().position(|f| f.name == name).unwrap();
        matches(&pack.flags, i, typed)
    }

    #[test]
    fn typed_answers() {
        let pack = Pack::embedded();
        assert!(ok(&pack, "Netherlands", "HOLLAND"));
        assert!(ok(&pack, "Netherlands", "the netherlands"));
        assert!(ok(&pack, "São Tomé and Príncipe", "SAO TOME"));
        assert!(ok(&pack, "São Tomé and Príncipe", "sao tome and principe"));
        assert!(ok(&pack, "Türkiye", "TURKEY"));
        assert!(ok(&pack, "Guinea-Bissau", "GUINEA BISSAU"));
        assert!(ok(&pack, "Saint Lucia", "ST LUCIA"));
        assert!(ok(&pack, "Bosnia and Herzegovina", "BOSNIA"));
        assert!(!ok(&pack, "Switzerland", "SWITZERLNAD"));
        assert!(ok(&pack, "Switzerland", "SWITZERLND"));
        assert!(!ok(&pack, "Niger", "NIGERIA"));
        assert!(!ok(&pack, "Nigeria", "NIGER"));
        assert!(!ok(&pack, "Austria", "AUSTRALIA"));
        assert!(!ok(&pack, "Iran", "IRAQ"));
        assert!(!ok(&pack, "Mali", ""));
        assert!(!ok(&pack, "Poland", "POL"));
        assert!(ok(&pack, "Rwanda", "RWANDA"));
        assert!(ok(&pack, "Trinidad and Tobago", "TRINIDAD TOBAGO"));
    }

    #[test]
    fn typo_tolerance_never_confuses_two_countries() {
        let pack = Pack::embedded();
        for (i, a) in pack.flags.iter().enumerate() {
            for (j, b) in pack.flags.iter().enumerate() {
                for name in b.answers() {
                    assert_eq!(
                        matches(&pack.flags, i, name),
                        i == j,
                        "{name} for {}",
                        a.name
                    );
                }
            }
        }
        assert!(!ok(&pack, "Iceland", "IXELAND"));
        assert!(!ok(&pack, "Iceland", "ICELNAD"));
        assert!(ok(&pack, "Iceland", "ICELND"));
    }

    #[test]
    fn options_contain_answer_once() {
        let pack = Pack::embedded();
        let mut rng = Rng::new(7);
        let settings = Settings {
            length: 3,
            ..Settings::default()
        };
        let mut game = Game::new(&pack.flags, &settings, &mut rng);
        assert_eq!(game.len(), 195);
        while !game.is_finished() {
            let mut o = game.options.clone();
            assert_eq!(o.len(), CHOICES);
            assert!(o.contains(&game.flag()));
            o.sort();
            o.dedup();
            assert_eq!(o.len(), CHOICES);
            assert!(
                game.options
                    .iter()
                    .all(|&i| pack.flags[i].region == pack.flags[game.flag()].region)
            );
            let pick = game.options[0];
            game.pick(pick);
            game.advance(&pack.flags, &mut rng);
        }
        assert_eq!(game.score + game.missed.len(), 195);
    }

    #[test]
    fn answering_twice_counts_once() {
        let pack = Pack::embedded();
        let mut rng = Rng::new(1);
        let mut game = Game::new(&pack.flags, &Settings::default(), &mut rng);
        let right = game.flag();
        game.pick(right);
        game.pick(right);
        assert_eq!(game.score, 1);
    }

    #[test]
    fn save_round_trip() {
        let pack = Pack::embedded();
        let mut rng = Rng::new(3);
        let settings = Settings {
            mode: Mode::Typing,
            length: 0,
            theme: Theme::Dark,
        };
        let mut game = Game::new(&pack.flags, &settings, &mut rng);
        game.skip();
        game.advance(&pack.flags, &mut rng);
        let mut saved = Saved {
            settings,
            best: vec![],
            game: None,
        };
        saved.finish(
            &settings,
            &Game {
                score: 7,
                ..game.clone()
            },
        );
        saved.game = Some(game);
        let back = Saved::deserialize(&saved.serialize(), pack.flags.len());
        assert_eq!(back, saved);
    }

    #[test]
    fn best_only_improves() {
        let pack = Pack::embedded();
        let mut rng = Rng::new(5);
        let settings = Settings::default();
        let game = Game::new(&pack.flags, &settings, &mut rng);
        let mut saved = Saved::default();
        assert!(saved.finish(
            &settings,
            &Game {
                score: 10,
                ..game.clone()
            }
        ));
        assert!(!saved.finish(
            &settings,
            &Game {
                score: 9,
                ..game.clone()
            }
        ));
        assert!(saved.finish(&settings, &Game { score: 11, ..game }));
        assert_eq!(saved.best_for(&settings).unwrap().score, 11);
    }
}
