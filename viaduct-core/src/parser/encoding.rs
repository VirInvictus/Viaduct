// Copyright (c) 2026 Brandon LaRocque
// Licensed under the MIT License. See LICENSE in the project root for details.

//! Transcode XML feeds to UTF-8 before parsing.
//!
//! quick-xml is built without its `encoding` feature, so it treats every
//! document as UTF-8, and the parser skips text that fails to decode. A
//! feed declared `ISO-8859-1` (or windows-1252, or UTF-16) therefore lost
//! every title and body that held an accented letter: articles showed up
//! as "Untitled" with an empty body. NNW's parser honours the declared
//! encoding; this does the same by decoding to UTF-8 up front and
//! rewriting the declaration to match.

use std::borrow::Cow;

use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};

/// `data` as UTF-8. The encoding comes from a byte-order mark, then the
/// XML declaration's `encoding="…"`; bytes that declare nothing and aren't
/// valid UTF-8 are read as windows-1252 (a superset of Latin-1, the usual
/// culprit). Valid UTF-8 input is returned unchanged and uncopied.
pub fn xml_to_utf8(data: &[u8]) -> Cow<'_, [u8]> {
    if let Some((encoding, bom_len)) = Encoding::for_bom(data) {
        if encoding == UTF_8 {
            return Cow::Borrowed(&data[bom_len..]);
        }
        let (text, _) = encoding.decode_without_bom_handling(&data[bom_len..]);
        return Cow::Owned(relabel_declaration(&text).into_bytes());
    }
    let declared = declared_encoding(data).and_then(|label| Encoding::for_label(label.as_bytes()));
    let encoding = match declared {
        // A UTF-16 label without a BOM can't be ASCII-readable, so the
        // declaration we just read is wrong; trust the bytes instead.
        Some(e) if e == UTF_8 || e.name().starts_with("UTF-16") => None,
        Some(e) => Some(e),
        None if std::str::from_utf8(data).is_err() => Some(WINDOWS_1252),
        None => None,
    };
    match encoding {
        None => Cow::Borrowed(data),
        Some(encoding) => {
            let (text, _) = encoding.decode_without_bom_handling(data);
            Cow::Owned(relabel_declaration(&text).into_bytes())
        }
    }
}

/// The `encoding` pseudo-attribute of a leading `<?xml …?>` declaration.
fn declared_encoding(data: &[u8]) -> Option<String> {
    let head = &data[..data.len().min(512)];
    let head = String::from_utf8_lossy(head);
    let start = head.find("<?xml")?;
    let decl = &head[start..start + head[start..].find("?>")?];
    let at = decl.find("encoding")?;
    let rest = decl[at + "encoding".len()..]
        .trim_start()
        .strip_prefix('=')?
        .trim_start();
    let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let rest = &rest[1..];
    Some(rest[..rest.find(quote)?].trim().to_string())
}

/// Rewrite a leading declaration's encoding to UTF-8, now that it is.
fn relabel_declaration(text: &str) -> String {
    let Some(start) = text.find("<?xml") else {
        return text.to_string();
    };
    let Some(len) = text[start..].find("?>") else {
        return text.to_string();
    };
    let decl = &text[start..start + len];
    let Some(at) = decl.find("encoding") else {
        return text.to_string();
    };
    let after = &decl[at + "encoding".len()..];
    let Some(eq) = after.find('=') else {
        return text.to_string();
    };
    let value = after[eq + 1..].trim_start();
    let Some(quote) = value.chars().next().filter(|c| *c == '"' || *c == '\'') else {
        return text.to_string();
    };
    let Some(close) = value[1..].find(quote) else {
        return text.to_string();
    };
    let value_start =
        start + at + "encoding".len() + eq + 1 + (after[eq + 1..].len() - value.len());
    let value_end = value_start + 1 + close + 1;
    format!("{}\"UTF-8\"{}", &text[..value_start], &text[value_end..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin1_declaration_is_decoded_and_relabelled() {
        let mut data = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><rss><t>Caf".to_vec();
        data.push(0xE9); // é in Latin-1
        data.extend_from_slice(b"</t></rss>");
        let out = xml_to_utf8(&data);
        let text = std::str::from_utf8(&out).unwrap();
        assert!(text.contains("Café"), "{text}");
        assert!(text.contains("encoding=\"UTF-8\""), "{text}");
    }

    #[test]
    fn utf8_is_untouched_and_bom_is_stripped() {
        let data = "<?xml version='1.0' encoding='utf-8'?><a>é</a>".as_bytes();
        assert!(matches!(xml_to_utf8(data), Cow::Borrowed(_)));
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(data);
        assert_eq!(&*xml_to_utf8(&bom), data);
    }

    #[test]
    fn utf16_with_bom_is_decoded() {
        let text = "<?xml version=\"1.0\" encoding=\"UTF-16\"?><a>ü</a>";
        let mut data = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            data.extend_from_slice(&unit.to_le_bytes());
        }
        let out = xml_to_utf8(&data);
        assert_eq!(
            std::str::from_utf8(&out).unwrap(),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><a>ü</a>"
        );
    }

    #[test]
    fn undeclared_invalid_utf8_falls_back_to_windows_1252() {
        let data = b"<rss><t>na\xEFve \x93quote\x94</t></rss>";
        let out = xml_to_utf8(data);
        assert_eq!(
            std::str::from_utf8(&out).unwrap(),
            "<rss><t>naïve \u{201C}quote\u{201D}</t></rss>"
        );
    }
}
