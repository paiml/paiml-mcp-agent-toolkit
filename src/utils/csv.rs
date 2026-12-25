//! The one place that knows how a CSV field is quoted (RFC 4180).

/// Quote a field when it holds a comma, a quote or a line break.
pub(crate) fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// One line of CSV, with its line end.
pub(crate) fn csv_row<const N: usize>(fields: [&str; N]) -> String {
    fields.map(csv_field).join(",") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_quoted_only_when_it_has_to_be() {
        assert_eq!(csv_field("plain text"), "plain text");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("one\ntwo"), "\"one\ntwo\"");
        assert_eq!(csv_field("one\rtwo"), "\"one\rtwo\"");
        assert_eq!(csv_field(""), "");
    }

    #[test]
    fn a_row_ends_with_one_line_break() {
        assert_eq!(csv_row(["id", "a,b", ""]), "id,\"a,b\",\n");
    }
}
