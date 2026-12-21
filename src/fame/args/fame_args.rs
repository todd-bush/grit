pub struct FameArgs {
    pub path: String,
    pub sort: Option<String>,
    pub start_day_back: Option<u32>,
    pub end_day_back: Option<u32>,
    pub include: Option<String>,
    pub exclude: Option<String>,
    pub restrict_authors: Option<String>,
    pub csv: bool,
    pub file: Option<String>,
}

impl FameArgs {
    pub fn new(
        path: String,
        sort: Option<String>,
        start_day_back: Option<u32>,
        end_day_back: Option<u32>,
        include: Option<String>,
        exclude: Option<String>,
        restrict_authors: Option<String>,
        csv: bool,
        file: Option<String>,
    ) -> Self {
        Self {
            path,
            sort,
            start_day_back,
            end_day_back,
            include,
            exclude,
            restrict_authors,
            csv,
            file,
        }
    }
}
