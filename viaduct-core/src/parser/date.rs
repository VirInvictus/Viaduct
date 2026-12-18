// Copyright (c) 2002-2026 Brent Simmons, Ranchero Software
// Copyright (c) 2026 Brandon LaRocque
// Licensed under the MIT License. See LICENSE in the project root for details.

use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc};

/// Parse a date string. Returns None for empty input.
pub fn parse_date(date_string: &str) -> Option<DateTime<Utc>> {
    parse_date_bytes(date_string.as_bytes())
}

/// Parse a date from a byte slice — the hot path for the feed parsers.
pub fn parse_date_bytes(bytes: &[u8]) -> Option<DateTime<Utc>> {
    let count = bytes.len();
    if !(6..=150).contains(&count) {
        return None;
    }

    // Upstream's dispatcher returns the sniffed parser's result
    // directly (nil included): a pubDate-shaped string that fails
    // month/year validation stays nil rather than falling through to
    // W3C, which would confidently misread it as January 1970
    // (`46aa0e351`, #5469). The arrival-date fallback takes over.
    if looks_like_w3c_date(bytes) {
        return parse_w3c_date(bytes);
    }
    if looks_like_pub_date(bytes) {
        return parse_pub_date(bytes);
    }

    // Fallback: try W3C.
    parse_w3c_date(bytes)
}

// MARK: - Format sniffing

fn looks_like_pub_date(slice: &[u8]) -> bool {
    slice.iter().any(|&b| b == b' ' || b == b',')
}

fn looks_like_w3c_date(slice: &[u8]) -> bool {
    for i in 0..slice.len() {
        let b = slice[i];
        if b == b' ' || b == b'\r' || b == b'\n' || b == b'\t' {
            continue;
        }
        if slice.len() - i < 5 {
            return false;
        }
        let separator = slice[i + 4];
        return is_digit(slice[i])
            && is_digit(slice[i + 1])
            && is_digit(slice[i + 2])
            && is_digit(slice[i + 3])
            && (separator == b'-' || separator == b'/');
    }
    false
}

// MARK: - PubDate (RFC 822 / 2822)

/// Two-digit day cap for the month-first scan: a longer digit run after
/// the month is a year, not a day (`Nov 2026 …`), and that string has
/// no date here (upstream `ec7ea1713`'s `maxDayDigits` guard).
const MAX_DAY_DIGITS: usize = 2;

fn parse_pub_date(slice: &[u8]) -> Option<DateTime<Utc>> {
    let mut final_index = 0;

    // RFC 822 puts the day before the month (`Fri, 27 Nov 2026`), but
    // some feeds put the month first (`Nov 25, 2026`,
    // `Fri, Nov 27 2026 02:07:36 PM`) (NNW `46aa0e351`, #5469: those
    // strings used to fall through to January 1970, dating every new
    // article to the epoch and marking it read on arrival).
    let (parsed_month, parsed_day) =
        if let Some((leading_month, month_end)) = month_before_first_digit(slice) {
            let month = leading_month;
            let day = next_numeric_value(slice, month_end, 2, &mut final_index);
            (Some(month), day)
        } else {
            let day = next_numeric_value(slice, 0, 2, &mut final_index);
            let month = next_month_value(slice, final_index + 1, &mut final_index);
            (month, day)
        };

    let parsed_year = next_numeric_value(slice, final_index + 1, 4, &mut final_index);

    // A one- or two-digit number followed by `:` is the hour, so the
    // year is missing (`Nov 27 14:07:36`, `25 Nov 10:00`).
    let year_is_time = (parsed_year.unwrap_or(0)) < 100
        && final_index + 1 < slice.len()
        && slice[final_index + 1] == b':';

    // Without a month or a year this isn't a date we understand.
    // Returning None beats a confident wrong date such as January 1970:
    // the caller's arrival-date fallback takes over.
    let (Some(month), Some(mut year)) = (parsed_month, parsed_year.filter(|_| !year_is_time))
    else {
        return None;
    };
    if year < 100 {
        year += 2000;
    }
    let day = parsed_day.unwrap_or(1).max(1);

    let mut hour = next_numeric_value(slice, final_index + 1, 2, &mut final_index).unwrap_or(0);
    if hour < 0 {
        hour = 0;
    }

    let mut minute = next_numeric_value(slice, final_index + 1, 2, &mut final_index).unwrap_or(0);
    if minute < 0 {
        minute = 0;
    }

    let mut current_index = final_index + 1;
    let has_seconds = current_index < slice.len() && slice[current_index] == b':';
    let mut second = 0;
    if has_seconds {
        second = next_numeric_value(slice, current_index, 2, &mut final_index).unwrap_or(0);
    }

    current_index = final_index + 1;
    // AM/PM applies to the hour (upstream `parsedMeridiem`).
    if let Some((is_pm, meridiem_end)) = parsed_meridiem(slice, current_index) {
        if is_pm && hour < 12 {
            hour += 12;
        } else if !is_pm && hour == 12 {
            hour = 0;
        }
        current_index = meridiem_end;
    }

    // The zone usually follows a space, but a numeric offset may be
    // attached to the time (`00:00:00-0800`).
    let mut time_zone_offset = 0;
    if current_index < slice.len() {
        let b = slice[current_index];
        if b == b' ' || b == b'+' || b == b'-' {
            time_zone_offset = parsed_time_zone_offset(slice, current_index);
        }
    }

    date_with_components(
        year,
        month as u32,
        day as u32,
        hour as u32,
        minute as u32,
        second as u32,
        0,
        time_zone_offset,
    )
}

