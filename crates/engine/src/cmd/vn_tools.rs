//! Tools for Vietnamese office documents: an amount written out in words (đọc số thành chữ), a
//! totals row for a table (dòng tổng cộng), and text typed in the old TCVN3 (`.VnTime`) and VNI
//! fonts turned into Unicode.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;
use wordcraft_doc::props::{Align, CharProps};
use wordcraft_doc::{Document, InlineObject, Paragraph, Path, Pos, StoryRef, Table};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("insert.amountInWords", "Đọc số thành chữ", "Insert › Text", amount_in_words).params(
            r#"{"number"?: string|integer (default: the selected number, else the one at the caret), "unit"?: string (default "đồng"; "" for none), "mode"?: "after|replace|text" (default after: "… (Bằng chữ: … đồng)"; text only returns it), "exact"?: bool (adds "chẵn")}"#,
        ),
        CommandSpec::new("table.totals", "Dòng tổng cộng", "Table Layout › Data", totals)
            .params(r#"{"label"?: string (default "Tổng cộng")} — a last row with a SUM formula under each column of numbers"#)
            .when(|s| s.sel.focus.path.cell().is_none().then_some("the cursor isn't in a table")),
        CommandSpec::new("tools.toUnicode", "Chuyển mã về Unicode", "Review › Language", to_unicode).params(
            r#"{} — text in TCVN3 (.Vn…) and VNI (VNI-…) fonts becomes Unicode in Times New Roman or Arial, and decomposed Vietnamese letters become single characters, in the whole document"#,
        ),
    ]
}

// ---- Numbers in words ----

const DIGITS: [&str; 10] = ["không", "một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín"];
/// Most digits of a whole part read out (below a tỷ tỷ).
const MAX_DIGITS: usize = 18;

/// A number as written, `(negative, whole digits, decimals)`. A point or comma groups thousands
/// where groups of three digits follow it, and marks the decimals otherwise; with both, the last
/// one marks the decimals. `None` for anything else.
fn read_number(text: &str) -> Option<(bool, String, String)> {
    let t = text.trim();
    let t = t.trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace() || matches!(c, '₫' | '$' | '€' | '.' | ',' | ';' | ':' | ')'));
    let t = t.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '₫' | '$' | '€' | '('));
    let (negative, t) = match t.strip_prefix(['-', '\u{2212}']) {
        Some(rest) => (true, rest.trim_start()),
        None => (false, t),
    };
    let t: String = t.chars().filter(|c| !matches!(c, '\u{a0}' | '\u{202f}' | ' ')).collect();
    if !t.starts_with(|c: char| c.is_ascii_digit()) || !t.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',')) {
        return None;
    }
    let grouped = |s: &str, sep: char| {
        let mut parts = s.split(sep);
        let first = parts.next().unwrap_or("");
        (1..=3).contains(&first.len()) && !first.starts_with('0') && parts.all(|g| g.len() == 3)
    };
    let (whole, decimals) = match (t.rfind('.'), t.rfind(',')) {
        (None, None) => (t.clone(), String::new()),
        (Some(a), Some(b)) => {
            let (at, sep) = if a > b { (a, ',') } else { (b, '.') };
            let (whole, dec) = (t.get(..at)?, t.get(at + 1..)?);
            if !grouped(whole, sep) {
                return None;
            }
            (whole.replace(sep, ""), dec.to_string())
        }
        (at, other) => {
            let (at, sep) = (at.or(other)?, if at.is_some() { '.' } else { ',' });
            if grouped(&t, sep) { (t.replace(sep, ""), String::new()) } else { (t.get(..at)?.to_string(), t.get(at + 1..)?.to_string()) }
        }
    };
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if !digits(&whole) || !digits(&decimals) {
        return None;
    }
    let whole = whole.trim_start_matches('0').to_string();
    Some((negative, whole, decimals.trim_end_matches('0').to_string()))
}

