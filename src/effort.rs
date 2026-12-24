use super::Processable;
use crate::utils::grit_utils;
use crate::utils::grit_utils::configure_blame_options;
use anyhow::Result;
use chrono::offset::Local;
use chrono::{DateTime, Days};
use csv::Writer;
use futures::future::join_all;
use git2::{BlameOptions, Repository};
use indicatif::ProgressBar;
use prettytable::{format, row, Table};
use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};
use tokio::task::JoinHandle;

pub struct EffortArgs {
    path: String,
    start_day_back: Option<u32>,
    end_day_back: Option<u32>,
    table: bool,
    include: Option<String>,
    exclude: Option<String>,
    restrict_authors: Option<String>,
}

impl EffortArgs {
    pub fn new(
        path: String,
        start_day_back: Option<u32>,
        end_day_back: Option<u32>,
        table: bool,
        include: Option<String>,
        exclude: Option<String>,
        restrict_authors: Option<String>,
    ) -> EffortArgs {
        EffortArgs {
            path,
            start_day_back,
            end_day_back,
            table,
            include,
            exclude,
            restrict_authors,
        }
    }
}

#[derive(Clone)]
struct EffortOutput {
    file: String,
    commits: i32,
    active_days: i32,
}

impl EffortOutput {
    pub fn new(file: String) -> EffortOutput {
        EffortOutput {
            file,
            commits: 0,
            active_days: 0,
        }
    }
}

#[derive(Clone)]
struct EffortProcessor {
    repo: Arc<Mutex<Repository>>,
    earliest_commit: Option<Vec<u8>>,
    latest_commit: Option<Vec<u8>>,
    restrict_authors: Option<Vec<String>>,
}

impl EffortProcessor {
    pub fn new(
        path: String,
        earliest_commit: Option<Vec<u8>>,
        latest_commit: Option<Vec<u8>>,
        restrict_authors: Option<Vec<String>>,
    ) -> Result<Self> {
        let repo = Repository::open(&path)?;
        Ok(Self {
            repo: Arc::new(Mutex::new(repo)),
            earliest_commit,
            latest_commit,
            restrict_authors,
        })
    }

    async fn process_file(&self, file_name: &str) -> Result<EffortOutput> {
        let file_path = Path::new(file_name);

        let mut options = BlameOptions::new();
        options.track_copies_any_commit_copies(false);
        configure_blame_options(
            &mut options,
            self.earliest_commit.as_deref(),
            self.latest_commit.as_deref(),
        )?;

        let mut effort_commits: HashSet<String> = HashSet::new();
        let mut effort_dates: HashSet<DateTime<Local>> = HashSet::new();

        {
            let repo = self.repo.lock().unwrap();
            let blame = repo.blame_file(file_path, Some(&mut options))?;

            for hunk in blame.iter() {
                let commit_id = hunk.final_commit_id();

                // Check the restrict list first, using the hunk's own signature so an
                // excluded author skips the find_commit / convert_git_time work below.
                if let Some(v) = &self.restrict_authors {
                    let name: String =
                        String::from_utf8_lossy(hunk.final_signature().name_bytes()).to_string();
                    if v.iter().any(|a| a == &name) {
                        continue;
                    }
                }

                let commit = repo.find_commit(commit_id)?;
                let commit_date = grit_utils::convert_git_time(&commit.time());

                effort_commits.insert(commit_id.to_string());
                effort_dates.insert(commit_date);
            }
        }

        let mut result = EffortOutput::new(String::from(file_name));
        result.commits = effort_commits.len() as i32;
        result.active_days = effort_dates.len() as i32;

        Ok(result)
    }
}

pub struct Effort {
    args: EffortArgs,
}

impl Effort {
    pub fn new(args: EffortArgs) -> Effort {
        Effort { args }
    }

    fn display_csv(&self, data: Vec<EffortOutput>) -> Result<()> {
        let mut wtr = Writer::from_writer(io::stdout());

        wtr.write_record(["file", "commits", "active days"])
            .expect("cannot serialize header row");

        data.iter().for_each(|r| {
            wtr.serialize((r.file.clone(), r.commits, r.active_days))
                .expect("Cannot serialize table row");
        });

        wtr.flush().expect("Cannot flush the writer");

        Ok(())
    }

