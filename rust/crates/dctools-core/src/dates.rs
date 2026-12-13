use chrono::{Datelike, Local, NaiveDate};
use thiserror::Error;

/// Форматы дат этикеток, принятые в интерфейсе.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateFormat {
    MonthYear,
    MonthYearShort,
    DayMonthYear,
    DayMonthYearShort,
}

impl DateFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::MonthYear => "ММ.ГГГГ",
            Self::MonthYearShort => "ММ.ГГ",
            Self::DayMonthYear => "ДД.ММ.ГГГГ",
            Self::DayMonthYearShort => "ДД.ММ.ГГ",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label.trim() {
            "ММ.ГГГГ" => Some(Self::MonthYear),
            "ММ.ГГ" => Some(Self::MonthYearShort),
            "ДД.ММ.ГГГГ" => Some(Self::DayMonthYear),
            "ДД.ММ.ГГ" => Some(Self::DayMonthYearShort),
            _ => None,
        }
    }

    pub fn has_day(self) -> bool {
        matches!(self, Self::DayMonthYear | Self::DayMonthYearShort)
    }

    pub fn has_full_year(self) -> bool {
        matches!(self, Self::MonthYear | Self::DayMonthYear)
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DateProblem {
    #[error("Неверный формат даты: ожидается {0}")]
    WrongFormat(&'static str),
    #[error("Нет такого дня: {0}")]
    BadDay(i64),
    #[error("Нет такого месяца: {0}")]
    BadMonth(i64),
    #[error("Год из двух цифр: 00..99")]
    ShortYearOutOfRange,
    #[error("Год не может быть раньше 1900")]
    YearTooOld,
    #[error("В месяце {month:02} только {max_day} дней")]
    DayOutOfMonth { month: u32, max_day: u32 },
    #[error("Неверная дата")]
    Invalid,
    #[error("Дата производства не может быть позже сегодняшнего дня")]
    FutureDay,
    #[error("Дата производства не может быть позже текущего месяца")]
    FutureMonth,
    #[error("Ожидается дата в формате {0}")]
    UnexpectedShape(&'static str),
}

/// Проверка даты на конкретную «сегодняшнюю» дату (удобно для тестов).
pub fn validate_date(
    text: &str,
    format: DateFormat,
    allow_future: bool,
    today: NaiveDate,
) -> Result<(), DateProblem> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }

    let parts: Vec<&str> = text.split('.').collect();
    match parts.len() {
        3 => {
            if !format.has_day() {
                return Err(DateProblem::WrongFormat("ММ.ГГГГ / ММ.ГГ"));
            }
            let day = parse_i64(parts[0])?;
            let month = parse_i64(parts[1])?;
            let year = parse_i64(parts[2])?;
            if !(1..=31).contains(&day) {
                return Err(DateProblem::BadDay(day));
            }
            if !(1..=12).contains(&month) {
                return Err(DateProblem::BadMonth(month));
            }
            let calendar_year = if format.has_full_year() {
                if year < 1900 {
                    return Err(DateProblem::YearTooOld);
                }
                year
            } else {
                if !(0..=99).contains(&year) {
                    return Err(DateProblem::ShortYearOutOfRange);
                }
                2000 + year
            };
            let date = build_date(calendar_year, month, day)?;
            if !allow_future && date > today {
                return Err(DateProblem::FutureDay);
            }
            Ok(())
        }
        2 => {
            if format.has_day() {
                return Err(DateProblem::WrongFormat("ДД.ММ.ГГГГ / ДД.ММ.ГГ"));
            }
            let month = parse_i64(parts[0])?;
            let year = parse_i64(parts[1])?;
            if !(1..=12).contains(&month) {
                return Err(DateProblem::BadMonth(month));
            }
            let calendar_year = if format.has_full_year() {
                if year < 1900 {
                    return Err(DateProblem::YearTooOld);
                }
                year
            } else {
                if !(0..=99).contains(&year) {
                    return Err(DateProblem::ShortYearOutOfRange);
                }
                2000 + year
            };
            if !allow_future && (calendar_year, month) > (today.year() as i64, today.month() as i64)
            {
                return Err(DateProblem::FutureMonth);
            }
            Ok(())
        }
        _ => Err(DateProblem::WrongFormat(format.label())),
    }
}

/// То же, но «сегодня» берётся из системных часов.
pub fn validate_date_today(
    text: &str,
    format: DateFormat,
    allow_future: bool,
) -> Result<(), DateProblem> {
    validate_date(text, format, allow_future, Local::now().date_naive())
}

/// Парсит дату (`ДД.ММ.ГГГГ`, `ДД.ММ.ГГ`, `ММ.ГГГГ`, `ММ.ГГ`) в `NaiveDate`
/// для сравнения дат между собой (например «годен до >= даты производства»).
/// Двузначный год трактуется как 20xx.
pub fn parse_date(text: &str, format: DateFormat) -> Option<NaiveDate> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let parts: Vec<&str> = text.split('.').collect();
    let (day, month, year) = match (format.has_day(), parts.len()) {
        (true, 3) => (
            parse_i64(parts[0]).ok()?,
            parse_i64(parts[1]).ok()?,
            parse_i64(parts[2]).ok()?,
        ),
        (false, 2) => (1, parse_i64(parts[0]).ok()?, parse_i64(parts[1]).ok()?),
        _ => return None,
    };
    if !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    let calendar_year = if format.has_full_year() {
        year
    } else {
        2000 + year
    };
    let year_i = i32::try_from(calendar_year).ok()?;
    let month_u = u32::try_from(month).ok()?;
    let day_u = u32::try_from(day).ok()?;
    NaiveDate::from_ymd_opt(year_i, month_u, day_u)
}

