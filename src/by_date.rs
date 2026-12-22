use super::Processable;
use crate::utils::grit_utils;
use anyhow::{Context, Result};
use chrono::{DateTime, Datelike, Duration, Local, Weekday};
use git2::Repository;
use std::collections::HashMap;
use std::collections::hash_map::Entry::{Occupied, Vacant};
use std::fs::File;
use std::io;
use std::io::Write;
use std::ops::Add;

/// Configuration for the ByDate analysis
#[derive(Debug)]
pub struct ByDateArgs {
    path: String,
    file: Option<String>,
    ignore_weekends: bool,
    ignore_gap_fill: bool,
    restrict_authors: Option<String>,
}

impl ByDateArgs {
    pub fn new(
        path: String,
        file: Option<String>,
        ignore_weekends: bool,
        ignore_gap_fill: bool,
        restrict_authors: Option<String>,
    ) -> Self {
        Self {
            path,
            file,
            ignore_weekends,
            ignore_gap_fill,
            restrict_authors,
        }
    }
}

/// Represents a single day's commit count
#[derive(PartialOrd, PartialEq, Clone, Debug)]
struct CommitDay {
    date: DateTime<Local>,
    count: i64,
}

impl CommitDay {
    fn new(date: DateTime<Local>, count: i64) -> Self {
        Self { date, count }
    }
}

/// Main ByDate analysis struct
pub struct ByDate {
    args: ByDateArgs,
}

impl ByDate {
    pub fn new(args: ByDateArgs) -> Self {
        Self { args }
    }

    /// Processes git commits and returns a vector of CommitDays
    fn process_commits(&self) -> Result<Vec<CommitDay>> {
        let repo = Repository::open(&self.args.path)
            .with_context(|| format!("Could not open repo at {}", self.args.path))?;

        let restrict_authors =
            grit_utils::convert_string_list_to_vec(self.args.restrict_authors.clone());
        let mut output_map: HashMap<DateTime<Local>, CommitDay> = HashMap::new();

        let mut revwalk = repo.revwalk()?;
        revwalk.set_sorting(git2::Sort::NONE | git2::Sort::TIME)?;
        revwalk.push_head()?;

        for commit_id in revwalk {
            let commit = repo.find_commit(commit_id?)?;
            let commit_time = commit.time().seconds();

            if self.args.ignore_weekends && self.is_weekend(commit_time) {
                continue;
            }

            if let Some(authors) = &restrict_authors {
                let author_name = commit.author().name().unwrap_or_default().to_string();
                if authors.contains(&author_name) {
                    continue;
                }
            }

            let dt = grit_utils::convert_git_time(&commit.time());
            let truncated_dt = grit_utils::truncate_date(dt);
            let entry = match output_map.entry(truncated_dt) {
                Vacant(entry) => entry.insert(CommitDay::new(truncated_dt, 0)),
                Occupied(entry) => entry.into_mut(),
            };
            entry.count += 1;
        }

        let mut output: Vec<CommitDay> = output_map.into_values().collect();
        output.sort_by(|a, b| a.date.cmp(&b.date));

        if !self.args.ignore_gap_fill {
            output = self.fill_date_gaps(output);
        }

        Ok(output)
    }

    /// Checks if a timestamp falls on a weekend
    fn is_weekend(&self, ts: i64) -> bool {
        let dt = DateTime::from_timestamp(ts, 0)
            .expect("timestamp out of range")
            .with_timezone(&Local);
        let weekday = dt.weekday();
        matches!(weekday, Weekday::Sat | Weekday::Sun)
    }

    /// Fills in missing dates with zero counts
    fn fill_date_gaps(&self, input: Vec<CommitDay>) -> Vec<CommitDay> {
        if input.is_empty() {
            return input;
        }

        let start_date = input[0].date;
        let end_date = input[input.len() - 1].date;
        let mut date_map: HashMap<DateTime<Local>, i64> =
            input.into_iter().map(|day| (day.date, day.count)).collect();

        let mut current_date = start_date;
        while current_date <= end_date {
            date_map.entry(current_date).or_insert(0);
            current_date = current_date.add(Duration::days(1));
        }

        let mut output: Vec<CommitDay> = date_map
            .into_iter()
            .map(|(date, count)| CommitDay::new(date, count))
            .collect();
        output.sort_by(|a, b| a.date.cmp(&b.date));
        output
    }

    /// Displays the commit data as text output
    fn display_text_output(&self, output: Vec<CommitDay>) -> Result<()> {
        let mut writer: Box<dyn Write> = match &self.args.file {
            Some(f) => Box::new(File::create(f)?),
            None => Box::new(io::stdout()),
        };

        let mut total_count = 0;
        for day in output.iter() {
            let date_str = grit_utils::format_date(day.date);
            writeln!(writer, "{}: {}", date_str, day.count)?;
            total_count += day.count;
        }

        writeln!(writer, "\nTotal: {}", total_count)?;
        writer.flush()?;

        Ok(())
    }
}

