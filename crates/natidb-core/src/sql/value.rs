//! Result values -> JSON cells. Drivers hand over the server's own text rendering (MySQL text
//! protocol, Postgres simple query), so one conversion routine serves both and unknown types
//! fall back to text without loss.

use crate::model::Cell;

/// Longest value kept in a cell; anything beyond is cut and the page is flagged `truncated`.
pub const MAX_CELL_BYTES: usize = 64 * 1024;

/// How a column's values map to JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    Int,
    Float,
    Decimal,
    Bool,
    Bytes,
    Timestamp,
    Text,
}

pub fn classify_mysql(type_name: &str) -> CellKind {
    let name = type_name.trim().to_ascii_uppercase();
    let base = name.strip_suffix(" UNSIGNED").unwrap_or(&name);
    match base {
        "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "INTEGER" | "BIGINT" | "BOOLEAN"
        | "YEAR" => CellKind::Int,
        "FLOAT" | "DOUBLE" | "REAL" => CellKind::Float,
        "DECIMAL" | "NUMERIC" => CellKind::Decimal,
        "BIT" | "BINARY" | "VARBINARY" | "TINYBLOB" | "BLOB" | "MEDIUMBLOB" | "LONGBLOB"
        | "GEOMETRY" => CellKind::Bytes,
        "DATETIME" | "TIMESTAMP" => CellKind::Timestamp,
        _ => CellKind::Text,
    }
}

pub fn classify_pg(type_name: &str) -> CellKind {
    match type_name.trim().to_ascii_uppercase().as_str() {
        "INT2" | "INT4" | "INT8" | "OID" => CellKind::Int,
        "FLOAT4" | "FLOAT8" => CellKind::Float,
        "NUMERIC" | "MONEY" => CellKind::Decimal,
        "BOOL" => CellKind::Bool,
        "BYTEA" => CellKind::Bytes,
        "TIMESTAMP" | "TIMESTAMPTZ" => CellKind::Timestamp,
        _ => CellKind::Text,
    }
}

/// Integers past this magnitude lose precision as JSON numbers (JS doubles), so they go as strings.
const MAX_SAFE_INT: i128 = 1 << 53;

/// Converts a server text rendering. Returns the cell and whether it was truncated.
pub fn text_cell(kind: CellKind, raw: &[u8], limit: usize) -> (Cell, bool) {
    match kind {
        CellKind::Bytes => bytes_cell(raw, limit),
        CellKind::Int | CellKind::Float | CellKind::Bool => (scalar_cell(kind, raw), false),
        CellKind::Timestamp => {
            let (cell, cut) = plain_text(raw, limit);
            match cell {
                Cell::String(s) => (Cell::String(iso_timestamp(&s)), cut),
                other => (other, cut),
            }
        }
        CellKind::Decimal | CellKind::Text => plain_text(raw, limit),
    }
}

fn scalar_cell(kind: CellKind, raw: &[u8]) -> Cell {
    let text = String::from_utf8_lossy(raw);
    let t = text.trim();
    match kind {
        CellKind::Int => match t.parse::<i128>() {
            Ok(v) if v.abs() <= MAX_SAFE_INT => Cell::from(v as i64),
            _ => Cell::String(t.to_string()),
        },
        CellKind::Float => match t.parse::<f64>() {
            Ok(v) if v.is_finite() => serde_json::Number::from_f64(v)
                .map(Cell::Number)
                .unwrap_or_else(|| Cell::String(t.to_string())),
            Ok(v) if v.is_nan() => Cell::String("NaN".into()),
            Ok(v) if v > 0.0 => Cell::String("Infinity".into()),
            Ok(_) => Cell::String("-Infinity".into()),
            Err(_) => Cell::String(t.to_string()),
        },
        _ => match t {
            "t" | "true" | "TRUE" => Cell::Bool(true),
            "f" | "false" | "FALSE" => Cell::Bool(false),
            _ => Cell::String(t.to_string()),
        },
    }
}

