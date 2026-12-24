//! Tests of the library against SPEC.md. The number in each test name is the rule it checks.
//!
//! All modules form one test program, so Cargo links only once.

mod command;
mod engine;
mod error;
mod filename;
mod link;
mod media;
mod process;
mod progress;
mod state;
mod store;
mod tools;