/// Three digits in words. `lead` is false for the number's first group, which leaves out leading
/// zeros ("năm" for 005); later groups read them ("không trăm linh năm").
fn read_group(group: u32, lead: bool) -> Vec<&'static str> {
    let word = |d: u32| DIGITS.get(d as usize).copied().unwrap_or("");
    let (h, t, u) = (group / 100 % 10, group / 10 % 10, group % 10);
    let mut out = Vec::new();
    if lead || h > 0 {
        out.extend([word(h), "trăm"]);
    }
    match t {
        0 if u > 0 && !out.is_empty() => out.push("linh"),
        0 => {}
        1 => out.push("mười"),
        _ => out.extend([word(t), "mươi"]),
    }
    match (t, u) {
        (_, 0) => {}
        (2.., 1) => out.push("mốt"),
        (2.., 4) => out.push("tư"),
        (1.., 5) => out.push("lăm"),
        _ => out.push(word(u)),
    }
    out
}

/// A whole number's digits in words, lowercase.
fn whole_in_words(digits: &str) -> String {
    if digits.is_empty() {
        return DIGITS[0].into();
    }
    let bytes = digits.as_bytes();
    let groups: Vec<u32> = bytes.rchunks(3).map(|g| g.iter().fold(0, |n, d| n * 10 + u32::from(d.saturating_sub(b'0')))).collect();
    let mut out: Vec<&str> = Vec::new();
    for (i, g) in groups.iter().enumerate().rev() {
        if *g > 0 {
            out.extend(read_group(*g, i + 1 < groups.len()));
            match i % 3 {
                1 => out.push("nghìn"),
                2 => out.push("triệu"),
                _ => {}
            }
        }
        // Every third group is a tỷ of what stands before it: "một nghìn tỷ", "hai triệu tỷ".
        if i % 3 == 0 && i > 0 && groups.iter().skip(i).take(3).any(|g| *g > 0) {
            out.extend(std::iter::repeat_n("tỷ", i / 3));
        }
    }
    out.join(" ")
}

/// `text` (a number as Vietnamese or English writes it) in Vietnamese words, first letter capital:
/// `1.250.000` with the unit `đồng` is "Một triệu hai trăm năm mươi nghìn đồng".
pub fn number_in_words(text: &str, unit: &str) -> Option<String> {
    let (negative, whole, decimals) = read_number(text)?;
    if whole.len() > MAX_DIGITS || decimals.len() > 6 {
        return None;
    }
    let mut words = whole_in_words(&whole);
    if !decimals.is_empty() {
        words.push_str(" phẩy ");
        let value = decimals.trim_start_matches('0');
        // `,5` is "năm", `,25` "hai mươi lăm", `,05` "không năm"; longer ones digit by digit.
        if decimals.len() <= 2 && value.len() == decimals.len() {
            words.push_str(&whole_in_words(value));
        } else {
            let each: Vec<&str> = decimals.bytes().filter_map(|b| DIGITS.get(usize::from(b.saturating_sub(b'0'))).copied()).collect();
            words.push_str(&each.join(" "));
        }
    }
    if negative && (!whole.is_empty() || !decimals.is_empty()) {
        words.insert_str(0, "âm ");
    }
    if !unit.is_empty() {
        words.push(' ');
        words.push_str(unit);
    }
    let mut chars = words.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// The number touching the caret, as a range of its paragraph.
fn number_at(text: &str, off: usize) -> Option<std::ops::Range<usize>> {
    let part = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',');
    let before = text.get(..off)?;
    // A space, or `đồng` typed after the number, doesn't come between it and the caret.
    let tail = before.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, 'đ' | 'Đ' | '₫'));
    let anchor = if before.ends_with(part) || text.get(off..)?.starts_with(part) { off } else { tail.len() };
    let from = text.get(..anchor)?.trim_end_matches(part).len();
    let to = anchor + text.get(anchor..)?.chars().take_while(|c| part(*c)).map(char::len_utf8).sum::<usize>();
    let slice = text.get(from..to)?;
    let from = from + (slice.len() - slice.trim_start_matches(['.', ',']).len());
    let to = from + text.get(from..to)?.trim_end_matches(['.', ',']).len();
    (to > from).then_some(from..to)
}

