// Original content from fame.rs
// This file will be split into modules

// Placeholder for original code - will be split into modules

// TODO: Split this content into appropriate modules
// args.rs, models.rs, processor.rs, etc.

// This file will remain as the main module declaration

// Module declarations
pub mod args;
pub mod models;
pub mod processor;
pub mod utils;

#[cfg(test)]
mod tests;

// Re-export for convenience
pub use args::fame_args::FameArgs;
pub use processor::fame::Fame;
