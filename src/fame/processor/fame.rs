use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::collections::HashSet;
use std::io;
use std::io::Write;
use std::sync::Arc;

use anyhow::{Context, Result};
use log::{error, info};
use tabled::Table;

use crate::fame::args::fame_args::FameArgs;
use crate::fame::models::author_stats::AuthorStats;
use crate::fame::models::blame_entry::BlameEntry;
use crate::grit_utils;
use chrono::{Days, Local, NaiveDateTime};
use csv::Writer;
use indicatif::ProgressBar;
use std::fs::File;

use super::BlameProcessor;
use crate::Processable;

pub struct Fame {
    args: FameArgs,
}

impl Fame {
    pub fn new(args: FameArgs) -> Self {
        Self { args }
    }

    fn print_table(
        &self,
        output: Vec<AuthorStats>,
        total_lines: i32,
        total_files: usize,
        total_commits: usize,
    ) -> Result<()> {
        println!("Stats on Repo");
        println!("Total files: {total_files}");
        println!("Total commits: {total_commits}");
        println!("Total LOC: {total_lines}");

        let mut rows: Vec<(String, u32, u32, u32, String)> = Vec::new();
        rows.push((
            "Author".to_string(),
            0,
            0,
            0,
            "Distribution (%)".to_string(),
        ));

        for stats in output.iter() {
            let files_pct = format!("{:.1}", stats.perc_files * 100.0);
            let distribution = format!("{files_pct}");

            rows.push((
                stats.author.clone(),
                stats.file_count,
                stats.commits_count,
                stats.lines,
                distribution,
            ));
        }

        let table = Table::new(rows);
        println!("{table}");

        Ok(())
    }

    fn write_csv(&self, output: Vec<AuthorStats>, file_name: Option<String>) -> Result<()> {
        let writer: Box<dyn Write> = match file_name {
            Some(f) => Box::new(File::create(f)?),
            None => Box::new(io::stdout()),
        };

        let mut wrt = Writer::from_writer(writer);
        wrt.write_record([
            "Author",
            "Files",
            "Commits",
            "LOC",
            "Distribution (%) - Files",
            "Distribution (%) - Commits",
            "Distribution (%) - LoC",
        ])?;

        for stats in output.iter() {
            wrt.serialize([
                stats.author.clone(),
                stats.file_count.to_string(),
                stats.commits_count.to_string(),
                stats.lines.to_string(),
                format!("{:.1}", stats.perc_files * 100.0),
                format!("{:.1}", stats.perc_commits * 100.0),
                format!("{:.1}", stats.perc_lines * 100.0),
            ])?;
        }

        wrt.flush()?;
        Ok(())
    }

    async fn process_files(
        &self,
        file_names: Vec<String>,
        earliest_commit: Option<Vec<u8>>,
        latest_commit: Option<Vec<u8>>,
    ) -> Result<Vec<BlameEntry>> {
        let processor =
            BlameProcessor::new(self.args.path.clone(), earliest_commit, latest_commit)?;

        let total_files = file_names.len();
        let progress = ProgressBar::new(total_files as u64);
        let progress = Arc::new(std::sync::RwLock::new(progress));

        let mut tasks = Vec::new();

        for file_name in file_names {
            let processor = processor.clone();
            let progress = progress.clone();

            tasks.push(tokio::spawn(async move {
                processor
                    .process(file_name.clone())
                    .await
                    .inspect(|_result| {
                        if let Ok(progress) = progress.write() {
                            progress.inc(1);
                        } else {
                            warn!("Progress bar lock poisoned, skipping update");
                        }
                    })
                    .map_err(|err| {
                        error!("Error processing file {file_name}: {err}");
                        err
                    })
            }));
        }

        let results = futures::future::join_all(tasks).await;

        let mut entries: Vec<Vec<BlameEntry>> = Vec::new();
        let mut errors: Vec<anyhow::Error> = Vec::new();

        for r in results {
            match r {
                Ok(Ok(blame)) => entries.push(blame),
                Ok(Err(e)) => errors.push(e),
                Err(e) => errors.push(e.into()),
            }
        }

        let blame_entries: Vec<BlameEntry> = entries.into_iter().flatten().collect();

        if !errors.is_empty() {
            warn!(
                "{} of {} files failed to process",
                errors.len(),
                total_files
            );
        }

        if let Ok(progress) = progress.write() {
            progress.finish();
        } else {
            warn!("Progress bar lock poisoned, skipping finish");
        }
        Ok(blame_entries)
    }