impl Processable<()> for ByDate {
    fn process(&self) -> Result<()> {
        let output = self.process_commits()?;
        self.display_text_output(output)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, NaiveDateTime, TimeZone};
    use log::LevelFilter;
    use std::time::Instant;
    use tempfile::TempDir;

    const LOG_LEVEL: LevelFilter = LevelFilter::Info;

    /// Runs process() against a freshly cloned test repo and asserts it
    /// succeeds. Each test supplies its own ByDateArgs via make_args (which
    /// receives the repo path); the shared logging, init, timing, and assert
    /// dance lives here.
    fn assert_process_ok(label: &str, make_args: impl FnOnce(&str) -> ByDateArgs) {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td: TempDir = crate::grit_test::init_repo();
        let path = td.path().to_str().unwrap();

        let bd = ByDate::new(make_args(path));

        let start = Instant::now();

        let result = match bd.process() {
            Ok(()) => true,
            Err(e) => {
                error!("Error in {label}: {e:?}");
                false
            }
        };

        println!("completed {label} in {:?}", start.elapsed());

        assert!(result, "{label} resut {result}");
    }

    #[test]
    fn test_by_date_no_end() {
        assert_process_ok("test_by_date_no_end", |path| {
            ByDateArgs::new(String::from(path), None, false, false, None)
        });
    }

    #[test]
    fn test_by_date_no_weekends() {
        assert_process_ok("test_by_date_no_weekends", |path| {
            ByDateArgs::new(String::from(path), None, true, false, None)
        });
    }

    #[test]
    fn test_restrict_author() {
        assert_process_ok("test_restrict_author", |path| {
            ByDateArgs::new(
                String::from(path),
                None,
                false,
                false,
                Some(String::from("todd-bush-ln")),
            )
        });
    }

    #[test]
    fn test_by_date_image() {
        assert_process_ok("test_by_date_image", |path| {
            ByDateArgs::new(String::from(path), None, true, true, None)
        });
    }

    #[test]
    fn test_is_weekend() {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let args = ByDateArgs::new(String::from("path"), None, true, true, None);

        let bd = ByDate::new(args);

        let utc_weekday =
            NaiveDateTime::parse_from_str("2020-04-20 0:0", "%Y-%m-%d %H:%M").unwrap();

        let start = Instant::now();
        let weekday = Local.from_local_datetime(&utc_weekday).unwrap();

        let duration = start.elapsed();

        assert!(!bd.is_weekend(weekday.timestamp()), "test_is_weekday");

        println!("test_is_weekend done in {duration:?}");

        let utc_weekend =
            NaiveDateTime::parse_from_str("2020-04-19 0:0", "%Y-%m-%d %H:%M").unwrap();
        let weekend = Local.from_local_datetime(&utc_weekend).unwrap();

        assert!(bd.is_weekend(weekend.timestamp()), "test_is_weekday");
    }

    #[test]
    fn test_fill_date_gaps() {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let args = ByDateArgs::new(String::from("path"), None, true, true, None);

        let bd = ByDate::new(args);

        let test_data: Vec<CommitDay> = [
            CommitDay::new(parse_date("2020-03-13"), 15),
            CommitDay::new(parse_date("2020-03-16"), 45),
        ]
        .to_vec();

        let start = Instant::now();
        let test_out = bd.fill_date_gaps(test_data);
        let duration = start.elapsed();

        println!("test_fill_date_gaps done in {duration:?}");

        assert_eq!(test_out.len(), 4);
        assert_eq!(test_out[2].count, 0);
    }

    #[test]
    fn test_display_text_output_to_file() {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td = TempDir::new().unwrap();
        let out_path = td.path().join("by_date_out.txt");

        let args = ByDateArgs::new(
            String::from("path"),
            Some(out_path.to_str().unwrap().to_string()),
            false,
            false,
            None,
        );

        let bd = ByDate::new(args);

        let test_data: Vec<CommitDay> = [
            CommitDay::new(parse_date("2020-03-13"), 15),
            CommitDay::new(parse_date("2020-03-16"), 45),
        ]
        .to_vec();

        let result = bd.display_text_output(test_data);
        assert!(
            result.is_ok(),
            "display_text_output to file failed: {result:?}"
        );

        let contents = std::fs::read_to_string(&out_path).unwrap();
        assert!(
            contents.contains("2020-03-13: 15"),
            "missing per-day line: {contents}"
        );
        assert!(
            contents.contains("2020-03-16: 45"),
            "missing per-day line: {contents}"
        );
        assert!(
            contents.contains("Total: 60"),
            "missing total line: {contents}"
        );
    }

    fn parse_date(date_str: &str) -> DateTime<Local> {
        crate::grit_test::set_test_logging(LOG_LEVEL);
        let naive_date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d").unwrap();
        let naive_dt = naive_date.and_hms_opt(0, 0, 0).unwrap();
        Local.from_local_datetime(&naive_dt).unwrap()
    }
}
