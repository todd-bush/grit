use crate::Processable;
use crate::fame::args::fame_args::FameArgs;
use crate::fame::processor::fame::Fame;
use std::time::Instant;

mod tests {
    use super::*;
    use log::LevelFilter;
    use tempfile::TempDir;

    const LOG_LEVEL: LevelFilter = LevelFilter::Info;

    #[test]
    fn test_process_fame() {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td: TempDir = crate::grit_test::init_repo();
        let path = td.path().to_str().unwrap();

        let args = FameArgs::new(
            String::from(path),
            Some("loc".to_string()),
            None,
            None,
            None,
            None,
            None,
            false,
            None,
        );

        let f = Fame::new(args);

        let result = match f.process() {
            Ok(()) => true,
            Err(_t) => {
                error!("test_process_file result was {_t}");
                false
            }
        };

        assert!(result, "test_process_file result was {result}");
    }

    #[test]
    fn test_process_fame_start_date() {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td: TempDir = crate::grit_test::init_repo();
        let path = td.path().to_str().unwrap();

        let days_back = 30;

        let args = FameArgs::new(
            path.to_string(),
            Some("loc".to_string()),
            Some(days_back),
            None,
            None,
            None,
            None,
            false,
            None,
        );

        let fame = Fame::new(args);

        let start = Instant::now();

        let result = match fame.process() {
            Ok(()) => true,
            Err(_t) => {
                error!("test_process_fame_start_date result was {_t}");
                false
            }
        };

        let duration = start.elapsed();

        assert!(result, "test_process_fame_start_date result was {result}");

        println!("completed test_process_fame_start_date in {duration:?}");
    }

    #[test]
    fn test_process_fame_end_date() {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td: TempDir = crate::grit_test::init_repo();
        let path = td.path().to_str().unwrap();

        let args = FameArgs::new(
            path.to_string(),
            Some("loc".to_string()),
            None,
            Some(30),
            None,
            None,
            None,
            true,
            None,
        );

        let fame = Fame::new(args);

        let start = Instant::now();

        let result = match fame.process() {
            Ok(()) => true,
            Err(_t) => false,
        };

        let duration = start.elapsed();

        assert!(result, "test_process_fame_end_date result was {result}");

        println!("completed test_process_fame_end_date in {duration:?}");
    }

    #[test]
    fn test_process_fame_include() {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td: TempDir = crate::grit_test::init_repo();
        let path = td.path().to_str().unwrap();

        let args = FameArgs::new(
            path.to_string(),
            Some("loc".to_string()),
            None,
            None,
            Some("*.rs,*.md".to_string()),
            None,
            None,
            true,
            None,
        );

        let fame = Fame::new(args);

        let start = Instant::now();

        let result = match fame.process() {
            Ok(()) => true,
            Err(_t) => false,
        };

        let duration = start.elapsed();

        assert!(result, "test_process_fame_include result was {result}");

        println!("completed test_process_fame_include in {duration:?}");
    }

    #[test]
    fn test_process_fame_restrict_author() {
        crate::grit_test::set_test_logging(LOG_LEVEL);

        let td: TempDir = crate::grit_test::init_repo();
        let path = td.path().to_str().unwrap();

        let args = FameArgs::new(
            path.to_string(),
            Some("loc".to_string()),
            None,
            None,
            None,
            None,
            Some(String::from("todd-bush")),
            false,
            None,
        );

        let fame = Fame::new(args);

        let start = Instant::now();

        let result = match fame.process() {
            Ok(()) => true,
            Err(_t) => false,
        };

        let duration = start.elapsed();

        assert!(
            result,
            "test_process_fame_restrict_author result was {result}"
        );

        println!("completed test_process_fame_restrict_author in {duration:?}");
    }
}
