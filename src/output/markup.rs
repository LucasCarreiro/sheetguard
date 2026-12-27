use std::fmt;

use crate::wording::escaped;

pub struct Safe<'a>(pub &'a str);

impl fmt::Display for Safe<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut lines = self.0.split('\n');
        if let Some(first) = lines.next() {
            write_line(formatter, first)?;
        }
        for line in lines {
            formatter.write_str("\n")?;
            write_line(formatter, line)?;
        }
        Ok(())
    }
}

fn write_line(formatter: &mut fmt::Formatter<'_>, line: &str) -> fmt::Result {
    for letter in escaped(line).chars() {
        match letter {
            '&' => formatter.write_str("&amp;")?,
            '<' => formatter.write_str("&lt;")?,
            '>' => formatter.write_str("&gt;")?,
            '"' => formatter.write_str("&quot;")?,
            '\'' => formatter.write_str("&#39;")?,
            '\u{fffe}' | '\u{ffff}' => formatter.write_str("\u{fffd}")?,
            other => write!(formatter, "{other}")?,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_nothing_that_xml_or_html_would_read_as_markup() {
        for (text, expected) in [
            (
                "<b onclick=\"x('&')\">",
                "&lt;b onclick=&quot;x(&#39;&amp;&#39;)&quot;&gt;",
            ),
            ("one\ntwo\r\u{0}", "one\ntwo\\r\\u{0}"),
            ("\u{ffff}\u{e9}", "\u{fffd}\u{e9}"),
        ] {
            assert_eq!(Safe(text).to_string(), expected);
        }
    }
}