fn amount_in_words(s: &mut Session, v: &Value) -> CmdResult {
    let mode = p::str(v, "mode").unwrap_or("after");
    if !matches!(mode, "after" | "replace" | "text") {
        return Err(CmdError::Params(format!("unknown mode `{mode}` (after, replace or text)")));
    }
    let unit: String = p::str(v, "unit").unwrap_or("đồng").chars().filter(|c| !c.is_control()).take(40).collect();
    let (a, b) = s.sel.ordered();
    let mut range = None;
    let source = match v.get("number") {
        Some(Value::String(t)) => t.chars().take(100).collect::<String>(),
        Some(Value::Number(n)) if n.is_i64() || n.is_u64() => n.to_string(),
        Some(_) => return Err(CmdError::Params("`number` must be a whole number or text".into())),
        None => {
            if a.story != b.story || a.path != b.path {
                return Err(CmdError::Failed("select one number".into()));
            }
            let para = s.doc.para_at(&a).ok_or_else(|| CmdError::Failed("select a number".into()))?;
            let r = if a == b { number_at(&para.text, a.off) } else { Some(a.off..b.off) };
            let r = r.ok_or_else(|| CmdError::Failed("select a number, or put the caret after one".into()))?;
            let text = para.text.get(r.clone()).unwrap_or("").to_string();
            range = Some(r);
            text
        }
    };
    let mut words = number_in_words(&source, unit.trim())
        .ok_or_else(|| CmdError::Failed(format!("`{}` is not a number that can be read out", source.chars().take(40).collect::<String>())))?;
    if p::bool(v, "exact").unwrap_or(false) {
        words.push_str(" chẵn");
    }
    if mode == "text" {
        return Ok(json!({"text": words}));
    }
    // The words take the number's own formatting, through the same path as typing (tracked changes,
    // locked content); the caret ends after them.
    if let Some(r) = range {
        let at = |off: usize| Pos { off, ..a.clone() };
        let (from, to) = if mode == "replace" { (r.start, r.end) } else { (r.end, r.end) };
        s.sel = Selection { anchor: at(from), focus: at(to) };
    }
    let text = match (mode, range_given(v)) {
        ("replace", _) | (_, true) => words.clone(),
        _ => format!(" (Bằng chữ: {words})"),
    };
    super::paste_text_in(s, &text, None)?;
    Ok(json!({"text": words}))
}

/// Whether the number came as a parameter: only its words are inserted then.
fn range_given(v: &Value) -> bool {
    v.get("number").is_some()
}

// ---- Totals row ----

/// What a column of a table holds below its header.
struct Column {
    /// First and last row with a number.
    rows: (usize, usize),
    /// Every row between them has one.
    unbroken: bool,
    decimals: usize,
    grouped: bool,
}

