//! Finding notes for `[[links]]`: fuzzy matching of titles while typing, and resolving a link to a note.

/// How well `query` matches `title` as a subsequence, higher is better; `None` when it does not match.
/// Case is ignored. A match at the start, in one run, or at word starts scores more.
pub fn fuzzy_score(query: &str, title: &str) -> Option<i64> {
    let q: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = title.chars().collect();
    let lower: Vec<Option<char>> = t.iter().map(|c| c.to_lowercase().next()).collect();
    // The greedy match from each place the first letter occurs; the best one counts.
    let best = (0..t.len())
        .filter(|s| lower[*s] == Some(q[0]))
        .filter_map(|start| {
            let mut qi = 0;
            let mut score = 0i64;
            let mut last: Option<usize> = None;
            for ti in start..t.len() {
                if qi == q.len() {
                    break;
                }
                if lower[ti] == Some(q[qi]) {
                    score += 10;
                    if last.is_some_and(|l| l + 1 == ti) {
                        score += 15;
                    }
                    if ti == 0 || !t[ti - 1].is_alphanumeric() {
                        score += 12;
                    }
                    if ti == 0 {
                        score += 20;
                    }
                    last = Some(ti);
                    qi += 1;
                }
            }
            (qi == q.len()).then_some(score)
        })
        .max()?;
    // A shorter title is a closer match for the same letters.
    Some(best - (t.len() as i64 - q.len() as i64).min(40))
}

/// The best matches first; equal scores keep their input order. `limit` caps the result.
pub fn rank<T>(query: &str, items: Vec<(String, T)>, limit: usize) -> Vec<T> {
    let mut scored: Vec<(i64, usize, T)> = items
        .into_iter()
        .enumerate()
        .filter_map(|(i, (title, v))| fuzzy_score(query, &title).map(|s| (s, i, v)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(limit).map(|x| x.2).collect()
}

/// The text typed after an open `[[` just before the cursor on this line, if the cursor is inside an unfinished link.
pub fn open_link_query(line: &str, column: usize) -> Option<(usize, &str)> {
    let before = line.get(..column)?;
    let open = before.rfind("[[")?;
    let typed = &before[open + 2..];
    if typed.contains("]]") || typed.contains(['[', '|', '#']) {
        return None;
    }
    Some((open, typed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsequence_matches_ignore_case_and_order_matters() {
        assert!(fuzzy_score("pai", "Paint colors").is_some());
        assert!(fuzzy_score("pcl", "Paint colors").is_some());
        assert_eq!(fuzzy_score("xyz", "Paint colors"), None);
        assert_eq!(fuzzy_score("tp", "pt"), None);
    }

    #[test]
    fn prefix_beats_scattered_and_short_beats_long() {
        let prefix = fuzzy_score("pai", "Paint colors").unwrap();
        let later = fuzzy_score("pai", "Sample paint plan").unwrap();
        let scattered = fuzzy_score("pai", "Tape and mixing").unwrap();
        assert!(prefix > later, "{prefix} {later}");
        assert!(later > scattered, "{later} {scattered}");
        assert!(fuzzy_score("ab", "ab cd") > fuzzy_score("ab", "x ab"));
        assert!(fuzzy_score("pai", "Paint") > fuzzy_score("pai", "Paint samples from the store"));
    }

    #[test]
    fn rank_orders_and_limits() {
        let items = vec![
            ("Sample paint plan".to_string(), 1),
            ("Garden".to_string(), 2),
            ("Paint colors".to_string(), 3),
        ];
        assert_eq!(rank("pai", items.clone(), 10), vec![3, 1]);
        assert_eq!(rank("pai", items, 1), vec![3]);
    }

    #[test]
    fn an_empty_query_keeps_everything_in_order() {
        let items = vec![("b".to_string(), 1), ("a".to_string(), 2)];
        assert_eq!(rank("", items, 10), vec![1, 2]);
    }

    #[test]
    fn the_open_link_is_found_before_the_cursor() {
        assert_eq!(open_link_query("see [[Pai", 9), Some((4, "Pai")));
        assert_eq!(open_link_query("see [[", 6), Some((4, "")));
        assert_eq!(open_link_query("see [[Paint]] and", 17), None);
        assert_eq!(open_link_query("see [Pai", 8), None);
        assert_eq!(open_link_query("see [[Plan#Bud", 14), None);
    }
}
