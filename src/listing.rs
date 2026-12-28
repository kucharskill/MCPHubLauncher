//! Tool lists that stay readable for integrations with hundreds of tools.
use serde_json::json;

/// Characters shared by all integrations in one lookup.
/// Tool names are always listed, even when the names alone exceed it.
const BUDGET: usize = 12_000;
const LEADING: usize = 20;
const MATCHES: usize = 15;
const BRIEF: usize = 160;

/// Tools of one integration in usage order. Names include the prefix.
pub struct Group<'a> {
    pub prefix: &'a str,
    pub tools: Vec<(&'a str, &'a str)>,
}

fn clean(description: &str) -> String {
    description.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// First sentence, cut at a word boundary.
fn brief(description: &str) -> String {
    let text = clean(description);
    // A period inside "e.g. name" does not end a sentence.
    let end = text.char_indices().find_map(|(i, c)| {
        let rest = text[i + c.len_utf8()..].strip_prefix(' ')?;
        (matches!(c, '.' | '!' | '?') && rest.starts_with(char::is_uppercase))
            .then_some(i + c.len_utf8())
    });
    let text = &text[..end.unwrap_or(text.len())];
    if text.chars().count() <= BRIEF {
        return text.to_owned();
    }
    let head: String = text.chars().take(BRIEF - 1).collect();
    format!(
        "{}…",
        head.rsplit_once(' ').map_or(head.as_str(), |(h, _)| h)
    )
}

pub fn line(name: &str, description: &str) -> String {
    let description = clean(description);
    if description.is_empty() {
        format!("`{name}`")
    } else {
        format!("`{name}`: {description}")
    }
}

fn length(text: &str) -> usize {
    text.chars().count() + 1
}

/// Returns a note about shortened integrations and the list itself.
pub fn overview(groups: &[Group]) -> (String, String) {
    let mut number: usize = groups.iter().map(|g| g.tools.len()).sum();
    let full: Vec<Vec<String>> = groups
        .iter()
        .map(|g| {
            g.tools
                .iter()
                .map(|(name, description)| {
                    let row = format!("[{number:02}] {}", line(name, description));
                    number -= 1;
                    row
                })
                .collect()
        })
        .collect();
    let size = |i: usize| full[i].iter().map(|r| length(r)).sum::<usize>();
    // Reserve room for all names. Small integrations go first, so they stay complete.
    let names: Vec<_> = groups.iter().map(|g| length(&shorten(g, 0))).collect();
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by_key(|i| size(*i));
    let mut left = BUDGET;
    let mut reserved: usize = names.iter().sum();
    let mut blocks = vec![String::new(); groups.len()];
    let mut short = vec![];
    for (done, i) in order.into_iter().enumerate() {
        reserved -= names[i];
        let room = left.saturating_sub(reserved);
        blocks[i] = if size(i) <= room {
            full[i].join("\n")
        } else {
            short.push(i);
            let extra = room.saturating_sub(names[i]) / (groups.len() - done);
            shorten(&groups[i], names[i] + extra)
        };
        left = left.saturating_sub(length(&blocks[i]));
    }
    short.sort_unstable();
    let note = short.first().map_or_else(String::new, |first| {
        let names: Vec<_> = short.iter().map(|i| groups[*i].prefix).collect();
        let example = json!({"prefix":groups[*first].prefix,"query":"words describing the task"});
        format!(
            "Shortened: {}. Search names and full descriptions with get_tools({example}).\n",
            names.join(", ")
        )
    });
    blocks.retain(|b| !b.is_empty());
    (note, blocks.join("\n"))
}

/// The most used tools with brief descriptions, then the remaining names.
fn shorten(group: &Group, share: usize) -> String {
    let bare = |name: &str| {
        name.strip_prefix(group.prefix)
            .and_then(|n| n.strip_prefix('.'))
            .unwrap_or(name)
            .to_owned()
    };
    let label = |count: usize| format!("{count} more, add the `{}.` prefix: ", group.prefix);
    let mut used = length(&label(group.tools.len()))
        + group
            .tools
            .iter()
            .map(|t| length(&bare(t.0)) + 1)
            .sum::<usize>();
    let mut rows = vec![];
    for (name, description) in group.tools.iter().take(LEADING) {
        let row = line(name, &brief(description));
        used += length(&row);
        if used > share {
            break;
        }
        rows.push(row);
    }
    let rest: Vec<_> = group.tools[rows.len()..]
        .iter()
        .map(|t| bare(t.0))
        .collect();
    if !rest.is_empty() {
        rows.push(label(rest.len()) + &rest.join(", "));
    }
    rows.join("\n")
}

/// Distinct lowercase search words.
pub fn words(text: &str) -> Result<Vec<String>, String> {
    let mut words: Vec<String> = vec![];
    for word in text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 1)
    {
        // Match singular and plural forms.
        let word = match word.strip_suffix('s') {
            Some(stem) if stem.len() > 3 && !stem.ends_with('s') => stem,
            _ => word,
        };
        if !words.iter().any(|w| w == word) {
            words.push(word.to_owned());
        }
    }
    if words.is_empty() {
        return Err("Provide words to search for in query".into());
    }
    Ok(words)
}

