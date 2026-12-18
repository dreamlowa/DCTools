//! Этикетки DCTools: DataMatrix через внешний zint и вёрстка листа.
//!
//! zint лицензирован под GPL, поэтому он не линкуется, а вызывается
//! отдельным процессом — как в Python-версии.

mod fonts;
pub mod grid;
pub mod pdf;
pub mod sheet;
pub mod xlsx;
pub mod zint;

pub use grid::{ALL_LABEL_SIZES, Grid, GridError, LabelSize, dm_scale_for};
pub use pdf::{LabelsPdfError, PageCode, generate_codes_pdf};
pub use sheet::{
    CodePos, DATAMATRIX_SCALE, LabelItem, SheetError, SheetOptions, auto_font_pt,
    generate_sheet_pdf,
};
pub use xlsx::{EscapeMode, XlsxError, write_codes_xlsx};
pub use zint::{Zint, ZintError};