/// The rows of numbers in grid column `g`, or `None` when it has other text below the header, fewer
/// than two numbers, or only counts the rows (STT: 1, 2, 3…).
fn number_column(t: &Table, g: usize, lang: Option<&str>, last: usize) -> Option<Column> {
    let mut found: Vec<(usize, f64)> = Vec::new();
    let (mut decimals, mut grouped) = (0, false);
    let dec = wordcraft_doc::locale_number::decimal_separator(lang);
    for r in 0..=last {
        let Some(cell) = t.cell_at_grid(r, g).and_then(|c| t.rows.get(r)?.cells.get(c)) else { continue };
        let text = super::table::cell_text(cell);
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        if cell.span() > 1 {
            // A title or group row across several columns has no number for this one.
            if found.is_empty() { continue } else { return None }
        }
        match super::table_formula::parse_number(text, lang) {
            Some(x) => {
                found.push((r, x));
                decimals = decimals.max(text.rsplit_once(dec).map_or(0, |(_, d)| d.chars().take_while(char::is_ascii_digit).count()).min(6));
                grouped = grouped || x.abs() >= 1000.0 && text.contains(if dec == ',' { '.' } else { ',' });
            }
            // Text above the numbers is their header; below, the column isn't one of numbers.
            None if found.is_empty() => {}
            None => return None,
        }
    }
    let counts_rows = found.iter().enumerate().all(|(i, (_, x))| *x == (i + 1) as f64);
    let (first, last) = (found.first()?.0, found.last()?.0);
    if found.len() < 2 || (counts_rows && found.len() > 2) || (counts_rows && g == 0) {
        return None;
    }
    Some(Column { rows: (first, last), unbroken: last - first + 1 == found.len(), decimals, grouped })
}

/// `A`, `B`… for a grid column (tables have at most 63).
fn column_name(g: usize) -> String {
    let letter = |i: usize| char::from(b'A' + (i % 26) as u8);
    if g < 26 { letter(g).to_string() } else { format!("{}{}", letter(g / 26 - 1), letter(g)) }
}

fn totals(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let story = s.sel.focus.story;
    let label: String = p::str(v, "label").unwrap_or("Tổng cộng").chars().filter(|c| !c.is_control()).take(100).collect();
    let default_lang = super::default_lang(s);
    let t = s.doc.table(story, &tp).ok_or_else(|| CmdError::Failed("no table".into()))?;
    let last = t.rows.len().checked_sub(1).ok_or_else(|| CmdError::Failed("the table has no rows".into()))?;
    let marked = t.rows.iter().flat_map(|r| &r.cells).take(500).find_map(|c| c.blocks.iter().find_map(|b| super::para_lang(&s.doc, b.as_para()?)));
    let lang = super::table_formula::numbers_lang(t, marked.or(default_lang.clone()));
    let columns: Vec<(usize, Column)> = (0..t.cols()).filter_map(|g| Some((g, number_column(t, g, lang.as_deref(), last)?))).collect();
    if columns.is_empty() {
        return Err(CmdError::Failed("no column of the table holds two or more numbers to add up".into()));
    }
    let comma = wordcraft_doc::locale_number::decimal_separator(lang.as_deref()) == ',';
    let t = s.doc.table_mut(story, &tp)?;
    // The new row goes below the last one that has any number or text.
    t.insert_row(last + 1, last);
    let row = last + 1;
    if let Some(r) = t.rows.get_mut(row) {
        r.props.header = false;
        for c in &mut r.cells {
            c.props.vmerge = wordcraft_doc::props::VMerge::None;
        }
    }
    let first_total = columns.first().map_or(0, |(g, _)| *g);
    // "Tổng cộng" stands in the cells before the first total, as one.
    if first_total > 1 {
        t.merge_right(row, 0, first_total - 1);
    }
    let bold = CharProps { bold: Some(true), ..Default::default() };
    let mut sums = Vec::new();
    for (g, col) in &columns {
        // ABOVE keeps working when rows are added; a gap or a number in the header needs the range.
        let header_number = col.rows.0 == 0 || col.rows.0 > 0 && !col.unbroken;
        let range = if col.unbroken && col.rows.1 == last && !header_number {
            "ABOVE".to_string()
        } else {
            let name = column_name(*g);
            format!("{name}{}:{name}{}", col.rows.0 + 1, col.rows.1 + 1)
        };
        let mut picture = if col.grouped { "#,##0".to_string() } else { "0".to_string() };
        if col.decimals > 0 {
            picture.push('.');
            picture.extend(std::iter::repeat_n('0', col.decimals));
        }
        if comma {
            picture = picture
                .chars()
                .map(|c| {
                    if c == '.' {
                        ','
                    } else if c == ',' {
                        '.'
                    } else {
                        c
                    }
                })
                .collect();
        }
        sums.push((*g, format!("=SUM({range}) \\# \"{picture}\"")));
    }
    if first_total > 0 {
        set_cell(s, story, &tp, row, 0, |para| {
            para.insert_text(0, &label, &bold)?;
            para.props.align = Some(Align::Center);
            Ok(())
        })?;
    }
    let mut out = Vec::new();
    for (g, instr) in sums {
        let t = s.doc.table(story, &tp).ok_or_else(|| CmdError::Failed("no table".into()))?;
        let Some(c) = t.cell_at_grid(row, g) else { continue };
        let result = super::table_formula::evaluate_field_with(t, Some(&s.doc), default_lang.as_deref(), row, c, &instr)?;
        out.push(json!({"column": g, "formula": instr, "result": result}));
        let field = InlineObject::Field { instr, result, locked: false, dirty: false, code: false, form: String::new() };
        set_cell(s, story, &tp, row, c, |para| {
            para.insert_object(0, field, &bold)?;
            para.props.align = Some(Align::Right);
            Ok(())
        })?;
    }
    let mut at = tp.0.clone();
    at.extend([u32::try_from(row).unwrap_or(0), 0, 0]);
    s.sel = Selection::caret(Pos { story, path: Path(at), off: 0 });
    super::table::touch_cells(s, &tp)?;
    Ok(json!({"row": row, "totals": out}))
}