/// If the last word before the first digit is a month name and the day
/// is followed by the year (`Nov 25, 2026`, `Fri, Nov 27 2026`,
/// `Nov 25th, 2026`), returns that month and the index just past the
/// word (upstream `monthBeforeFirstDigit`).
///
/// Returns None for RFC 822 order (`Fri, 27 Nov 2026`), where a month
/// name follows the day. That also covers words before the day that
/// only look like a month, such as `mar` (Tuesday in French, Spanish,
/// and Italian) in `mar, 01 dic 2026`.
fn month_before_first_digit(slice: &[u8]) -> Option<(i32, usize)> {
    let mut word_start: Option<usize> = None;
    let mut word_end = 0usize;
    let mut i = 0usize;
    while i < slice.len() {
        let b = slice[i];
        if is_digit(b) {
            break;
        }
        if is_alpha(b) {
            if i == 0 || !is_alpha(slice[i - 1]) {
                word_start = Some(i);
            }
            word_end = i + 1;
        }
        i += 1;
    }
    let day_start = i;
    let month = word_start.and_then(|ws| {
        if i < slice.len() {
            month_of_word(slice, ws, word_end)
        } else {
            None
        }
    });
    let month = month?;

    // Skip the day, an ordinal suffix (`th`), and separators: the year
    // must come next.
    while i < slice.len() && is_digit(slice[i]) {
        i += 1;
    }
    // The digit run between the month and the year is the day: longer
    // than two digits means it was a year (`Nov 2026 10:00`), and that
    // string has no date here (upstream `ec7ea1713`).
    if i - day_start > MAX_DAY_DIGITS {
        return None;
    }
    while i < slice.len() && is_alpha(slice[i]) {
        i += 1;
    }
    while i < slice.len() && !is_alpha(slice[i]) && !is_digit(slice[i]) {
        i += 1;
    }
    if i >= slice.len() || !is_digit(slice[i]) {
        return None;
    }

    Some((month, word_end))
}

/// Month number (1-12) if the word in `start..<end` has at least three
/// letters and starts with a month abbreviation (`Nov`, `November`);
/// otherwise None (upstream `monthOfWord`).
fn month_of_word(slice: &[u8], start: usize, end: usize) -> Option<i32> {
    if end - start < 3 {
        return None;
    }
    let mut packed: u64 = 0;
    for j in 0..3 {
        packed |= ((slice[start + j] | 0x20) as u64) << (j * 8);
    }
    for (index, month) in [
        b"jan", b"feb", b"mar", b"apr", b"may", b"jun", b"jul", b"aug", b"sep", b"oct", b"nov",
        b"dec",
    ]
    .iter()
    .enumerate()
    {
        if packed == pack_ascii(*month) {
            return Some(index as i32 + 1);
        }
    }
    None
}

/// Reads `AM` or `PM` (any case, optionally after spaces) at
/// `starting_index`. Returns None if absent, or if the letters start a
/// longer word such as the `AMT` time zone (upstream `parsedMeridiem`).
fn parsed_meridiem(slice: &[u8], starting_index: usize) -> Option<(bool, usize)> {
    let mut i = starting_index;
    while i < slice.len() && slice[i] == b' ' {
        i += 1;
    }
    if i + 1 >= slice.len() || slice[i + 1] | 0x20 != b'm' {
        return None;
    }
    let first = slice[i] | 0x20;
    if first != b'a' && first != b'p' {
        return None;
    }
    let end_index = i + 2;
    if end_index < slice.len() && is_alpha(slice[end_index]) {
        return None;
    }
    Some((first == b'p', end_index))
}

