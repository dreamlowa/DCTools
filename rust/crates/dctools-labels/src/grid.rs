//! Геометрия листа: сколько этикеток помещается на страницу и где каждая.

use thiserror::Error;

/// Размеры этикетки в миллиметрах.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LabelSize {
    pub width_mm: f32,
    pub height_mm: f32,
}

impl LabelSize {
    /// Разбирает строку вида `58 × 40`, `58x40`, `58*40`.
    pub fn parse(text: &str) -> Result<Self, GridError> {
        let normalized = text.replace(['×', '*', 'X'], "x").replace(' ', "");
        let (w, h) = normalized
            .split_once('x')
            .ok_or_else(|| GridError::BadSize(text.to_string()))?;
        let width_mm: f32 = w
            .replace(',', ".")
            .parse()
            .map_err(|_| GridError::BadSize(text.to_string()))?;
        let height_mm: f32 = h
            .replace(',', ".")
            .parse()
            .map_err(|_| GridError::BadSize(text.to_string()))?;
        if width_mm <= 0.0 || height_mm <= 0.0 {
            return Err(GridError::BadSize(text.to_string()));
        }
        Ok(Self {
            width_mm,
            height_mm,
        })
    }
}

/// Масштаб zint по ширине этикетки (как `dm_scale_for` в Python-версии).
#[must_use]
pub fn dm_scale_for(width_mm: f32) -> u32 {
    if width_mm <= 40.0 {
        4
    } else if width_mm <= 50.0 {
        5
    } else if width_mm <= 60.0 {
        6
    } else {
        8
    }
}

/// Доступные размеры этикеток.
pub const ALL_LABEL_SIZES: &[&str] = &[
    "25 × 25", "30 × 20", "40 × 30", "43 × 25", "50 × 30", "57 × 40", "58 × 40", "58 × 60",
    "60 × 40", "90 × 60",
];

#[derive(Debug, Error, PartialEq, Eq)]
pub enum GridError {
    #[error("неверный размер этикетки: {0}")]
    BadSize(String),
    #[error("этикетка больше листа: {0}×{1} мм")]
    TooBig(u32, u32),
}

/// Раскладка этикеток на странице.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub cols: u32,
    pub rows: u32,
    pub label: LabelSize,
    pub margin_mm: f32,
    pub gap_mm: f32,
}

impl Grid {
    /// Считает сетку под страницу `page_w`×`page_h` мм.
    pub fn fit(
        label: LabelSize,
        page_w: f32,
        page_h: f32,
        margin_mm: f32,
        gap_mm: f32,
    ) -> Result<Self, GridError> {
        let cols = columns(label.width_mm, page_w, margin_mm, gap_mm);
        let rows = columns(label.height_mm, page_h, margin_mm, gap_mm);
        if cols == 0 || rows == 0 {
            return Err(GridError::TooBig(
                label.width_mm.round() as u32,
                label.height_mm.round() as u32,
            ));
        }
        Ok(Self {
            cols,
            rows,
            label,
            margin_mm,
            gap_mm,
        })
    }

    /// Сколько этикеток помещается на одну страницу.
    #[must_use]
    pub fn per_page(&self) -> usize {
        (self.cols * self.rows) as usize
    }

    /// Левый верхний угол этикетки `index` на странице, мм (от верхнего края).
    #[must_use]
    pub fn cell_origin(&self, index: usize) -> (f32, f32) {
        let col = (index as u32) % self.cols;
        let row = (index as u32) / self.cols;
        (
            self.margin_mm + col as f32 * (self.label.width_mm + self.gap_mm),
            self.margin_mm + row as f32 * (self.label.height_mm + self.gap_mm),
        )
    }

    /// Число страниц под `count` этикеток.
    #[must_use]
    pub fn pages_for(&self, count: usize) -> usize {
        let per_page = self.per_page();
        count.div_ceil(per_page)
    }
}

fn columns(size_mm: f32, page_mm: f32, margin_mm: f32, gap_mm: f32) -> u32 {
    let usable = page_mm - 2.0 * margin_mm;
    if usable < size_mm {
        return 0;
    }
    let count = ((usable + gap_mm) / (size_mm + gap_mm)).floor();
    count.max(0.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sizes() {
        assert_eq!(
            LabelSize::parse("58 × 40").unwrap(),
            LabelSize {
                width_mm: 58.0,
                height_mm: 40.0
            }
        );
        assert_eq!(LabelSize::parse("30x20").unwrap().width_mm, 30.0);
        assert_eq!(LabelSize::parse("25*25").unwrap().height_mm, 25.0);
        assert!(LabelSize::parse("40").is_err());
        assert!(LabelSize::parse("0x20").is_err());
    }

    #[test]
    fn scale_by_width() {
        assert_eq!(dm_scale_for(30.0), 4);
        assert_eq!(dm_scale_for(45.0), 5);
        assert_eq!(dm_scale_for(58.0), 6);
        assert_eq!(dm_scale_for(90.0), 8);
    }

    #[test]
    fn a4_fits_58x40() {
        let grid = Grid::fit(LabelSize::parse("58 × 40").unwrap(), 210.0, 297.0, 5.0, 2.0).unwrap();
        assert_eq!(grid.cols, 3);
        assert_eq!(grid.rows, 6);
        assert_eq!(grid.per_page(), 18);
    }

    #[test]
    fn cell_origins_go_row_by_row() {
        let grid = Grid::fit(LabelSize::parse("58 × 40").unwrap(), 210.0, 297.0, 5.0, 2.0).unwrap();
        assert_eq!(grid.cell_origin(0), (5.0, 5.0));
        assert_eq!(grid.cell_origin(1), (65.0, 5.0));
        assert_eq!(grid.cell_origin(3), (5.0, 47.0));
    }

    #[test]
    fn pages_round_up() {
        let grid = Grid::fit(LabelSize::parse("58 × 40").unwrap(), 210.0, 297.0, 5.0, 2.0).unwrap();
        assert_eq!(grid.pages_for(0), 0);
        assert_eq!(grid.pages_for(1), 1);
        assert_eq!(grid.pages_for(18), 1);
        assert_eq!(grid.pages_for(19), 2);
    }

    #[test]
    fn too_big_label_rejected() {
        let grid = Grid::fit(
            LabelSize::parse("300 × 20").unwrap(),
            210.0,
            297.0,
            5.0,
            2.0,
        );
        assert!(matches!(grid, Err(GridError::TooBig(..))));
    }
}
