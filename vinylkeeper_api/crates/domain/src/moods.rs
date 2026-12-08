//! Rule-based album moods (compute_moods of app/services/mood_assignment_service.py): free,
//! deterministic and explainable. Moods set by the LLM or a member always win, their albums are
//! never touched by rules.

use std::collections::HashMap;

pub const MAX_MOODS: usize = 3;
pub const MIN_SCORE: i64 = 2;
/// Mutually exclusive nuances: the stronger one stays
const EXCLUSIVE_PAIRS: [(&str, &str); 1] = [("sad", "melancholic")];

/// tag_mood_rules: a Discogs style or genre, then the weight of each mood it hints at
pub type MoodRules = HashMap<String, Vec<(String, i64)>>;

/// Strongest moods first, ties broken by name. Genres only help when no style gives a mood
/// at least MIN_SCORE.
pub fn compute_moods(styles: &[String], genres: &[String], rules: &MoodRules) -> Vec<String> {
    let mut scores: HashMap<&str, i64> = HashMap::new();
    add_weights(&mut scores, styles, rules);
    if !scores.values().any(|&score| score >= MIN_SCORE) {
        add_weights(&mut scores, genres, rules);
    }
    for (first, second) in EXCLUSIVE_PAIRS {
        if let (Some(&a), Some(&b)) = (scores.get(first), scores.get(second)) {
            scores.remove(if a >= b { second } else { first });
        }
    }
    let mut ranked: Vec<(&str, i64)> = scores
        .into_iter()
        .filter(|&(_, score)| score >= MIN_SCORE)
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    ranked
        .into_iter()
        .take(MAX_MOODS)
        .map(|(mood, _)| mood.to_owned())
        .collect()
}

/// Counter.update of each tag's rule
fn add_weights<'r>(scores: &mut HashMap<&'r str, i64>, tags: &[String], rules: &'r MoodRules) {
    for tag in tags {
        for (mood, weight) in rules.get(tag).into_iter().flatten() {
            *scores.entry(mood.as_str()).or_default() += weight;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> MoodRules {
        let rule = |tag: &str, moods: &[(&str, i64)]| {
            (
                tag.to_owned(),
                moods.iter().map(|(m, w)| ((*m).to_owned(), *w)).collect(),
            )
        };
        [
            rule("House", &[("groovy", 3), ("energetic", 2)]),
            rule("Disco", &[("groovy", 2), ("happy", 2)]),
            rule("Blues", &[("sad", 2), ("melancholic", 1)]),
            rule("Ballad", &[("melancholic", 2)]),
            rule("Electronic", &[("dreamy", 2)]),
            rule("Ambient", &[("calm", 1)]),
        ]
        .into_iter()
        .collect()
    }

    fn tags(list: &[&str]) -> Vec<String> {
        list.iter().map(|t| (*t).to_owned()).collect()
    }

    // Answers of compute_moods to the same tags
    #[test]
    fn moods_follow_python() {
        assert_eq!(
            compute_moods(&tags(&["House", "Disco"]), &tags(&["Electronic"]), &rules()),
            ["groovy", "energetic", "happy"]
        );
        assert_eq!(
            compute_moods(&tags(&["Ambient"]), &tags(&["Electronic"]), &rules()),
            ["dreamy"]
        );
        assert_eq!(
            compute_moods(&tags(&["Blues", "Ballad"]), &[], &rules()),
            ["melancholic"]
        );
        assert!(compute_moods(&tags(&["Unknown"]), &[], &rules()).is_empty());
    }
}