// MARK: - W3C / ISO 8601

fn parse_w3c_date(slice: &[u8]) -> Option<DateTime<Utc>> {
    let mut final_index = 0;

    let year = next_numeric_value(slice, 0, 4, &mut final_index).unwrap_or(1970);
    let month = next_numeric_value(slice, final_index + 1, 2, &mut final_index).unwrap_or(1);
    let day = next_numeric_value(slice, final_index + 1, 2, &mut final_index).unwrap_or(1);
    let hour = next_numeric_value(slice, final_index + 1, 2, &mut final_index).unwrap_or(0);
    let minute = next_numeric_value(slice, final_index + 1, 2, &mut final_index).unwrap_or(0);
    let second = next_numeric_value(slice, final_index + 1, 2, &mut final_index).unwrap_or(0);

    let mut current_index = final_index + 1;
    let mut milliseconds = 0;
    let has_milliseconds = current_index < slice.len() && slice[current_index] == b'.';
    if has_milliseconds {
        milliseconds = next_numeric_value(slice, current_index, 3, &mut final_index).unwrap_or(0);
        current_index = final_index + 1;
        while current_index < slice.len() && is_digit(slice[current_index]) {
            current_index += 1;
        }
    } else {
        // even if it didn't have ms, advance
        current_index = final_index + 1;
    }

    let time_zone_offset = parsed_time_zone_offset(slice, current_index);

    date_with_components(
        year,
        month as u32,
        day as u32,
        hour as u32,
        minute as u32,
        second as u32,
        milliseconds as u32,
        time_zone_offset,
    )
}

// MARK: - Components → Date

#[allow(clippy::too_many_arguments)]
fn date_with_components(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    milliseconds: u32,
    time_zone_offset: i32,
) -> Option<DateTime<Utc>> {
    // We're instructed to use chrono
    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    let time = NaiveTime::from_hms_milli_opt(hour, minute, second, milliseconds)?;
    let naive_dt = date.and_time(time);

    let offset = FixedOffset::east_opt(time_zone_offset)?;
    let dt_with_offset = offset.from_local_datetime(&naive_dt).single()?;
    Some(dt_with_offset.with_timezone(&Utc))
}

// MARK: - Numeric and alphabetic scanning

#[inline(always)]
fn is_digit(b: u8) -> bool {
    b.is_ascii_digit()
}

#[inline(always)]
fn is_alpha(b: u8) -> bool {
    b.is_ascii_alphabetic()
}

fn next_numeric_value(
    slice: &[u8],
    starting_index: usize,
    max_digits: usize,
    final_index: &mut usize,
) -> Option<i32> {
    let limit = if max_digits > 4 { 4 } else { max_digits };
    let end = slice.len();
    let mut i = starting_index;

    while i < end {
        if is_digit(slice[i]) {
            break;
        }
        *final_index = i;
        i += 1;
    }
    if i >= end {
        return None;
    }

    let mut value = 0;
    let mut digits_read = 0;
    while i < end {
        let b = slice[i];
        if !is_digit(b) {
            break;
        }
        value = value * 10 + (b - b'0') as i32;
        digits_read += 1;
        *final_index = i;
        i += 1;
        if digits_read >= limit {
            break;
        }
    }
    Some(value)
}

fn next_month_value(slice: &[u8], starting_index: usize, final_index: &mut usize) -> Option<i32> {
    let mut packed: u32 = 0;
    let mut chars_read = 0;

    let mut i = starting_index;
    while i < slice.len() {
        *final_index = i;
        let b = slice[i];
        if !is_alpha(b) {
            if chars_read == 0 {
                i += 1;
                continue;
            }
            break;
        }

        if chars_read == 0 {
            match b | 0x20 {
                b'f' => return Some(2),
                b's' => return Some(9),
                b'o' => return Some(10),
                b'n' => return Some(11),
                b'd' => return Some(12),
                _ => {}
            }
        }

        packed |= ((b | 0x20) as u32) << (chars_read * 8);
        chars_read += 1;
        if chars_read >= 3 {
            break;
        }
        i += 1;
    }

    if chars_read < 2 {
        return None;
    }

    let c0 = (packed & 0xFF) as u8;
    let c1 = ((packed >> 8) & 0xFF) as u8;
    let c2 = ((packed >> 16) & 0xFF) as u8;

    match c0 {
        b'j' => {
            if c1 == b'a' {
                return Some(1);
            }
            if c1 == b'u' {
                if chars_read >= 3 && c2 == b'n' {
                    return Some(6);
                }
                return Some(7);
            }
            Some(1)
        }
        b'm' => {
            if chars_read >= 3 && c2 == b'y' {
                return Some(5);
            }
            Some(3)
        }
        b'a' => {
            if c1 == b'u' {
                return Some(8);
            }
            Some(4)
        }
        _ => Some(1),
    }
}

