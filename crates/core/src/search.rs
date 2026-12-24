//! Fuzzy quick search over sessions.

use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{CaseMatching, Normalization, Pattern},
};

use crate::{Database, Result, Session};

impl Database {
    /// Sessions matching `query` (name, host, tags, folder path), best first.
    /// An empty query returns everything, favorites first.
    pub fn search(&self, query: &str) -> Result<Vec<Session>> {
        let mut sessions = self.sessions()?;
        if query.trim().is_empty() {
            sessions.sort_by_key(|s| !s.data.favorite);
            return Ok(sessions);
        }
        let folders = self.folders()?;
        let by_id: std::collections::HashMap<_, _> = folders.iter().map(|f| (f.id, f)).collect();
        let path = |mut id: Option<i64>| {
            let mut parts = Vec::new();
            while let Some(folder) = id.and_then(|i| by_id.get(&i)) {
                parts.push(folder.name.as_str());
                id = folder.parent_id;
                if parts.len() > folders.len() {
                    break;
                }
            }
            parts.reverse();
            parts.join("/")
        };
        let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
        let mut matcher = Matcher::new(Config::DEFAULT);
        let mut buffer = Vec::new();
        let mut scored: Vec<(u32, Session)> = sessions
            .into_iter()
            .filter_map(|s| {
                let d = &s.data;
                let text = format!(
                    "{} {} {} {}",
                    d.name,
                    d.host,
                    d.tags.join(" "),
                    path(d.folder_id)
                );
                let bonus = u32::from(d.favorite);
                pattern
                    .score(Utf32Str::new(&text, &mut buffer), &mut matcher)
                    .map(|score| (score + bonus, s))
            })
            .collect();
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        Ok(scored.into_iter().map(|(_, s)| s).collect())
    }
}