    fn calculate_stats(
        &self,
        blame_entries: Vec<BlameEntry>,
        restrict_authors: Option<Vec<String>>,
    ) -> Result<(Vec<AuthorStats>, i32, usize, usize)> {
        let mut author_stats: HashMap<String, AuthorStats> = HashMap::new();
        let mut total_commits = HashSet::new();
        let mut total_lines: u32 = 0;

        for entry in blame_entries {
            if let Some(ra) = &restrict_authors {
                if ra.contains(&entry.author) {
                    continue;
                }
            }

            let stats = match author_stats.entry(entry.author.clone()) {
                Entry::Vacant(e) => e.insert(AuthorStats::new()),
                Entry::Occupied(e) => e.into_mut(),
            };

            stats.commits.push(entry.commit_id.clone());
            total_commits.insert(entry.commit_id);
            stats.filenames.push(entry.file_name);
            stats.lines += entry.lines;
            total_lines += entry.lines;
        }

        let total_files = author_stats.values().map(|s| s.filenames.len()).sum();

        let mut output: Vec<AuthorStats> = author_stats
            .into_iter()
            .map(|(author, mut stats)| {
                stats.author = author;
                stats.commits_count = stats
                    .commits
                    .len()
                    .try_into()
                    .context("commits_count overflow")?;
                stats.file_count = stats
                    .filenames
                    .len()
                    .try_into()
                    .context("file_count overflow")?;
                stats.perc_files = if total_files == 0 {
                    0.0
                } else {
                    stats.file_count as f64 / total_files as f64
                };
                stats.perc_commits = if total_commits.is_empty() {
                    0.0
                } else {
                    stats.commits_count as f64 / total_commits.len() as f64
                };
                stats.perc_lines = if total_lines == 0 {
                    0.0
                } else {
                    stats.lines as f64 / total_lines as f64
                };
                Ok(stats)
            })
            .collect::<Result<Vec<AuthorStats>, anyhow::Error>>()
            .context("Failed to calculate stats")?;

        match self.args.sort.as_deref() {
            Some("loc") => output.sort_by(|a, b| b.lines.cmp(&a.lines)),
            Some("files") => output.sort_by(|a, b| b.file_count.cmp(&a.file_count)),
            _ => output.sort_by(|a, b| b.commits_count.cmp(&a.commits_count)),
        }

        let total_lines_i32 = total_lines.try_into().context("total_lines overflow")?;

        Ok((output, total_lines_i32, total_files, total_commits.len()))
    }
}

impl Processable<()> for Fame {
    fn process(&self) -> Result<()> {
        let start_date = if let Some(start_day_back) = self.args.start_day_back {
            Local::now()
                .naive_local()
                .checked_sub_days(Days::new(start_day_back as u64))
        } else {
            Some(NaiveDateTime::MIN)
        };
        let end_date = if let Some(end_day_back) = self.args.end_day_back {
            Local::now()
                .naive_local()
                .checked_sub_days(Days::new(end_day_back as u64))
        } else {
            Some(NaiveDateTime::MAX)
        };

        info!("start_date = {start_date:?}");
        info!("end_date = {end_date:?}");

        if start_date.is_none() || end_date.is_none() {
            return Err(anyhow::anyhow!("start_date or end_date is None"));
        }

        let (earliest_commit, latest_commit) =
            grit_utils::find_commit_range(&self.args.path, start_date, end_date)?;

        info!("Commit range: {earliest_commit:?} to {latest_commit:?}");

        let restrict_authors =
            grit_utils::convert_string_list_to_vec(self.args.restrict_authors.clone());
        let file_names = grit_utils::generate_file_list(
            &self.args.path,
            self.args.include.clone(),
            self.args.exclude.clone(),
        )?;

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .context("Failed to create tokio runtime")?;

        let blame_entries =
            rt.block_on(self.process_files(file_names, earliest_commit, latest_commit))?;

        let (output, total_lines, total_files, total_commits) =
            self.calculate_stats(blame_entries, restrict_authors)?;

        if self.args.csv {
            self.write_csv(output, self.args.file.clone())?;
        } else {
            self.print_table(output, total_lines, total_files, total_commits)?;
        }

        Ok(())
    }
}