// MARK: - Time zones

fn parsed_time_zone_offset(slice: &[u8], starting_index: usize) -> i32 {
    // `GMT`/`UTC` followed by a numeric offset (`GMT-0800`, JavaScript
    // date strings) reads the offset (NNW `f07651132`); bare GMT/UTC is
    // still zero. The pre-check leaves the mixed alpha/digit packing
    // below untouched, so every other zone keeps its exact current
    // behavior.
    let mut probe = starting_index;
    while probe < slice.len() && (slice[probe] == b' ' || slice[probe] == b':') {
        probe += 1;
    }
    let word_start = probe;
    while probe < slice.len() && is_alpha(slice[probe]) {
        probe += 1;
    }
    if probe > word_start {
        let packed = pack_ascii(&slice[word_start..probe]);
        if packed == pack_ascii(b"gmt") || packed == pack_ascii(b"utc") {
            while probe < slice.len() && (slice[probe] == b' ' || slice[probe] == b':') {
                probe += 1;
            }
            if probe < slice.len() && (slice[probe] == b'+' || slice[probe] == b'-') {
                return parse_numeric_time_zone_offset(slice, probe);
            }
            return 0;
        }
    }

    let mut packed: u64 = 0;
    let mut chars_read = 0;
    let mut has_alpha = false;
    let mut first_byte: u8 = 0;

    let mut i = starting_index;
    while i < slice.len() && chars_read < 5 {
        let b = slice[i];
        if b == b':' || b == b' ' {
            i += 1;
            continue;
        }
        if is_digit(b) || is_alpha(b) || b == b'+' || b == b'-' {
            let lower = b | 0x20;
            if chars_read == 0 {
                first_byte = lower;
            }
            if is_alpha(b) {
                has_alpha = true;
            }
            packed |= (lower as u64) << (chars_read * 8);
            chars_read += 1;
        }
        i += 1;
    }

    if chars_read == 0 {
        return 0;
    }
    if first_byte == b'z' {
        return 0;
    }

    if has_alpha {
        if packed == pack_ascii(b"gmt") || packed == pack_ascii(b"utc") {
            return 0;
        }
        return time_zone_offsets(packed).unwrap_or(0);
    }

    offset_for_signed_numeric_offset(packed, chars_read)
}

/// Packs the signed numeric offset starting at `starting_index`
/// (`-0800`, `+5:00`, skipping spaces and colons, five bytes max) and
/// returns its seconds. Upstream `parseNumericTimeZoneOffset`'s helper
/// for the `GMT-0800` shape.
fn parse_numeric_time_zone_offset(slice: &[u8], starting_index: usize) -> i32 {
    let mut packed: u64 = 0;
    let mut chars_read = 0usize;
    let mut i = starting_index;
    while i < slice.len() && chars_read < 5 {
        let b = slice[i];
        if b == b':' || b == b' ' {
            i += 1;
            continue;
        }
        if is_digit(b) || b == b'+' || b == b'-' {
            packed |= ((b | 0x20) as u64) << (chars_read * 8);
            chars_read += 1;
        } else {
            break;
        }
        i += 1;
    }
    offset_for_signed_numeric_offset(packed, chars_read)
}

fn offset_for_signed_numeric_offset(packed: u64, chars_read: usize) -> i32 {
    if chars_read == 0 {
        return 0;
    }
    let first = (packed & 0xFF) as u8;
    let is_plus = first == b'+';

    let digit = |pos: usize| -> Option<i32> {
        if pos < chars_read {
            let b = ((packed >> (pos * 8)) & 0xFF) as u8;
            if is_digit(b) {
                return Some((b - b'0') as i32);
            }
        }
        None
    };

    let mut hours = 0;
    if let (Some(d1), Some(d2)) = (digit(1), digit(2)) {
        hours = d1 * 10 + d2;
    } else if let Some(d1) = digit(1) {
        hours = d1;
    }

    let mut minutes = 0;
    if let (Some(d3), Some(d4)) = (digit(3), digit(4)) {
        minutes = d3 * 10 + d4;
    } else if let Some(d3) = digit(3) {
        minutes = d3;
    }

    if hours == 0 && minutes == 0 {
        return 0;
    }
    let seconds = hours * 3600 + minutes * 60;
    if is_plus { seconds } else { -seconds }
}

