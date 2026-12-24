use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::Path;

use anyhow::{Context, Result};
use git2::{BlameOptions, Oid, Repository};
use log::info;
use std::time::Instant;

use crate::fame::models::blame_entry::BlameEntry;

#[derive(Clone)]
pub struct BlameProcessor {
    path: String,
    earliest_commit: Option<Vec<u8>>,
    latest_commit: Option<Vec<u8>>,
    // restrict_authors removed: field was never used
}

impl BlameProcessor {
    pub fn new(
        path: String,
        earliest_commit: Option<Vec<u8>>,
        latest_commit: Option<Vec<u8>>,
    ) -> Self {
        Self {
            path,
            earliest_commit,
            latest_commit,
        }
    }

    pub async fn process(&self, file_name: String) -> Result<Vec<BlameEntry>> {
        let repo = Repository::open(&self.path)
            .with_context(|| format!("Failed to open repository at {}", self.path))?;

        let file_path = Path::new(&file_name);
        let start = Instant::now();

        let mut options = BlameOptions::new();

        if let Some(ev) = &self.earliest_commit {
            let oid = Oid::from_bytes(ev)?;
            options.oldest_commit(oid);
        }

        if let Some(ov) = &self.latest_commit {
            let oid = Oid::from_bytes(ov)?;
            options.newest_commit(oid);
        }

        let blame = repo.blame_file(file_path, Some(&mut options))?;
        let mut blame_map: HashMap<String, BlameEntry> = HashMap::new();

        for hunk in blame.iter() {
            let sig = hunk.final_signature();
            let author = String::from_utf8_lossy(sig.name_bytes()).to_string();
            let commit_id = hunk.final_commit_id().to_string();
            let blame_key = format!("{author}-{commit_id}");

            let entry = match blame_map.entry(blame_key) {
                Entry::Vacant(entry) => {
                    entry.insert(BlameEntry::new(author, commit_id, file_name.clone()))
                }
                Entry::Occupied(entry) => entry.into_mut(),
            };

            entry.lines += hunk.lines_in_hunk() as u32;
        }

        let result: Vec<BlameEntry> = blame_map.into_values().collect();
        info!("Processed {} in {:?}", file_name, start.elapsed());

        Ok(result)
    }
}
