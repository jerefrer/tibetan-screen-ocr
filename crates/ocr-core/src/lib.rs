//! Core of Tibetan Screen OCR: capture preprocessing, OCR engine supervision, output handling and the command line.

pub mod cli;
pub mod engine;
pub mod models;
pub mod preprocess;
pub mod reading;
pub mod supervisor;
pub mod text;