    fn display_table(&self, data: Vec<EffortOutput>) -> Result<()> {
        let mut table = Table::new();

        table.set_titles(row!["File", "Commits", "Active Days"]);

        data.iter().for_each(|r| {
            table.add_row(row![r.file, r.commits, r.active_days]);
        });

        table.set_format(*format::consts::FORMAT_NO_LINESEP_WITH_TITLE);
        table.printstd();

        Ok(())
    }
}

impl Processable<()> for Effort {
    fn process(&self) -> Result<()> {
        let start_date = if let Some(start_day_back) = self.args.start_day_back {
            Local::now()
                .naive_local()
                .checked_sub_days(Days::new(start_day_back as u64))
        } else {
            None
        };
        let end_date = if let Some(end_day_back) = self.args.end_day_back {
            Local::now()
                .naive_local()
                .checked_sub_days(Days::new(end_day_back as u64))
        } else {
            None
        };

        let (earliest_commit, latest_commit) =
            grit_utils::find_commit_range(&self.args.path, start_date, end_date)?;

        let file_names: Vec<String> = grit_utils::generate_file_list(
            &self.args.path,
            self.args.include.clone(),
            self.args.exclude.clone(),
        )?;

        let restrict_authors =
            grit_utils::convert_string_list_to_vec(self.args.restrict_authors.clone());

        let ep = EffortProcessor::new(
            self.args.path.clone(),
            earliest_commit,
            latest_commit,
            restrict_authors,
        )?;

        let pgb = ProgressBar::new(file_names.len() as u64);
        let arc_pgb = Arc::new(RwLock::new(pgb));

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();

        let mut tasks: Vec<JoinHandle<Result<EffortOutput, ()>>> = vec![];

        for file_name in file_names {
            let ep = ep.clone();
            let arc_pgb_c = arc_pgb.clone();
            tasks.push(rt.spawn(async move {
                ep.process_file(&file_name.clone())
                    .await
                    .inspect(|_e| {
                        arc_pgb_c
                            .write()
                            .expect("cannot open ProgressBar to write")
                            .inc(1);
                    })
                    .map_err(|err| {
                        error!("Error processing effort: {err}");
                    })
            }));
        }

        let jh_results = rt.block_on(join_all(tasks));

        arc_pgb
            .write()
            .expect("Cannot open ProgressBar to write")
            .finish();

        let mut results: Vec<EffortOutput> = jh_results
            .into_iter()
            .map(|jh| jh.unwrap().unwrap().clone())
            .collect();

        results.sort_by(|a, b| b.commits.cmp(&a.commits));

        if self.args.table {
            self.display_table(results)
                .expect("Failed to create Effort table");
        } else {
            self.display_csv(results)
                .expect("Failed to create Effort CSV");
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::Oid;
    use log::LevelFilter;
    use tempfile::TempDir;

    const LOG_LEVEL: LevelFilter = LevelFilter::Info;

    #[test]
    fn test_effort() {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td: TempDir = crate::grit_test::init_repo();
        let path = td.path().to_str().unwrap();

        let args = EffortArgs::new(String::from(path), None, None, false, None, None, None);

        let effort = Effort::new(args);

        let _result = effort.process();
    }

    #[test]
    fn test_effort_include() {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td: TempDir = crate::grit_test::init_repo();
        let path = td.path().to_str().unwrap();
        let ea = EffortArgs::new(
            path.to_string(),
            None,
            None,
            true,
            Some("*.rs,*.md".to_string()),
            None,
            None,
        );

        let e = Effort::new(ea);

        let _result = e.process();
    }

    #[test]
    fn test_effort_restrict_author() {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td: TempDir = crate::grit_test::init_repo();
        let path = td.path().to_str().unwrap();
        let ea = EffortArgs::new(
            path.to_string(),
            None,
            None,
            true,
            None,
            None,
            Some(String::from("todd-bush-ln")),
        );

        let e = Effort::new(ea);

        let _result = e.process();
    }

    #[test]
    fn test_restrict_author_excludes_hunk_not_file() -> Result<(), Box<dyn std::error::Error>> {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td = TempDir::new().unwrap();
        build_two_author_repo(&td);

        let ep = EffortProcessor::new(
            td.path().to_str().unwrap().to_string(),
            None,
            None,
            Some(vec![String::from("alice")]),
        )?;

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let result = rt.block_on(ep.process_file("a.txt")).unwrap();

        // alice owns line 1, bob owns line 2. Excluding alice must drop only
        // alice's hunk, leaving bob's commit counted. The old `break` aborted
        // the whole loop at alice's (first) hunk, yielding 0.
        assert_eq!(
            result.commits, 1,
            "excluding an author must not zero the file"
        );
        Ok(())
    }

    /// Builds a two-commit repo where alice creates the first line of
    /// `a.txt` and bob appends the second, so the two lines blame to different
    /// authors in file order.
    fn build_two_author_repo(td: &TempDir) -> Repository {
        use git2::Signature;
        use std::io::Write as _;

        let repo = Repository::init(td.path()).unwrap();

        std::fs::write(td.path().join("a.txt"), "line1\n").unwrap();
        let c1 = {
            let mut index = repo.index().unwrap();
            index.add_path(Path::new("a.txt")).unwrap();
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let sig = Signature::now("alice", "alice@example.com").unwrap();
            repo.commit(Some("HEAD"), &sig, &sig, "alice", &tree, &[])
                .unwrap()
        };

        {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(td.path().join("a.txt"))
                .unwrap();
            f.write_all(b"line2\n").unwrap();
        }
        let _c2 = {
            let mut index = repo.index().unwrap();
            index.add_path(Path::new("a.txt")).unwrap();
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let sig = Signature::now("bob", "bob@example.com").unwrap();
            let parent = repo.find_commit(c1).unwrap();
            repo.commit(Some("HEAD"), &sig, &sig, "bob", &tree, &[&parent])
                .unwrap()
        };

        repo
    }

    #[test]
    fn test_effort_commit_range() -> Result<(), Box<dyn std::error::Error>> {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td = TempDir::new().unwrap();
        let oids = build_three_commit_repo(&td);
        let path = td.path().to_str().unwrap().to_string();

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();

        // No range: every commit is blamed.
        let unbounded = EffortProcessor::new(path.clone(), None, None, None)?;
        let all = rt.block_on(unbounded.process_file("a.txt")).unwrap();
        assert_eq!(all.commits, 3, "unbounded blame sees all three commits");

        // A full range (oldest..newest) is a no-op and must still see all three.
        let full = EffortProcessor::new(
            path.clone(),
            Some(oids[0].as_bytes().to_vec()),
            Some(oids[2].as_bytes().to_vec()),
            None,
        )?;
        let full_res = rt.block_on(full.process_file("a.txt")).unwrap();
        assert_eq!(full_res.commits, 3, "full range is a no-op");

        // Bounding the newest commit to the middle commit must run the Some arms
        // and drop the newest commit from the blame.
        let newest =
            EffortProcessor::new(path.clone(), None, Some(oids[1].as_bytes().to_vec()), None)?;
        let newest_res = rt.block_on(newest.process_file("a.txt")).unwrap();
        assert!(
            newest_res.commits < all.commits,
            "newest_commit bound must exclude at least one commit; got {}",
            newest_res.commits
        );

        // Bounding the oldest commit to the middle commit must run the Some arm
        // and drop the oldest commit from the blame.
        let oldest =
            EffortProcessor::new(path.clone(), Some(oids[1].as_bytes().to_vec()), None, None)?;
        let oldest_res = rt.block_on(oldest.process_file("a.txt")).unwrap();
        assert!(
            oldest_res.commits < all.commits,
            "oldest_commit bound must exclude at least one commit; got {}",
            oldest_res.commits
        );
        Ok(())
    }

    /// Builds a three-commit repo where alice, bob, and charlie each append one
    /// line to `a.txt`, and returns the commit OIDs in chronological order so a
    /// test can build a blame range from them.
    fn build_three_commit_repo(td: &TempDir) -> Vec<Oid> {
        use git2::Signature;
        use std::io::Write as _;

        let repo = Repository::init(td.path()).unwrap();
        let mut oids: Vec<Oid> = Vec::new();

        for author in ["alice", "bob", "charlie"] {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(td.path().join("a.txt"))
                .unwrap();
            f.write_all(format!("{author}\n").as_bytes()).unwrap();
            drop(f);

            let oid = {
                let mut index = repo.index().unwrap();
                index.add_path(Path::new("a.txt")).unwrap();
                index.write().unwrap();
                let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
                let sig = Signature::now(author, "a@example.com").unwrap();
                let parent_commit = oids.last().map(|oid| repo.find_commit(*oid).unwrap());
                let parents_ref: &[&git2::Commit] = match parent_commit.as_ref() {
                    Some(p) => &[p],
                    None => &[],
                };
                repo.commit(Some("HEAD"), &sig, &sig, author, &tree, parents_ref)
                    .unwrap()
            };
            oids.push(oid);
        }

        oids
    }
}