/// Fill a cell of the new row, emptying what it took from the row above.
fn set_cell(
    s: &mut Session,
    story: StoryRef,
    tp: &Path,
    r: usize,
    c: usize,
    fill: impl FnOnce(&mut Paragraph) -> Result<(), wordcraft_doc::DocError>,
) -> Result<(), CmdError> {
    let cell = s.doc.table_mut(story, tp)?.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)).ok_or_else(|| CmdError::Failed("no cell".into()))?;
    let mut para = cell.blocks.iter().find_map(|b| b.as_para()).map(|q| Paragraph { props: q.props.clone(), ..Paragraph::new() }).unwrap_or_default();
    para.props.numbering = None;
    fill(&mut para)?;
    para.touch();
    cell.blocks = vec![wordcraft_doc::para_block(para)];
    Ok(())
}

// ---- Old encodings ----

/// The encodings Vietnamese documents used before Unicode, told by the font's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OldFont {
    /// TCVN 5712 (ABC): `.VnTime`; the `H` fonts (`.VnTimeH`) draw small letters as capitals.
    Tcvn3 { capitals: bool },
    /// VNI-Times…: a letter followed by its mark as a character of its own.
    Vni,
}

fn old_font(name: &str) -> Option<OldFont> {
    let lower = name.trim().to_ascii_lowercase();
    if lower.starts_with(".vn") {
        Some(OldFont::Tcvn3 { capitals: name.trim_end().ends_with('H') })
    } else if lower.starts_with("vni-") {
        Some(OldFont::Vni)
    } else {
        None
    }
}

/// The Unicode font that stands for an old one: Arial for the sans-serif families.
fn new_font(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if ["arial", "helve", "avant", "swiss", "univer"].iter().any(|s| lower.contains(s)) { "Arial" } else { "Times New Roman" }
}

/// TCVN3 code points (as the Windows-1252 characters a file stores) and their letters.
const TCVN3: &str = "µà¸á¶ả·ã¹ạ¨ă»ằ¾ắ¼ẳ½ẵÆặ©âÇầÊấÈẩÉẫËậ®đÌèÐéÎẻÏẽÑẹªêÒềÕếÓểÔễÖệ×ìÝíØỉÜĩÞịßòãóáỏâõäọ«ôåồèốæổçỗéộ¬ơêờíớëởìỡîợïùóúñủòũôụ\u{ad}ưõừøứöử÷ữùựúỳýýûỷüỹþỵ¡Ă¢Â§Đ£Ê¤Ô¥Ơ¦Ư";

