//! Этикетки DCTools: DataMatrix через внешний zint и вёрстка листа.
//!
//! zint лицензирован под GPL, поэтому он не линкуется, а вызывается
//! отдельным процессом — как в Python-версии.

pub mod pdf;
pub mod zint;

pub use pdf::{LabelsPdfError, generate_codes_pdf};
pub use zint::{Zint, ZintError};
