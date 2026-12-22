pub struct BlameEntry {
    pub author: String,
    pub commit_id: String,
    pub lines: u32,
    pub file_name: String,
}

impl BlameEntry {
    pub fn new(author: String, commit_id: String, file_name: String) -> Self {
        Self {
            author,
            commit_id,
            lines: 0,
            file_name,
        }
    }
}