/// Ranks tools by the query words they contain. Rare words and words in names count more.
pub fn search(groups: &[Group], wanted: &[String]) -> String {
    let query = wanted.join(" ");
    let tools: Vec<_> = groups
        .iter()
        .flat_map(|g| &g.tools)
        .map(|(name, text)| {
            let short = name.split_once('.').map_or(*name, |(_, n)| n);
            (*name, *text, short.to_lowercase(), text.to_lowercase())
        })
        .collect();
    let mut scores = vec![0.0; tools.len()];
    for word in wanted {
        let hits: Vec<_> = tools
            .iter()
            .enumerate()
            .filter_map(|(i, (_, _, name, text))| {
                if name.contains(word) {
                    Some((i, 3.0))
                } else {
                    text.contains(word).then_some((i, 1.0))
                }
            })
            .collect();
        let rarity = (1.0 + tools.len() as f64 / hits.len().max(1) as f64).ln();
        for (i, weight) in hits {
            scores[i] += weight * rarity;
        }
    }
    let mut found: Vec<_> = (0..tools.len()).filter(|i| scores[*i] > 0.0).collect();
    // The stable sort keeps usage order for equal scores.
    found.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]));
    let Some(best) = found.first() else {
        return format!(
            "No tools match {query:?}. Try other words, preferably in English, or omit query to list tool names."
        );
    };
    let example = json!({"tools":[tools[*best].0]});
    let rows: Vec<_> = found
        .iter()
        .take(MATCHES)
        .map(|i| line(tools[*i].0, &brief(tools[*i].1)))
        .collect();
    format!(
        "Best matches ({} of {}) for {query:?}\nBefore first use, request full descriptions and input schemas via get_tools({example}).\n{}",
        rows.len(),
        found.len(),
        rows.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    type Fixture = Vec<(String, String)>;

    fn large() -> Fixture {
        (0..300)
            .map(|i| {
                let text = if i == 250 {
                    "Read a saved session. Shows captured network traffic.".to_owned()
                } else {
                    format!("Item number {i}. {}", "Long explanation. ".repeat(40))
                };
                (format!("big.tool_{i}"), text)
            })
            .collect()
    }
    fn group<'a>(prefix: &'a str, tools: &'a Fixture) -> Group<'a> {
        Group {
            prefix,
            tools: tools
                .iter()
                .map(|(n, d)| (n.as_str(), d.as_str()))
                .collect(),
        }
    }

    #[test]
    fn small_lists_stay_complete() {
        let tools = vec![
            ("a.one".into(), "First.\n  Second.".into()),
            ("a.two".into(), String::new()),
        ];
        let (note, list) = overview(&[group("a", &tools)]);
        assert_eq!(note, "");
        assert_eq!(list, "[02] `a.one`: First. Second.\n[01] `a.two`");
    }

    #[test]
    fn large_list_keeps_every_name_and_leaves_small_neighbors_complete() {
        let big = large();
        let small = vec![("a.one".into(), "First. Second.".into())];
        let (note, list) = overview(&[group("big", &big), group("a", &small)]);
        assert!(note.starts_with("Shortened: big. "));
        assert!(note.contains(r#"get_tools({"prefix":"big","query":"#));
        assert!(list.chars().count() <= BUDGET);
        assert!(list.starts_with("`big.tool_0`: Item number 0.\n"));
        assert!(list.contains("280 more, add the `big.` prefix: tool_20, "));
        for i in 0..300 {
            assert!(list.contains(&format!("tool_{i}")));
        }
        assert!(list.ends_with("\n[01] `a.one`: First. Second."));
    }

    #[test]
    fn names_survive_when_they_exceed_the_budget() {
        let many: Fixture = (0..2000)
            .map(|i| (format!("big.tool_{i}"), "Text.".into()))
            .collect();
        let (_, list) = overview(&[group("big", &many)]);
        assert!(list.starts_with("2000 more, "));
        assert!(list.ends_with("tool_1999"));
    }

    #[test]
    fn search_reads_full_descriptions_and_prefers_names() {
        let big = large();
        let groups = [group("big", &big)];
        let search = |query| search(&groups, &words(query).unwrap());
        let found = search("captured networks");
        assert!(found.contains("(1 of 1)"));
        assert!(found.contains("`big.tool_250`: Read a saved session."));
        let named = search("item tool_250");
        assert!(named.contains("(15 of 300)"));
        assert_eq!(
            named.lines().nth(2),
            Some("`big.tool_250`: Read a saved session.")
        );
        assert!(search("zażółć").starts_with("No tools match"));
        assert!(words(" - ").is_err());
    }

    #[test]
    fn brief_ends_at_a_sentence_or_word() {
        assert_eq!(brief("Use e.g. names. Then stop."), "Use e.g. names.");
        let long = brief(&"żółw ".repeat(100));
        assert!(long.ends_with("żółw…") && long.chars().count() <= BRIEF);
    }
}