fn pack_ascii(s: &[u8]) -> u64 {
    let mut result: u64 = 0;
    let count = std::cmp::min(s.len(), 8);
    for (i, &b) in s.iter().enumerate().take(count) {
        result |= ((b | 0x20) as u64) << (i * 8);
    }
    result
}

#[inline(always)]
fn offset(hours: i32, minutes: i32) -> i32 {
    if hours < 0 {
        hours * 3600 - minutes * 60
    } else {
        hours * 3600 + minutes * 60
    }
}

fn time_zone_offsets(packed: u64) -> Option<i32> {
    // Switch on packed ascii representation.
    match packed {
        p if p == pack_ascii(b"pdt") => Some(offset(-7, 0)),
        p if p == pack_ascii(b"pst") => Some(offset(-8, 0)),
        p if p == pack_ascii(b"est") => Some(offset(-5, 0)),
        p if p == pack_ascii(b"edt") => Some(offset(-4, 0)),
        p if p == pack_ascii(b"mdt") => Some(offset(-6, 0)),
        p if p == pack_ascii(b"mst") => Some(offset(-7, 0)),
        p if p == pack_ascii(b"cst") => Some(offset(-6, 0)),
        p if p == pack_ascii(b"cdt") => Some(offset(-5, 0)),
        p if p == pack_ascii(b"act") => Some(offset(-8, 0)),
        p if p == pack_ascii(b"aft") => Some(offset(4, 30)),
        p if p == pack_ascii(b"amt") => Some(offset(4, 0)),
        p if p == pack_ascii(b"art") => Some(offset(-3, 0)),
        p if p == pack_ascii(b"ast") => Some(offset(3, 0)),
        p if p == pack_ascii(b"azt") => Some(offset(4, 0)),
        p if p == pack_ascii(b"bit") => Some(offset(-12, 0)),
        p if p == pack_ascii(b"bdt") => Some(offset(8, 0)),
        p if p == pack_ascii(b"acst") => Some(offset(9, 30)),
        p if p == pack_ascii(b"aest") => Some(offset(10, 0)),
        p if p == pack_ascii(b"akst") => Some(offset(-9, 0)),
        p if p == pack_ascii(b"amst") => Some(offset(5, 0)),
        p if p == pack_ascii(b"awst") => Some(offset(8, 0)),
        p if p == pack_ascii(b"azost") => Some(offset(-1, 0)),
        p if p == pack_ascii(b"biot") => Some(offset(6, 0)),
        p if p == pack_ascii(b"brt") => Some(offset(-3, 0)),
        p if p == pack_ascii(b"bst") => Some(offset(6, 0)),
        p if p == pack_ascii(b"btt") => Some(offset(6, 0)),
        p if p == pack_ascii(b"cat") => Some(offset(2, 0)),
        p if p == pack_ascii(b"cct") => Some(offset(6, 30)),
        p if p == pack_ascii(b"cet") => Some(offset(1, 0)),
        p if p == pack_ascii(b"cest") => Some(offset(2, 0)),
        p if p == pack_ascii(b"chast") => Some(offset(12, 45)),
        p if p == pack_ascii(b"chst") => Some(offset(10, 0)),
        p if p == pack_ascii(b"cist") => Some(offset(-8, 0)),
        p if p == pack_ascii(b"ckt") => Some(offset(-10, 0)),
        p if p == pack_ascii(b"clt") => Some(offset(-4, 0)),
        p if p == pack_ascii(b"clst") => Some(offset(-3, 0)),
        p if p == pack_ascii(b"cot") => Some(offset(-5, 0)),
        p if p == pack_ascii(b"cost") => Some(offset(-4, 0)),
        p if p == pack_ascii(b"cvt") => Some(offset(-1, 0)),
        p if p == pack_ascii(b"cxt") => Some(offset(7, 0)),
        p if p == pack_ascii(b"east") => Some(offset(-6, 0)),
        p if p == pack_ascii(b"eat") => Some(offset(3, 0)),
        p if p == pack_ascii(b"ect") => Some(offset(-4, 0)),
        p if p == pack_ascii(b"eest") => Some(offset(3, 0)),
        p if p == pack_ascii(b"eet") => Some(offset(2, 0)),
        p if p == pack_ascii(b"fjt") => Some(offset(12, 0)),
        p if p == pack_ascii(b"fkst") => Some(offset(-4, 0)),
        p if p == pack_ascii(b"galt") => Some(offset(-6, 0)),
        p if p == pack_ascii(b"get") => Some(offset(4, 0)),
        p if p == pack_ascii(b"gft") => Some(offset(-3, 0)),
        p if p == pack_ascii(b"gilt") => Some(offset(7, 0)),
        p if p == pack_ascii(b"git") => Some(offset(-9, 0)),
        p if p == pack_ascii(b"gst") => Some(offset(-2, 0)),
        p if p == pack_ascii(b"gyt") => Some(offset(-4, 0)),
        p if p == pack_ascii(b"hast") => Some(offset(-10, 0)),
        p if p == pack_ascii(b"hkt") => Some(offset(8, 0)),
        p if p == pack_ascii(b"hmt") => Some(offset(5, 0)),
        p if p == pack_ascii(b"irkt") => Some(offset(8, 0)),
        p if p == pack_ascii(b"irst") => Some(offset(3, 30)),
        p if p == pack_ascii(b"ist") => Some(offset(2, 0)),
        p if p == pack_ascii(b"jst") => Some(offset(9, 0)),
        p if p == pack_ascii(b"krat") => Some(offset(7, 0)),
        p if p == pack_ascii(b"kst") => Some(offset(9, 0)),
        p if p == pack_ascii(b"lhst") => Some(offset(10, 30)),
        p if p == pack_ascii(b"lint") => Some(offset(14, 0)),
        p if p == pack_ascii(b"magt") => Some(offset(11, 0)),
        p if p == pack_ascii(b"mit") => Some(offset(-9, 30)),
        p if p == pack_ascii(b"msk") => Some(offset(3, 0)),
        p if p == pack_ascii(b"mut") => Some(offset(4, 0)),
        p if p == pack_ascii(b"ndt") => Some(offset(-2, 30)),
        p if p == pack_ascii(b"nft") => Some(offset(11, 30)),
        p if p == pack_ascii(b"npt") => Some(offset(5, 45)),
        p if p == pack_ascii(b"nt") => Some(offset(-3, 30)),
        p if p == pack_ascii(b"omst") => Some(offset(6, 0)),
        p if p == pack_ascii(b"pett") => Some(offset(12, 0)),
        p if p == pack_ascii(b"phot") => Some(offset(13, 0)),
        p if p == pack_ascii(b"pkt") => Some(offset(5, 0)),
        p if p == pack_ascii(b"ret") => Some(offset(4, 0)),
        p if p == pack_ascii(b"samt") => Some(offset(4, 0)),
        p if p == pack_ascii(b"sast") => Some(offset(2, 0)),
        p if p == pack_ascii(b"sbt") => Some(offset(11, 0)),
        p if p == pack_ascii(b"sct") => Some(offset(4, 0)),
        p if p == pack_ascii(b"slt") => Some(offset(5, 30)),
        p if p == pack_ascii(b"sst") => Some(offset(8, 0)),
        p if p == pack_ascii(b"taht") => Some(offset(-10, 0)),
        p if p == pack_ascii(b"tha") => Some(offset(7, 0)),
        p if p == pack_ascii(b"uyt") => Some(offset(-3, 0)),
        p if p == pack_ascii(b"uyst") => Some(offset(-2, 0)),
        p if p == pack_ascii(b"vet") => Some(offset(-4, 30)),
        p if p == pack_ascii(b"vlat") => Some(offset(10, 0)),
        p if p == pack_ascii(b"wat") => Some(offset(1, 0)),
        p if p == pack_ascii(b"wet") => Some(offset(0, 0)),
        p if p == pack_ascii(b"west") => Some(offset(1, 0)),
        p if p == pack_ascii(b"yakt") => Some(offset(9, 0)),
        p if p == pack_ascii(b"yekt") => Some(offset(5, 0)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_w3c() {
        let parsed = parse_date("2020-01-10T14:33:00Z").unwrap();
        assert_eq!(parsed.to_rfc3339(), "2020-01-10T14:33:00+00:00");
    }

    #[test]
    fn test_parse_pubdate() {
        let parsed = parse_date("Fri, 28 May 2010 21:03:38 GMT").unwrap();
        assert_eq!(parsed.to_rfc3339(), "2010-05-28T21:03:38+00:00");
    }

    /// Port of upstream's `pubDateMonthBeforeDay` tests (`46aa0e351`,
    /// #5469): month-first pubDates with AM/PM and attached offsets.
    #[test]
    fn pub_date_month_first_forms() {
        // CrowdStrike Blog: month first, offset attached to the time.
        assert_eq!(
            parse_date("Nov 25, 2026 00:00:00-0800")
                .unwrap()
                .to_rfc3339(),
            "2026-11-25T08:00:00+00:00"
        );
        // NBC New York: weekday, month first, 12-hour time, no zone.
        assert_eq!(
            parse_date("Fri, Nov 27 2026 02:07:36 PM")
                .unwrap()
                .to_rfc3339(),
            "2026-11-27T14:07:36+00:00"
        );
        // Aero-News Network: comma attached to the year, AM/PM attached.
        assert_eq!(
            parse_date("Wed, Oct 07,2026 08:06:32PM")
                .unwrap()
                .to_rfc3339(),
            "2026-10-07T20:06:32+00:00"
        );
        assert_eq!(
            parse_date("Nov 25, 2026").unwrap().to_rfc3339(),
            "2026-11-25T00:00:00+00:00"
        );
        assert_eq!(
            parse_date("November 25, 2026 10:30 AM EST")
                .unwrap()
                .to_rfc3339(),
            "2026-11-25T15:30:00+00:00"
        );
        assert_eq!(
            parse_date("Nov 25th, 2026").unwrap().to_rfc3339(),
            "2026-11-25T00:00:00+00:00"
        );
        assert_eq!(
            parse_date("Friday, November 27, 2026 2:07 PM")
                .unwrap()
                .to_rfc3339(),
            "2026-11-27T14:07:00+00:00"
        );
        assert_eq!(
            parse_date("\n  Fri, Nov 27 2026 02:07:36 PM\n")
                .unwrap()
                .to_rfc3339(),
            "2026-11-27T14:07:36+00:00"
        );
    }

    #[test]
    fn pub_date_attached_offsets() {
        let expected = "2026-11-25T08:00:00+00:00";
        assert_eq!(
            parse_date("Nov 25, 2026 00:00:00-0800")
                .unwrap()
                .to_rfc3339(),
            expected
        );
        assert_eq!(
            parse_date("Nov 25, 2026 00:00:00-08:00")
                .unwrap()
                .to_rfc3339(),
            expected
        );
        assert_eq!(
            parse_date("Nov 25, 2026 00:00-0800").unwrap().to_rfc3339(),
            expected
        );
        assert_eq!(
            parse_date("Nov 25, 2026 12:00:00 AM-0800")
                .unwrap()
                .to_rfc3339(),
            expected
        );
        assert_eq!(
            parse_date("25 Nov 2026 10:00:00+0200")
                .unwrap()
                .to_rfc3339(),
            expected
        );
    }

    /// Port of upstream's `weekdayThatLooksLikeMonthStaysDayFirst`:
    /// `mar` (Tuesday in French, Spanish, Italian) is not March, and an
    /// RFC 822 comment naming a month doesn't override the real one.
    #[test]
    fn weekday_that_looks_like_month_stays_day_first() {
        assert_eq!(
            parse_date("mar, 24 nov 2026 10:00:00 +0100")
                .unwrap()
                .to_rfc3339(),
            "2026-11-24T09:00:00+00:00"
        );
        assert_eq!(
            parse_date("Mar, 13 Jan 2026 10:00:00 GMT")
                .unwrap()
                .to_rfc3339(),
            "2026-01-13T10:00:00+00:00"
        );
        assert_eq!(
            parse_date("mardi 24 novembre 2026").unwrap().to_rfc3339(),
            "2026-11-24T00:00:00+00:00"
        );
        assert_eq!(
            parse_date("mar, 01 dic 2026 10:00:00 GMT")
                .unwrap()
                .to_rfc3339(),
            "2026-12-01T10:00:00+00:00"
        );
        assert_eq!(
            parse_date("mar, 03 f\u{e9}vr. 2026 10:00:00 GMT")
                .unwrap()
                .to_rfc3339(),
            "2026-02-03T10:00:00+00:00"
        );
        assert_eq!(
            parse_date("Fri, (March) 27 Nov 2026 10:00:00 GMT")
                .unwrap()
                .to_rfc3339(),
            "2026-11-27T10:00:00+00:00"
        );
    }

    #[test]
    fn pub_date_twelve_hour_clock() {
        assert_eq!(
            parse_date("27 Nov 2026 12:00:00 AM GMT")
                .unwrap()
                .to_rfc3339(),
            "2026-11-27T00:00:00+00:00"
        );
        assert_eq!(
            parse_date("27 Nov 2026 12:00:00 PM GMT")
                .unwrap()
                .to_rfc3339(),
            "2026-11-27T12:00:00+00:00"
        );
        assert_eq!(
            parse_date("27 Nov 2026 12:30 am").unwrap().to_rfc3339(),
            "2026-11-27T00:30:00+00:00"
        );
        assert_eq!(
            parse_date("27 Nov 2026 11:59:59 PM").unwrap().to_rfc3339(),
            "2026-11-27T23:59:59+00:00"
        );
        assert_eq!(
            parse_date("27 Nov 2026 01:15:00 pm +0100")
                .unwrap()
                .to_rfc3339(),
            "2026-11-27T12:15:00+00:00"
        );
        // Already a 24-hour time: PM doesn't add another 12 hours.
        assert_eq!(
            parse_date("27 Nov 2026 14:07:36 PM").unwrap().to_rfc3339(),
            "2026-11-27T14:07:36+00:00"
        );
    }

    /// Port of upstream's `timeZoneStartingWithAMIsNotMeridiem`: AMT
    /// (UTC+4) and AMST (UTC+5) must not be read as "AM".
    #[test]
    fn time_zone_starting_with_am_is_not_meridiem() {
        assert_eq!(
            parse_date("27 Nov 2026 10:00:00 AMT").unwrap().to_rfc3339(),
            "2026-11-27T06:00:00+00:00"
        );
        assert_eq!(
            parse_date("27 Nov 2026 10:00:00 AMST")
                .unwrap()
                .to_rfc3339(),
            "2026-11-27T05:00:00+00:00"
        );
    }

    /// Port of upstream's `pubDateWithoutYearReturnsNil` +
    /// `fourDigitYearFollowedByColon` + `garbageInputReturnsNil`:
    /// monthless or yearless strings return None so the arrival-date
    /// fallback takes over, instead of a confident January 1970.
    #[test]
    fn pub_date_without_year_or_month_returns_none() {
        assert_eq!(parse_date("27 Nov"), None);
        assert_eq!(parse_date("Nov 25"), None);
        assert_eq!(parse_date("Fri, Nov 27"), None);
        // The hour isn't taken as a two-digit year.
        assert_eq!(parse_date("Nov 27 12:00:00 GMT"), None);
        assert_eq!(parse_date("Nov 25 10:00 AM"), None);
        assert_eq!(parse_date("25 Nov 10:00"), None);
        assert_eq!(parse_date("Fri Nov 27 14:07:36 PST 2026"), None);
        assert_eq!(parse_date("Fri, Nov 2026"), None);
        // A four-digit number before `:` is still the year.
        assert_eq!(
            parse_date("28 May 2010:21:03:38 GMT").unwrap().to_rfc3339(),
            "2010-05-28T21:03:38+00:00"
        );
        // No month or year at all: None, not epoch (#5469).
        assert_eq!(parse_date("the quick brown fox jumped over"), None);
    }

    /// NNW `f07651132`: a numeric offset after GMT/UTC reads
    /// (`GMT-0800`, JavaScript date strings); bare GMT/UTC stays zero.
    #[test]
    fn gmt_and_utc_read_attached_numeric_offsets() {
        assert_eq!(
            parse_date("Mon, 01 Dec 2026 00:00:00 GMT-0800")
                .unwrap()
                .to_rfc3339(),
            "2026-12-01T08:00:00+00:00"
        );
        assert_eq!(
            parse_date("Mon, 01 Dec 2026 00:00:00 GMT+0530")
                .unwrap()
                .to_rfc3339(),
            "2026-11-30T18:30:00+00:00"
        );
        assert_eq!(
            parse_date("Mon, 01 Dec 2026 00:00:00 UTC+0200")
                .unwrap()
                .to_rfc3339(),
            "2026-11-30T22:00:00+00:00"
        );
        assert_eq!(
            parse_date("Mon, 01 Dec 2026 00:00:00 GMT")
                .unwrap()
                .to_rfc3339(),
            "2026-12-01T00:00:00+00:00"
        );
    }
}
