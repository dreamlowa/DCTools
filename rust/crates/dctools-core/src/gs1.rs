use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum Gs1Error {
    #[error("номер пуст")]
    Empty,
    #[error("в номере есть нецифровой символ: {0}")]
    NotDigits(char),
}

/// Контрольная цифра GS1 (mod 10) по номеру **без** контрольной цифры.
///
/// Универсальна для GTIN-8/12/13/14: веса чередуются 3/1 справа налево.
pub fn check_digit(body: &str) -> Result<u8, Gs1Error> {
    let body = body.trim();
    if body.is_empty() {
        return Err(Gs1Error::Empty);
    }

    let mut total: u32 = 0;
    for (i, ch) in body.chars().rev().enumerate() {
        let digit = ch.to_digit(10).ok_or(Gs1Error::NotDigits(ch))?;
        total += digit * if i % 2 == 0 { 3 } else { 1 };
    }
    Ok(((10 - total % 10) % 10) as u8)
}

/// Дописывает контрольную цифру к номеру без неё.
pub fn with_check_digit(body: &str) -> Result<String, Gs1Error> {
    let digit = check_digit(body)?;
    Ok(format!("{}{digit}", body.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtin13_known_value() {
        // 460000000000 -> контрольная цифра 8
        assert_eq!(check_digit("460000000000").unwrap(), 8);
    }

    #[test]
    fn gtin14_known_value() {
        // 08803348035718: тело 0880334803571, контрольная 8
        assert_eq!(check_digit("0880334803571").unwrap(), 8);
    }

    #[test]
    fn empty_is_error() {
        assert_eq!(check_digit("  "), Err(Gs1Error::Empty));
    }

    #[test]
    fn non_digit_is_error() {
        assert_eq!(check_digit("4600A"), Err(Gs1Error::NotDigits('A')));
    }

    #[test]
    fn appends_digit() {
        assert_eq!(with_check_digit("460000000000").unwrap(), "4600000000008");
    }
}
