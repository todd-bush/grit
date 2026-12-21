pub struct AuthorStats {
    pub author: String,
    pub lines: u32,
    pub file_count: u32,
    pub filenames: Vec<String>,
    pub commits: Vec<String>,
    pub commits_count: u32,
    pub perc_lines: f64,
    pub perc_files: f64,
    pub perc_commits: f64,
}

impl AuthorStats {
    pub fn new() -> Self {
        Self {
            author: String::new(),
            lines: 0,
            file_count: 0,
            filenames: Vec::new(),
            commits: Vec::new(),
            commits_count: 0,
            perc_lines: 0.0,
            perc_files: 0.0,
            perc_commits: 0.0,
        }
    }
}
