//! Этикетки DCTools: DataMatrix через внешний zint и вёрстка листа.
//!
//! zint лицензирован под GPL, поэтому он не линкуется, а вызывается
//! отдельным процессом — как в Python-версии.

mod fonts;
pub mod grid;
pub mod pdf;
pub mod sheet;
pub mod uniform;
pub mod xlsx;
pub mod zint;

pub use grid::{ALL_LABEL_SIZES, Grid, GridError, LabelSize, dm_scale_for};
pub use pdf::{LabelsPdfError, PageCode, generate_codes_pdf};
pub use sheet::{
    CodePos, DATAMATRIX_SCALE, LabelItem, SheetError, SheetOptions, SmallLineSpec,
    SmallSquareLayout, SmallTextPlacement, auto_font_pt, generate_sheet_pdf, is_small_square_label,
    small_square_layout,
};
pub use uniform::{
    ProdDate, ShelfUnit, UniformLayout, UniformLine, compute_expiry, gtin_from_code,
    has_orphan_line, parse_production_date, plural_ru, shelf_life_line, text_width_mm, tokenize,
    uniform_label_layout, wrap_text,
};
pub use xlsx::{EscapeMode, XlsxError, write_codes_xlsx};
pub use zint::{Zint, ZintError};
