//! Compares two interfaces and judges every difference.

use crate::model::Interface;
use crate::report::Report;

/// Compares two versions of a program.
pub fn compare(_old: &Interface, _new: &Interface) -> Result<Report, String> {
    Err("comparing is not implemented yet".into())
}