fn from_tcvn3(text: &str, capitals: bool) -> String {
    let table: Vec<char> = TCVN3.chars().collect();
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let new = if c.is_ascii() { c } else { table.chunks_exact(2).find(|p| p[0] == c).map_or(c, |p| p[1]) };
        if capitals { out.extend(new.to_uppercase()) } else { out.push(new) }
    }
    out
}

/// The marks VNI writes after a vowel, as combining marks (small letters; capitals use their
/// capital forms), and the letters it writes as one character.
const VNI_MARKS: [(char, &str); 15] = [
    ('ø', "\u{300}"),
    ('ù', "\u{301}"),
    ('û', "\u{309}"),
    ('õ', "\u{303}"),
    ('ï', "\u{323}"),
    ('â', "\u{302}"),
    ('à', "\u{302}\u{300}"),
    ('á', "\u{302}\u{301}"),
    ('å', "\u{302}\u{309}"),
    ('ã', "\u{302}\u{303}"),
    ('ä', "\u{302}\u{323}"),
    ('ê', "\u{306}"),
    ('è', "\u{306}\u{300}"),
    ('é', "\u{306}\u{301}"),
    ('ú', "\u{306}\u{309}"),
];
const VNI_BREVE: [(char, &str); 2] = [('ü', "\u{306}\u{303}"), ('ë', "\u{306}\u{323}")];
const VNI_LETTERS: [(char, char); 8] = [('ñ', 'đ'), ('ô', 'ơ'), ('ö', 'ư'), ('æ', 'ỉ'), ('ó', 'ĩ'), ('ò', 'ị'), ('î', 'ỵ'), ('ì', 'ì')];

fn from_vni(text: &str) -> String {
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let letter = match VNI_LETTERS.iter().find(|(x, _)| *x == lower(c)) {
            Some((_, to)) if c.is_uppercase() => to.to_uppercase().next().unwrap_or(*to),
            Some((_, to)) => *to,
            None => c,
        };
        let plain = lower(letter);
        let mark = chars.peek().map(|m| lower(*m)).and_then(|m| {
            // Only `a`, `e`, `o` take a circumflex and only `a` a breve; `ơ` and `ư` take tones.
            let marks = VNI_MARKS.iter().chain(&VNI_BREVE).find(|(x, _)| *x == m).map(|(_, marks)| *marks)?;
            let fits = match marks.chars().next() {
                Some('\u{302}') => matches!(plain, 'a' | 'e' | 'o'),
                Some('\u{306}') => plain == 'a',
                _ => matches!(plain, 'a' | 'e' | 'o' | 'u' | 'y' | 'ơ' | 'ư'),
            };
            fits.then_some(marks)
        });
        match mark {
            Some(marks) => {
                chars.next();
                out.extend(std::iter::once(letter).chain(marks.chars()).nfc());
            }
            None => out.push(letter),
        }
    }
    out
}

/// Vietnamese letters written as a base letter and combining marks as single characters; other
/// text, marks no single character stands for included, as it is.
fn compose(text: &str) -> String {
    if !text.chars().any(|c| matches!(c, '\u{300}'..='\u{323}')) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let mut cluster = vec![c];
        while let Some(m) = chars.next_if(|m| ('\u{300}'..='\u{36f}').contains(m)) {
            cluster.push(m);
        }
        out.extend(cluster.into_iter().nfc());
    }
    out
}

