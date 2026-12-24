use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use git2::{BlameOptions, Repository};
use log::info;
use std::path::Path;
use std::time::Instant;

use crate::fame::models::blame_entry::BlameEntry;
use crate::utils::grit_utils::configure_blame_options;

#[derive(Clone)]
pub struct BlameProcessor {
    repo: Arc<Mutex<Repository>>,
    earliest_commit: Option<Vec<u8>>,
    latest_commit: Option<Vec<u8>>,
}

impl BlameProcessor {
    pub fn new(
        path: String,
        earliest_commit: Option<Vec<u8>>,
        latest_commit: Option<Vec<u8>>,
    ) -> Result<Self> {
        let repo = Repository::open(&path)
            .with_context(|| format!("Failed to open repository at {}", path))?;
        Ok(Self {
            repo: Arc::new(Mutex::new(repo)),
            earliest_commit,
            latest_commit,
        })
    }

    pub async fn process(&self, file_name: String) -> Result<Vec<BlameEntry>> {
        let file_path = Path::new(&file_name);
        let start = Instant::now();

        let mut options = BlameOptions::new();
        configure_blame_options(
            &mut options,
            self.earliest_commit.as_deref(),
            self.latest_commit.as_deref(),
        )?;

        let mut blame_map: HashMap<String, BlameEntry> = HashMap::new();

        {
            let repo = self.repo.lock().unwrap();
            let blame = repo.blame_file(file_path, Some(&mut options))?;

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
        }

        let result: Vec<BlameEntry> = blame_map.into_values().collect();
        info!("Processed {} in {:?}", file_name, start.elapsed());

        Ok(result)
    }
}
