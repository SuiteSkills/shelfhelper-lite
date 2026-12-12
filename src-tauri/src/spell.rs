//! ShelfHelper Lite: the spell check belongs to the PDF quality check,
//! which is part of ShelfHelper full.

use std::path::Path;

pub fn add_to_dictionary(_data_dir: &Path, _word: &str) -> Result<(), String> {
    Err(crate::license::LOCKED.into())
}