/// Rewrite a paragraph's runs, each by its font. Returns the number of runs whose text or font
/// changed; objects and their order are untouched, as no table maps to or from their placeholder.
fn convert_paragraph(p: &mut Paragraph, font_of: &dyn Fn(&CharProps) -> Option<String>) -> usize {
    let mut text = String::with_capacity(p.text.len());
    let (mut start, mut changed) = (0usize, 0);
    let mut lens = Vec::with_capacity(p.runs.len());
    for run in &p.runs {
        let end = start.saturating_add(run.len);
        let old = p.text.get(start..end).unwrap_or("");
        start = end;
        let font = font_of(&run.props);
        let kind = font.as_deref().and_then(old_font);
        let new = match kind {
            Some(OldFont::Tcvn3 { capitals }) => from_tcvn3(old, capitals),
            Some(OldFont::Vni) => from_vni(old),
            None => compose(old),
        };
        if new != old || kind.is_some() {
            changed += 1;
        }
        text.push_str(&new);
        lens.push((new.len(), kind.and(font).map(|f| new_font(&f))));
    }
    if let Some(font) = p.mark.font.as_deref().filter(|f| old_font(f).is_some()).map(new_font) {
        set_font(&mut p.mark, font);
        changed += 1;
    }
    if changed == 0 {
        return 0;
    }
    // Text past the last run (there is none in a sound document) stays.
    text.push_str(p.text.get(start..).unwrap_or(""));
    p.text = text;
    for (run, (len, font)) in p.runs.iter_mut().zip(lens) {
        run.len = len;
        if let Some(font) = font {
            set_font(&mut run.props, font);
        }
    }
    p.normalize();
    p.touch();
    changed
}

fn set_font(c: &mut CharProps, font: &str) {
    c.font = Some(font.into());
    for slot in [&mut c.font_cs, &mut c.font_ea] {
        if slot.as_deref().is_some_and(|f| old_font(f).is_some()) {
            *slot = Some(font.into());
        }
    }
}

/// Every story of the document: its body and parts (headers, notes, text boxes).
fn stories(doc: &Document) -> Vec<StoryRef> {
    std::iter::once(StoryRef::Body).chain(doc.parts.keys().map(|id| StoryRef::Part(*id))).collect()
}