/// Приводит дату к выбранному формату. Пустая строка остаётся пустой.
pub fn normalize_date(raw: &str, format: DateFormat) -> Result<String, DateProblem> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }

    let parts: Vec<&str> = raw.split('.').collect();
    let parsed = match parts.len() {
        3 => {
            let day = parse_i64(parts[0])?;
            let month = parse_i64(parts[1])?;
            let year = parse_fixed_year(parts[2])?;
            Some((Some(day), month, year))
        }
        2 => {
            let month = parse_i64(parts[0])?;
            let year = parse_fixed_year(parts[1])?;
            Some((None, month, year))
        }
        _ => None,
    }
    .ok_or(DateProblem::UnexpectedShape("ДД.ММ.ГГГГ или ММ.ГГГГ"))?;

    let (day, month, year) = parsed;
    match (format.has_day(), day) {
        (true, Some(day)) => Ok(format!("{day:02}.{month:02}.{year}")),
        (true, None) => Ok(format!("01.{month:02}.{year}")),
        (false, _) => Ok(format!("{month:02}.{year}")),
    }
}

fn parse_i64(part: &str) -> Result<i64, DateProblem> {
    part.trim().parse::<i64>().map_err(|_| DateProblem::Invalid)
}

fn parse_fixed_year(part: &str) -> Result<i64, DateProblem> {
    let part = part.trim();
    if part.len() != 4 || !part.chars().all(|c| c.is_ascii_digit()) {
        return Err(DateProblem::UnexpectedShape("ДД.ММ.ГГГГ или ММ.ГГГГ"));
    }
    parse_i64(part)
}

fn build_date(year: i64, month: i64, day: i64) -> Result<NaiveDate, DateProblem> {
    let year = i32::try_from(year).map_err(|_| DateProblem::Invalid)?;
    let month = u32::try_from(month).map_err(|_| DateProblem::BadMonth(month))?;
    let day = u32::try_from(day).map_err(|_| DateProblem::BadDay(day))?;
    match NaiveDate::from_ymd_opt(year, month, day) {
        Some(date) => Ok(date),
        None => {
            let max_day = max_day_of_month(year, month);
            Err(DateProblem::DayOutOfMonth { month, max_day })
        }
    }
}

fn max_day_of_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let first_next = NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year, month, 28).expect("дата существует"));
    first_next.pred_opt().map_or(31, |d| d.day())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 8).unwrap()
    }

    #[test]
    fn empty_is_ok() {
        assert_eq!(
            validate_date("", DateFormat::MonthYear, false, today()),
            Ok(())
        );
    }

    #[test]
    fn month_out_of_range() {
        assert_eq!(
            validate_date("13.2025", DateFormat::MonthYear, false, today()),
            Err(DateProblem::BadMonth(13))
        );
    }

    #[test]
    fn february_31_rejected() {
        assert_eq!(
            validate_date("31.02.2026", DateFormat::DayMonthYear, true, today()),
            Err(DateProblem::DayOutOfMonth {
                month: 2,
                max_day: 28
            })
        );
    }

    #[test]
    fn past_day_ok() {
        assert_eq!(
            validate_date("01.01.2020", DateFormat::DayMonthYear, false, today()),
            Ok(())
        );
    }

    #[test]
    fn future_day_rejected() {
        assert_eq!(
            validate_date("01.01.2099", DateFormat::DayMonthYear, false, today()),
            Err(DateProblem::FutureDay)
        );
        assert_eq!(
            validate_date("01.01.2099", DateFormat::DayMonthYear, true, today()),
            Ok(())
        );
    }

    #[test]
    fn short_year_ok() {
        assert_eq!(
            validate_date("05.20", DateFormat::MonthYearShort, false, today()),
            Ok(())
        );
    }

    #[test]
    fn normalize_variants() {
        assert_eq!(normalize_date("", DateFormat::MonthYear).unwrap(), "");
        assert_eq!(
            normalize_date("1.2.2027", DateFormat::DayMonthYear).unwrap(),
            "01.02.2027"
        );
        assert_eq!(
            normalize_date("3.2027", DateFormat::DayMonthYear).unwrap(),
            "01.03.2027"
        );
        assert_eq!(
            normalize_date("2.2027", DateFormat::MonthYear).unwrap(),
            "02.2027"
        );
        assert_eq!(
            normalize_date("2.3.2027", DateFormat::MonthYear).unwrap(),
            "03.2027"
        );
        assert!(normalize_date("не дата", DateFormat::MonthYear).is_err());
    }

    #[test]
    fn parse_date_variants() {
        assert_eq!(
            parse_date("01.05.2026", DateFormat::DayMonthYear),
            NaiveDate::from_ymd_opt(2026, 5, 1)
        );
        assert_eq!(
            parse_date("01.05.26", DateFormat::DayMonthYearShort),
            NaiveDate::from_ymd_opt(2026, 5, 1)
        );
        assert_eq!(
            parse_date("05.2026", DateFormat::MonthYear),
            NaiveDate::from_ymd_opt(2026, 5, 1)
        );
        assert_eq!(
            parse_date("05.26", DateFormat::MonthYearShort),
            NaiveDate::from_ymd_opt(2026, 5, 1)
        );
        assert_eq!(parse_date("", DateFormat::MonthYear), None);
        assert_eq!(parse_date("13.2026", DateFormat::MonthYear), None);
        assert_eq!(parse_date("не дата", DateFormat::MonthYear), None);
    }
}
