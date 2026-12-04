//! Episodes of a show in the queue: which show and season a file belongs to, read from its
//! name (`Show S01E02`), so the queue can keep a season's episodes together and in order.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// `Show Name S01E02`, `Show.Name.S01E02`, `Show - S01E02 Title`: the show before the first
/// SxxEyy, then the season and episode.
static EPISODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(.*?)[\s._\-]*\bS(\d{1,2})[\s._\-]?E(\d{1,3})(?:\D|$)").expect("valid regex")
});
static SEPARATORS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\s._]+").expect("valid regex"));

/// The show and season a job belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    /// The same for every episode of one season of one show, whatever their names' spacing or
    /// case: `tales of the teenage mutant ninja turtles|1`.
    pub key: String,
    /// The show as the first name has it, separators made spaces: `Tales Of The Teenage Mutant
    /// Ninja Turtles`.
    pub show: String,
    pub season: u32,
    pub episode: u32,
}

/// The show, season and episode in a file name, if it has an SxxEyy.
pub fn episode(name: &str) -> Option<Episode> {
    let c = EPISODE.captures(name)?;
    let show = SEPARATORS
        .replace_all(&c[1], " ")
        .trim_matches(|ch: char| ch == ' ' || ch == '-')
        .to_string();
    if show.is_empty() {
        return None;
    }
    let season: u32 = c[2].parse().ok()?;
    let episode: u32 = c[3].parse().ok()?;
    Some(Episode {
        key: format!("{}|{season}", show.to_lowercase()),
        show,
        season,
        episode,
    })
}

/// Puts each season in `keys` together, in episode order, where its first episode is in the
/// queue. `items` are (key, episode) per job, in queue order; the result is the new order as
/// indexes into `items`. Everything else keeps its place relative to the rest.
pub fn arrange(items: &[(Option<String>, u32)], keys: &[String]) -> Vec<usize> {
    let mut order = Vec::with_capacity(items.len());
    let mut placed = vec![false; items.len()];
    for (i, (key, _)) in items.iter().enumerate() {
        if placed[i] {
            continue;
        }
        match key {
            Some(k) if keys.contains(k) => {
                let mut season: Vec<usize> = (i..items.len())
                    .filter(|&j| !placed[j] && items[j].0.as_deref() == Some(k))
                    .collect();
                // Stable: two files of one episode keep their order
                season.sort_by_key(|&j| items[j].1);
                for &j in &season {
                    placed[j] = true;
                }
                order.extend(season);
            }
            _ => {
                placed[i] = true;
                order.push(i);
            }
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_show_and_season_from_names() {
        let e = episode("Tales Of The Teenage Mutant Ninja Turtles S01E04.mkv").unwrap();
        assert_eq!(
            (e.show.as_str(), e.season, e.episode, e.key.as_str()),
            (
                "Tales Of The Teenage Mutant Ninja Turtles",
                1,
                4,
                "tales of the teenage mutant ninja turtles|1"
            )
        );
        let same = |a: &str, b: &str| episode(a).unwrap().key == episode(b).unwrap().key;
        assert!(same(
            "Strike the Blood - S01E12.mkv",
            "Strike.the.Blood.S01E03.1080p.mkv"
        ));
        assert!(same("SPY x FAMILY S03E02.mkv", "spy x family s03e10.mkv"));
        assert!(!same("SPY x FAMILY S03E02.mkv", "SPY x FAMILY S02E02.mkv"));
        let e = episode("Medaka Kuroiwa is Impervious to My Charms S01E12 First Love with Him.mkv")
            .unwrap();
        assert_eq!(
            (e.show.as_str(), e.episode),
            ("Medaka Kuroiwa is Impervious to My Charms", 12)
        );
        assert_eq!(episode("Loki S02E02 Breaking Brad.mkv").unwrap().season, 2);
        // Films and names without an episode stay on their own
        for name in [
            "Interstellar (2014).mkv",
            "Star Trek V - The Final Frontier (1989).mkv",
            "S01E01.mkv",
            "title_t03.mkv",
            "Mass Effect S1.mkv",
        ] {
            assert_eq!(episode(name), None, "{name}");
        }
    }

    #[test]
    fn gathers_a_season_in_episode_order_where_it_starts() {
        let k = |s: &str| Some(s.to_string());
        // a: show A s1; f: a film; b: show B s1
        let items = [
            (k("a|1"), 3),
            (None, 0),
            (k("b|1"), 2),
            (k("a|1"), 1),
            (k("b|1"), 1),
            (k("a|1"), 2),
        ];
        assert_eq!(arrange(&items, &["a|1".into()]), [3, 5, 0, 1, 2, 4]);
        assert_eq!(
            arrange(&items, &["a|1".into(), "b|1".into()]),
            [3, 5, 0, 1, 4, 2]
        );
        // Keys not asked for keep their order
        assert_eq!(arrange(&items, &[]), [0, 1, 2, 3, 4, 5]);
    }
}