fn to_unicode(s: &mut Session, _: &Value) -> CmdResult {
    super::controls::check_edit(s, &s.doc.start_of(StoryRef::Body), &s.doc.end_of(StoryRef::Body))?;
    let styles = s.doc.styles.clone();
    let mut fonts = BTreeSet::new();
    let mut changed = 0usize;
    for story in stories(&s.doc) {
        for path in s.doc.para_paths(story) {
            let Some(para) = s.doc.para(story, &path) else { continue };
            let style = para.props.style.clone();
            let font_of = |c: &CharProps| styles.resolve_char(style.as_deref(), c).font.clone().into();
            let touched = para.text.chars().any(|c| ('\u{300}'..='\u{323}').contains(&c))
                || para.runs.iter().map(|r| &r.props).chain([&para.mark]).filter_map(font_of).any(|f: String| {
                    let old = old_font(&f).is_some();
                    if old {
                        fonts.insert(f);
                    }
                    old
                });
            if touched {
                changed += convert_paragraph(s.doc.para_mut(story, &path)?, &font_of);
            }
        }
    }
    // The styles' own fonts, now that the text no longer needs them.
    if styles.styles.iter().map(|st| &st.chr).chain([&styles.default_chr]).any(|c| c.font.as_deref().is_some_and(|f| old_font(f).is_some())) {
        let sheet = Arc::make_mut(&mut s.doc.styles);
        for c in sheet.styles.iter_mut().map(|st| &mut st.chr).chain([&mut sheet.default_chr]) {
            if let Some(font) = c.font.as_deref().filter(|f| old_font(f).is_some()).map(new_font) {
                set_font(c, font);
            }
        }
        changed += 1;
    }
    // Offsets in the changed paragraphs moved: the selection stays on whole characters.
    s.sel = Selection { anchor: s.doc.clamp(&s.sel.anchor), focus: s.doc.clamp(&s.sel.focus) };
    super::para::touch_all(s);
    Ok(json!({"changed": changed, "fonts": fonts}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_read_as_accountants_write_them() {
        for (n, want) in [
            ("1.250.000", "Một triệu hai trăm năm mươi nghìn đồng"),
            ("1250000", "Một triệu hai trăm năm mươi nghìn đồng"),
            ("1,250,000 đồng", "Một triệu hai trăm năm mươi nghìn đồng"),
            ("0", "Không đồng"),
            ("5", "Năm đồng"),
            ("10", "Mười đồng"),
            ("15", "Mười lăm đồng"),
            ("21", "Hai mươi mốt đồng"),
            ("101", "Một trăm linh một đồng"),
            ("1.005.000", "Một triệu không trăm linh năm nghìn đồng"),
            ("1.000.001", "Một triệu không trăm linh một đồng"),
            ("2.000.000.000", "Hai tỷ đồng"),
            ("1.234.567.890.000", "Một nghìn hai trăm ba mươi tư tỷ năm trăm sáu mươi bảy triệu tám trăm chín mươi nghìn đồng"),
            ("1.000.000.000.000", "Một nghìn tỷ đồng"),
            ("-500", "Âm năm trăm đồng"),
            ("1.234,5", "Một nghìn hai trăm ba mươi tư phẩy năm đồng"),
            ("2,25", "Hai phẩy hai mươi lăm đồng"),
            ("0,05", "Không phẩy không năm đồng"),
        ] {
            assert_eq!(number_in_words(n, "đồng").as_deref(), Some(want), "{n}");
        }
        assert_eq!(number_in_words("14", "").as_deref(), Some("Mười bốn"));
        for bad in ["", "abc", "1.2.3", "1,2.3,4", "12/5", "9999999999999999999999", ".", "-"] {
            assert_eq!(number_in_words(bad, "đồng"), None, "{bad}");
        }
    }

    #[test]
    fn the_number_at_the_caret() {
        assert_eq!(number_at("Tổng: 1.250.000 đ", "Tổng: 1.250.000 đ".len()), Some(8..17));
        assert_eq!(number_at("là 15. Sau", "là 15".len()), Some(4..6));
        assert_eq!(number_at("không có", 3), None);
        assert_eq!(number_at("", 0), None);
    }

    #[test]
    fn tcvn3_table_covers_every_letter_once() {
        let chars: Vec<char> = TCVN3.chars().collect();
        assert_eq!(chars.len(), 2 * (12 * 5 + 7 + 7));
        let codes: BTreeSet<char> = chars.chunks(2).map(|p| p[0]).collect();
        let letters: BTreeSet<char> = chars.chunks(2).map(|p| p[1]).collect();
        assert_eq!((codes.len(), letters.len()), (chars.len() / 2, chars.len() / 2));
        assert!(
            letters.iter().all(|c| wordcraft_proof::vi::is_vietnamese_word(&c.to_string()) || "àáãăâđèéêìíòóõôùúýĂÂĐÊÔ".contains(*c)),
            "{letters:?}"
        );
    }

    #[test]
    fn old_encodings_become_unicode() {
        assert_eq!(from_tcvn3("Céng hßa x· héi chñ nghÜa ViÖt Nam", false), "Cộng hòa xã hội chủ nghĩa Việt Nam");
        assert_eq!(from_tcvn3("§éc lËp - Tù do - H¹nh phóc", false), "Độc lập - Tự do - Hạnh phúc");
        assert_eq!(from_tcvn3("quyÕt ®Þnh", true), "QUYẾT ĐỊNH");
        assert_eq!(from_vni("Coäng hoøa xaõ hoäi chuû nghóa Vieät Nam"), "Cộng hòa xã hội chủ nghĩa Việt Nam");
        assert_eq!(from_vni("Ñoäc laäp - Töï do - Haïnh phuùc"), "Độc lập - Tự do - Hạnh phúc");
        assert_eq!(from_vni("QUYEÁT ÑÒNH, ñöôøng"), "QUYẾT ĐỊNH, đường");
        assert_eq!(compose("Vie\u{323}\u{302}t Nam u\u{31b}\u{301}ng, x\u{301}"), "Việt Nam ứng, x\u{301}");
    }
}