fn plain_text(raw: &[u8], limit: usize) -> (Cell, bool) {
    let cut = raw.len() > limit;
    // A few extra bytes let a char that straddles the limit decode whole before we cut.
    let window = &raw[..raw.len().min(limit + 4)];
    let mut s = String::from_utf8_lossy(window).into_owned();
    if s.len() > limit {
        let mut end = limit;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    (Cell::String(s), cut)
}

/// "2024-01-02 03:04:05+00" -> "2024-01-02T03:04:05+00:00".
fn iso_timestamp(s: &str) -> String {
    let b = s.as_bytes();
    if b.len() < 11 || b[10] != b' ' || !b[0].is_ascii_digit() {
        return s.to_string();
    }
    let mut out = format!("{}T{}", &s[..10], &s[11..]);
    // Postgres prints whole-hour zones as "+00"; ISO wants "+00:00".
    if let Some(p) = out.rfind(['+', '-']).filter(|&p| p > 11) {
        if out.len() - p == 3 && out[p + 1..].bytes().all(|c| c.is_ascii_digit()) {
            out.push_str(":00");
        }
    }
    out
}

/// Raw bytes as "0x..." hex, cut at `limit` bytes.
pub fn bytes_cell(raw: &[u8], limit: usize) -> (Cell, bool) {
    let cut = raw.len() > limit;
    let kept = &raw[..raw.len().min(limit)];
    (Cell::String(format!("0x{}", hex::encode(kept))), cut)
}

/// Postgres renders bytea as "\\x<hex>"; this turns it into the shared "0x<hex>" form.
pub fn pg_bytea_cell(text: &str, limit: usize) -> (Cell, bool) {
    let hex = text.strip_prefix("\\x").unwrap_or(text);
    let cut = hex.len() > limit * 2;
    let kept = &hex[..hex.len().min(limit * 2)];
    (Cell::String(format!("0x{kept}")), cut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cell(kind: CellKind, text: &str) -> Cell {
        text_cell(kind, text.as_bytes(), MAX_CELL_BYTES).0
    }

    #[test]
    fn integers_are_numbers_inside_the_safe_range() {
        assert_eq!(cell(CellKind::Int, "42"), json!(42));
        assert_eq!(cell(CellKind::Int, "-7"), json!(-7));
        assert_eq!(
            cell(CellKind::Int, "9007199254740992"),
            json!(9007199254740992_i64)
        );
        assert_eq!(
            cell(CellKind::Int, "-9007199254740992"),
            json!(-9007199254740992_i64)
        );
    }

    #[test]
    fn integers_beyond_two_to_the_53_are_strings() {
        assert_eq!(
            cell(CellKind::Int, "9007199254740993"),
            json!("9007199254740993")
        );
        assert_eq!(
            cell(CellKind::Int, "-9007199254740993"),
            json!("-9007199254740993")
        );
        // BIGINT UNSIGNED max does not fit i64 either.
        assert_eq!(
            cell(CellKind::Int, "18446744073709551615"),
            json!("18446744073709551615")
        );
    }

    #[test]
    fn decimals_keep_every_digit() {
        assert_eq!(
            cell(CellKind::Decimal, "12345678901234567890.123456789"),
            json!("12345678901234567890.123456789")
        );
        assert_eq!(cell(CellKind::Decimal, "0.10"), json!("0.10"));
    }

    #[test]
    fn floats_are_numbers_and_specials_are_strings() {
        assert_eq!(cell(CellKind::Float, "1.5"), json!(1.5));
        assert_eq!(cell(CellKind::Float, "-0.25"), json!(-0.25));
        assert_eq!(cell(CellKind::Float, "NaN"), json!("NaN"));
        assert_eq!(cell(CellKind::Float, "Infinity"), json!("Infinity"));
        assert_eq!(cell(CellKind::Float, "-Infinity"), json!("-Infinity"));
        assert_eq!(cell(CellKind::Float, "inf"), json!("Infinity"));
    }

    #[test]
    fn booleans_follow_postgres_text() {
        assert_eq!(cell(CellKind::Bool, "t"), json!(true));
        assert_eq!(cell(CellKind::Bool, "f"), json!(false));
        assert_eq!(cell(CellKind::Bool, "true"), json!(true));
    }

    #[test]
    fn timestamps_become_iso_strings() {
        assert_eq!(
            cell(CellKind::Timestamp, "2024-01-02 03:04:05"),
            json!("2024-01-02T03:04:05")
        );
        assert_eq!(
            cell(CellKind::Timestamp, "2024-01-02 03:04:05.123456+00"),
            json!("2024-01-02T03:04:05.123456+00:00")
        );
        assert_eq!(
            cell(CellKind::Timestamp, "2024-01-02 03:04:05-05:30"),
            json!("2024-01-02T03:04:05-05:30")
        );
        assert_eq!(cell(CellKind::Timestamp, "infinity"), json!("infinity"));
    }

    #[test]
    fn text_passes_through_and_invalid_utf8_is_lossy() {
        assert_eq!(cell(CellKind::Text, "héllo"), json!("héllo"));
        assert_eq!(
            text_cell(CellKind::Text, &[b'a', 0xff, b'b'], 64).0,
            json!("a\u{fffd}b")
        );
    }

    #[test]
    fn bytes_are_prefixed_hex() {
        assert_eq!(
            bytes_cell(&[0xde, 0xad, 0xbe, 0xef], 64),
            (json!("0xdeadbeef"), false)
        );
        assert_eq!(bytes_cell(&[], 64), (json!("0x"), false));
        assert_eq!(
            pg_bytea_cell("\\xdeadbeef", 64),
            (json!("0xdeadbeef"), false)
        );
    }

    #[test]
    fn long_text_is_cut_on_a_char_boundary() {
        let text = "ñ".repeat(10);
        let (cell, cut) = text_cell(CellKind::Text, text.as_bytes(), 5);
        assert!(cut);
        // 5 bytes of 2-byte chars: two whole chars fit.
        assert_eq!(cell, json!("ññ"));
        let (_, cut) = text_cell(CellKind::Text, b"short", 5);
        assert!(!cut);
    }

    #[test]
    fn long_bytes_are_cut_and_flagged() {
        let data = vec![0xab; 100];
        let (cell, cut) = bytes_cell(&data, 4);
        assert!(cut);
        assert_eq!(cell, json!("0xabababab"));
    }

    #[test]
    fn the_limit_is_64_kib() {
        assert_eq!(MAX_CELL_BYTES, 64 * 1024);
        let big = "x".repeat(MAX_CELL_BYTES + 1);
        let (cell, cut) = text_cell(CellKind::Text, big.as_bytes(), MAX_CELL_BYTES);
        assert!(cut);
        assert_eq!(cell.as_str().unwrap().len(), MAX_CELL_BYTES);
    }

    #[test]
    fn mysql_types_classify() {
        for (name, kind) in [
            ("BIGINT UNSIGNED", CellKind::Int),
            ("INT", CellKind::Int),
            ("BOOLEAN", CellKind::Int),
            ("YEAR", CellKind::Int),
            ("DOUBLE", CellKind::Float),
            ("FLOAT", CellKind::Float),
            ("DECIMAL", CellKind::Decimal),
            ("BLOB", CellKind::Bytes),
            ("VARBINARY", CellKind::Bytes),
            ("BIT", CellKind::Bytes),
            ("GEOMETRY", CellKind::Bytes),
            ("DATETIME", CellKind::Timestamp),
            ("TIMESTAMP", CellKind::Timestamp),
            ("DATE", CellKind::Text),
            ("JSON", CellKind::Text),
            ("VARCHAR", CellKind::Text),
            ("SOMETHING NEW", CellKind::Text),
        ] {
            assert_eq!(classify_mysql(name), kind, "{name}");
        }
    }

    #[test]
    fn postgres_types_classify() {
        for (name, kind) in [
            ("INT2", CellKind::Int),
            ("INT4", CellKind::Int),
            ("INT8", CellKind::Int),
            ("OID", CellKind::Int),
            ("FLOAT4", CellKind::Float),
            ("FLOAT8", CellKind::Float),
            ("NUMERIC", CellKind::Decimal),
            ("MONEY", CellKind::Decimal),
            ("BOOL", CellKind::Bool),
            ("BYTEA", CellKind::Bytes),
            ("TIMESTAMP", CellKind::Timestamp),
            ("TIMESTAMPTZ", CellKind::Timestamp),
            ("DATE", CellKind::Text),
            ("UUID", CellKind::Text),
            ("JSONB", CellKind::Text),
            ("INT4[]", CellKind::Text),
            ("custom_enum", CellKind::Text),
        ] {
            assert_eq!(classify_pg(name), kind, "{name}");
        }
    }
}
