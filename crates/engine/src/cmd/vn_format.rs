//! The Vietnamese administrative document format (thể thức văn bản hành chính), Nghị định
//! 30/2020/NĐ-CP, Phụ lục I: A4 paper, margins top 20 mm, bottom 20 mm, left 30 mm, right
//! 15 mm, Times New Roman 13–14 pt, body paragraphs justified with a first-line indent and at
//! least 6 pt between paragraphs.
//!
//! `layout.applyNd30` gives an open document that page setup and Normal style; [`document`] builds
//! the File › New templates (one per document type, [`Kind`]) from one set of parts: the header
//! block (cơ quan ban hành, quốc hiệu và tiêu ngữ, số và ký hiệu, địa danh và thời gian), the type
//! and subject, the body and the signature block (nơi nhận, quyền hạn, chức vụ, họ tên).
//! `insert.nd30Header` and `insert.nd30Signature` put the two blocks into an open document. The
//! templates' text is placeholders laid out as the decree prescribes, not anyone's document.
//!
//! The rules under the motto, the agency's name and the subject are drawn as an empty paragraph
//! with a bottom border between equal indents: the decree asks for a line apart from the text, not
//! underlined text, and a paragraph border keeps its place in Word and in every other program.

use std::sync::Arc;

use serde_json::{Value, json};
use wordcraft_doc::para::InlineObject;
use wordcraft_doc::props::{Align, Border, Borders, CharProps, LineSpacing, VMerge};
use wordcraft_doc::{Block, Document, Paragraph, PartKind, Path, Pos, StoryRef, Table, para_block};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// Points per millimetre.
const PT_PER_MM: f32 = 72.0 / 25.4;
/// Margins, millimetres: top, bottom, left, right.
pub const MARGINS_MM: (f32, f32, f32, f32) = (20.0, 20.0, 30.0, 15.0);
/// A4, points.
pub const A4: (f32, f32) = (595.28, 841.89);
/// The body font.
pub const FONT: &str = "Times New Roman";
/// First-line indent of body paragraphs, points (1.27 cm).
pub const FIRST_LINE: f32 = 36.0;
/// Space after body paragraphs, points.
pub const SPACE_AFTER: f32 = 6.0;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("layout.applyNd30", "Thể thức NĐ 30/2020", "Layout › Page Setup", apply).params(
            r#"{"size"?: 13|14 (body font size, default 14), "lineSpacing"?: 1-1.5 (default 1), "pageNumbers"?: bool (page numbers at the top centre from page 2, default false)} — A4, margins 20/20/30/15 mm on every section, Normal style Times New Roman, justified, first line 1.27 cm, 6 pt after; text in tables keeps no first-line indent"#,
        ),
        CommandSpec::new("insert.nd30Header", "Phần đầu văn bản (Quốc hiệu, cơ quan)", "Insert › Text", insert_header)
            .params(
                r#"{"kind"?: "congVan|quyetDinh|toTrinh|baoCao|bienBan|keHoach", "parent"?: string (cơ quan chủ quản), "agency"?: string, "number"?: string|number, "symbol"?: string ("QĐ-TTKS"), "place"?: string, "date"?: "YYYY-MM-DD", "subject"?: string, "title"?: string (another document type)} — before the caret's paragraph"#,
            )
            .when(body_only),
        CommandSpec::new("insert.nd30Signature", "Nơi nhận và chữ ký", "Insert › Text", insert_signature)
            .params(
                r#"{"authority"?: "TM|Q|KT|TL|TUQ", "for"?: string (whom TM., KT., TL. or TUQ. stands for), "position"?: string (the signer's), "signer"?: string, "recipients"?: [string], "archive"?: string ("VT, KSVKL")} — before the caret's paragraph"#,
            )
            .when(body_only),
    ]
}

fn mm(v: f32) -> f32 {
    v * PT_PER_MM
}

/// The body font size from params: 13 or 14 (the decree's range), 14 when not given.
fn size_param(v: &Value) -> Result<f32, CmdError> {
    match p::f32(v, "size") {
        None => Ok(14.0),
        Some(x) if (13.0..=14.0).contains(&x) => Ok(x),
        Some(x) => Err(CmdError::Params(format!("`size` must be 13 or 14 (got {x})"))),
    }
}

fn apply(s: &mut Session, v: &Value) -> CmdResult {
    let size = size_param(v)?;
    let spacing = match p::f32(v, "lineSpacing") {
        None => 1.0,
        Some(x) if (1.0..=1.5).contains(&x) => x,
        Some(x) => return Err(CmdError::Params(format!("`lineSpacing` must be from 1 to 1.5 (got {x})"))),
    };
    apply_to(&mut s.doc, size);
    if let Some(normal) = Arc::make_mut(&mut s.doc.styles).get_mut("Normal") {
        normal.para.line_spacing = Some(LineSpacing::Multiple(spacing));
    }
    // Tables already there keep their cells as they were: Normal's new first-line indent and
    // space after are for the text around them.
    let has_tables = s.doc.body.iter().any(|b| matches!(&**b, Block::Table(_)));
    if has_tables {
        let mut body = std::mem::take(&mut s.doc.body);
        for b in &mut body {
            if matches!(&**b, Block::Table(_))
                && let Block::Table(t) = Arc::make_mut(b)
            {
                plain_cells(&s.doc, t);
            }
        }
        s.doc.body = body;
    }
    if p::bool(v, "pageNumbers").unwrap_or(false) {
        number_pages(&mut s.doc);
    }
    super::para::touch_all(s);
    let x = super::page::sect(s);
    Ok(json!({
        "pageWidth": x.page_w, "pageHeight": x.page_h,
        "margins": {"top": x.margin_top, "bottom": x.margin_bottom, "left": x.margin_left, "right": x.margin_right},
        "font": FONT, "size": size,
    }))
}

/// Page setup on every section and the Normal style, as `layout.applyNd30` does.
pub fn apply_to(doc: &mut Document, size: f32) {
    let (t, b, l, r) = MARGINS_MM;
    let ends: Vec<usize> = doc.sections().iter().map(|(e, _)| *e).collect();
    for end in ends {
        let x = doc.section_mut(end);
        (x.page_w, x.page_h) = if x.landscape { (A4.1, A4.0) } else { A4 };
        x.margin_top = mm(t);
        x.margin_bottom = mm(b);
        x.margin_left = mm(l);
        x.margin_right = mm(r);
    }
    let styles = Arc::make_mut(&mut doc.styles);
    styles.default_chr.font = Some(FONT.into());
    styles.default_chr.size = Some(size);
    if let Some(normal) = styles.get_mut("Normal") {
        normal.chr.font = Some(FONT.into());
        normal.chr.size = Some(size);
        normal.para.align = Some(Align::Justify);
        normal.para.indent_first = Some(FIRST_LINE);
        normal.para.space_before = Some(0.0);
        normal.para.space_after = Some(SPACE_AFTER);
        normal.para.line_spacing = Some(LineSpacing::Multiple(1.0));
    }
}

/// Give the paragraphs in `t`'s cells no first-line indent, no space after and left alignment
/// where they state none, when the document's Normal style has a first-line indent (as
/// [`apply_to`] sets it): Word's cells would take the indent too, which no table wants.
pub(crate) fn plain_cells(doc: &Document, t: &mut Table) {
    let indented = doc.styles.get("Normal").is_some_and(|n| n.para.indent_first.is_some_and(|x| x > 0.0));
    if !indented {
        return;
    }
    let mut table = Block::Table(std::mem::take(t));
    super::paste::each_para(&mut table, 0, &mut |para| {
        if !matches!(para.props.style.as_deref(), None | Some("Normal")) || para.props.numbering.is_some() {
            return;
        }
        para.props.indent_first.get_or_insert(0.0);
        para.props.space_after.get_or_insert(0.0);
        para.props.align.get_or_insert(Align::Left);
        para.touch();
    });
    if let Block::Table(back) = table {
        *t = back;
    }
}

fn run(size: f32) -> CharProps {
    CharProps { size: Some(size), ..Default::default() }
}

fn bold(size: f32) -> CharProps {
    CharProps { bold: Some(true), ..run(size) }
}

/// A paragraph of one run, centred, with no first-line indent or space after (the header and
/// signature blocks sit in table cells and keep their lines together).
fn line(text: &str, props: CharProps, align: Align) -> Paragraph {
    let mut p = Paragraph::with_text(text, props);
    p.props.align = Some(align);
    p.props.indent_first = Some(0.0);
    p.props.space_after = Some(0.0);
    p
}

fn centred(text: &str, props: CharProps) -> Paragraph {
    line(text, props, Align::Center)
}

fn italic(size: f32) -> CharProps {
    CharProps { italic: Some(true), ..run(size) }
}

/// How wide `text` is in the document's font, points.
fn text_width(text: &str, size: f32, bold: bool) -> f32 {
    let face = wordcraft_fonts::word::resolve(FONT, bold, false).face;
    let upem = face.units_per_em().max(1.0);
    let units: f64 = text.chars().map(|c| face.advance(face.glyph_for(c))).filter(|w| w.is_finite()).sum();
    (units / upem) as f32 * size
}

/// A horizontal rule `width` points long, centred in `room` points: an empty 4 pt line with a
/// bottom border between equal indents.
fn rule(width: f32, room: f32) -> Paragraph {
    let side = ((room - width) / 2.0).clamp(0.0, 1000.0);
    let mut p = centred("", run(4.0));
    p.mark.size = Some(4.0);
    p.props.line_spacing = Some(LineSpacing::Exactly(4.0));
    p.props.indent_left = Some(side);
    p.props.indent_right = Some(side);
    p.props.space_after = Some(4.0);
    p.props.borders = Some(Borders { bottom: Some(Border::single(0.75)), ..Default::default() });
    p
}

/// A borderless table of one row: each cell's paragraphs, with the grid widths given.
fn layout_table(widths: [f32; 2], cells: [Vec<Paragraph>; 2]) -> Table {
    let mut t = Table::new(1, 2, widths[0] + widths[1]);
    t.props.style = None;
    t.props.borders = None;
    t.props.fixed = true;
    // The widths are worked out for the text, with nothing to spare for side margins.
    t.props.cell_margins = Some([0.0; 4]);
    t.props.indent = Some(0.0);
    t.grid = widths.to_vec();
    if let Some(row) = t.rows.first_mut() {
        // The signature stays with its title and Nơi nhận on one page.
        row.props.cant_split = true;
        for ((cell, paras), w) in row.cells.iter_mut().zip(cells).zip(widths) {
            cell.props.width = Some(w);
            cell.props.borders = None;
            cell.props.vmerge = VMerge::None;
            cell.blocks = paras.into_iter().map(para_block).collect();
        }
    }
    t
}

/// The document types with a template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Any type: the placeholder names it.
    Other,
    CongVan,
    QuyetDinh,
    ToTrinh,
    BaoCao,
    BienBan,
    KeHoach,
}

impl Kind {
    /// `file.new` template ids and `kind` values.
    pub const ALL: [(&'static str, Kind); 7] = [
        ("nd30", Kind::Other),
        ("congVan", Kind::CongVan),
        ("quyetDinh", Kind::QuyetDinh),
        ("toTrinh", Kind::ToTrinh),
        ("baoCao", Kind::BaoCao),
        ("bienBan", Kind::BienBan),
        ("keHoach", Kind::KeHoach),
    ];

    /// The kind a `file.new` template id or a `kind` parameter names.
    pub fn parse(id: &str) -> Option<Kind> {
        let id = id.strip_prefix("nd30.").unwrap_or(id);
        Self::ALL.iter().find(|(k, _)| k.eq_ignore_ascii_case(id)).map(|(_, k)| *k)
    }

    /// The type as the document prints it; a công văn prints none.
    fn title(self) -> &'static str {
        match self {
            Kind::Other => "TÊN LOẠI VĂN BẢN",
            Kind::CongVan => "",
            Kind::QuyetDinh => "QUYẾT ĐỊNH",
            Kind::ToTrinh => "TỜ TRÌNH",
            Kind::BaoCao => "BÁO CÁO",
            Kind::BienBan => "BIÊN BẢN",
            Kind::KeHoach => "KẾ HOẠCH",
        }
    }

    /// The type's abbreviation in the symbol (Phụ lục III, Mục I) and the agency placeholder.
    fn symbol(self) -> &'static str {
        match self {
            Kind::Other => "…-…",
            Kind::CongVan => "…-…",
            Kind::QuyetDinh => "QĐ-…",
            Kind::ToTrinh => "TTr-…",
            Kind::BaoCao => "BC-…",
            Kind::BienBan => "BB-…",
            Kind::KeHoach => "KH-…",
        }
    }
}

/// Longest text one of the blocks' parameters may hold, characters.
const MAX_FIELD: usize = 500;
/// Most recipients in a signature block.
const MAX_RECIPIENTS: usize = 50;

/// A text parameter on one line, trimmed and bounded; `None` when it is missing or blank.
fn field(v: &Value, key: &str) -> Option<String> {
    clean(p::str(v, key)?)
}

fn clean(text: &str) -> Option<String> {
    let t: String = text.chars().take(MAX_FIELD).map(|c| if c.is_control() || c == wordcraft_doc::para::OBJ { ' ' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    (!t.is_empty()).then_some(t)
}

/// The header block's texts.
struct Header {
    kind: Kind,
    parent: String,
    agency: String,
    number: String,
    symbol: String,
    place: String,
    date: Option<chrono::NaiveDate>,
    title: String,
    subject: String,
}

impl Header {
    fn placeholders(kind: Kind) -> Header {
        Header {
            kind,
            parent: "TÊN CƠ QUAN CHỦ QUẢN".into(),
            agency: "TÊN CƠ QUAN BAN HÀNH".into(),
            number: "…".into(),
            symbol: kind.symbol().into(),
            place: "Đà Nẵng".into(),
            date: None,
            title: kind.title().into(),
            subject: match kind {
                Kind::CongVan => "…".into(),
                Kind::BienBan => "Họp …".into(),
                Kind::Other | Kind::QuyetDinh | Kind::ToTrinh => "Về việc …".into(),
                Kind::BaoCao => "Kết quả …".into(),
                Kind::KeHoach => "Triển khai …".into(),
            },
        }
    }

    fn read(v: &Value) -> Result<Header, CmdError> {
        let kind = match p::str(v, "kind") {
            None => Kind::Other,
            Some(k) => Kind::parse(k).ok_or_else(|| CmdError::Params(format!("no document type `{k}`")))?,
        };
        let mut h = Header::placeholders(kind);
        for (key, to) in [
            ("parent", &mut h.parent),
            ("agency", &mut h.agency),
            ("number", &mut h.number),
            ("symbol", &mut h.symbol),
            ("place", &mut h.place),
            ("title", &mut h.title),
            ("subject", &mut h.subject),
        ] {
            if let Some(t) = field(v, key) {
                *to = t;
            }
        }
        // An agency with no parent (parent: "") prints its own name only.
        if p::str(v, "parent").is_some_and(|t| t.trim().is_empty()) {
            h.parent.clear();
        }
        if let Some(n) = v.get("number").and_then(Value::as_u64) {
            h.number = n.to_string();
        }
        // Numbers below 10 take a leading 0 (Phụ lục I, Mục II.3).
        if h.number.len() == 1 && h.number.chars().all(|c| c.is_ascii_digit()) {
            h.number.insert(0, '0');
        }
        if let Some(d) = p::str(v, "date") {
            let date = chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| CmdError::Params("`date` must be YYYY-MM-DD".into()))?;
            h.date = Some(date);
        }
        Ok(h)
    }

    /// Địa danh và thời gian: days below 10 and months 1 and 2 take a leading 0 (Mục II.4).
    fn place_and_date(&self) -> String {
        use chrono::Datelike;
        match self.date {
            None => format!("{}, ngày … tháng … năm 20…", self.place),
            Some(d) if d.month() <= 2 => format!("{}, ngày {:02} tháng {:02} năm {}", self.place, d.day(), d.month(), d.year()),
            Some(d) => format!("{}, ngày {:02} tháng {} năm {}", self.place, d.day(), d.month(), d.year()),
        }
    }

    /// The header table, then the type and subject (a công văn has its subject under the number).
    fn blocks(&self, text_w: f32) -> Vec<Block> {
        const NATION: &str = "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM";
        const MOTTO: &str = "Độc lập - Tự do - Hạnh phúc";
        // The national title stays on one line; the agency takes the rest.
        let right_w = (text_width(NATION, 13.0, true) + 6.0).clamp(text_w * 0.5, text_w * 0.62);
        let left_w = text_w - right_w;
        let agency = self.agency.to_uppercase();
        // One third to one half of the name's length (its last line's room at most).
        let agency_rule = (text_width(&agency, 13.0, true).min(left_w) * 0.4).max(24.0);
        let mut left = Vec::new();
        if !self.parent.is_empty() {
            left.push(centred(&self.parent.to_uppercase(), run(13.0)));
        }
        left.push(centred(&agency, bold(13.0)));
        left.push(rule(agency_rule, left_w));
        left.push(centred(&format!("Số: {}/{}", self.number, self.symbol), run(13.0)));
        if self.kind == Kind::CongVan {
            let mut subject = centred(&format!("V/v {}", self.subject), run(12.0));
            subject.props.space_before = Some(6.0);
            left.push(subject);
        }
        let right = vec![
            centred(NATION, bold(13.0)),
            centred(MOTTO, bold(14.0)),
            rule(text_width(MOTTO, 14.0, true).min(right_w), right_w),
            centred(&self.place_and_date(), italic(14.0)),
        ];
        let mut out = vec![Block::Table(layout_table([left_w, right_w], [left, right]))];
        if self.kind != Kind::CongVan {
            let mut kind = centred(&self.title.to_uppercase(), bold(14.0));
            kind.props.space_before = Some(18.0);
            let subject = centred(&self.subject, bold(14.0));
            let mut under = rule((text_width(&self.subject, 14.0, true).min(text_w) * 0.4).max(36.0), text_w);
            under.props.space_after = Some(12.0);
            out.extend([Block::Para(kind), Block::Para(subject), Block::Para(under)]);
        }
        out
    }
}

/// The signature block's texts.
struct Signature {
    /// The lines above the signature: whom the signer signs for, then the signer's position.
    titles: Vec<String>,
    signer: String,
    recipients: Vec<String>,
    archive: String,
}

impl Signature {
    fn placeholders() -> Signature {
        Signature {
            titles: vec!["CHỨC VỤ CỦA NGƯỜI KÝ".into()],
            signer: "Họ và tên".into(),
            recipients: vec!["Như trên".into()],
            archive: "VT, …".into(),
        }
    }

    fn read(v: &Value) -> Result<Signature, CmdError> {
        let mut sig = Signature::placeholders();
        let position = field(v, "position").map(|t| t.to_uppercase());
        let stands_for = field(v, "for").map(|t| t.to_uppercase());
        // Mục II.7: thay mặt tập thể, quyền cấp trưởng, ký thay, thừa lệnh, thừa ủy quyền.
        let authority = match p::str(v, "authority").map(|a| a.trim().trim_end_matches('.').to_uppercase()) {
            None => None,
            Some(a) if a.is_empty() => None,
            Some(a) if matches!(a.as_str(), "TM" | "Q" | "KT" | "TL" | "TUQ") => Some(a),
            Some(a) => return Err(CmdError::Params(format!("`authority` must be TM, Q, KT, TL or TUQ (got {a})"))),
        };
        let own = || position.clone().unwrap_or_else(|| "CHỨC VỤ CỦA NGƯỜI KÝ".into());
        sig.titles = match authority.as_deref() {
            // Quyền cấp trưởng is one line: "Q. GIÁM ĐỐC".
            Some("Q") => vec![format!("Q. {}", own())],
            Some(a) => {
                let whom =
                    stands_for.unwrap_or_else(|| if a == "TM" { "TÊN TẬP THỂ LÃNH ĐẠO".into() } else { "CHỨC VỤ CẤP TRƯỞNG".into() });
                vec![format!("{a}. {whom}"), own()]
            }
            None => position.map_or(sig.titles, |t| vec![t]),
        };
        if let Some(t) = field(v, "signer") {
            sig.signer = t;
        }
        if let Some(t) = field(v, "archive") {
            sig.archive = t;
        }
        if let Some(list) = v.get("recipients").and_then(Value::as_array) {
            sig.recipients = list.iter().take(MAX_RECIPIENTS).filter_map(Value::as_str).filter_map(clean).collect();
        }
        Ok(sig)
    }

    /// The signer's side: titles, room for the signature and seal, the name.
    fn signer_lines(titles: &[String], name: &str) -> Vec<Paragraph> {
        let mut out: Vec<Paragraph> = titles.iter().map(|t| centred(t, bold(14.0))).collect();
        if let Some(first) = out.first_mut() {
            first.props.space_before = Some(12.0);
        }
        out.extend((0..4).map(|_| {
            let mut blank = centred("", run(14.0));
            blank.mark.size = Some(14.0);
            blank
        }));
        out.push(centred(name, bold(14.0)));
        out
    }

    /// Nơi nhận: each on its own line with a dash and a semicolon, `Lưu` last with a full stop.
    fn recipient_lines(&self) -> Vec<Paragraph> {
        let mut to = line("Nơi nhận:", CharProps { italic: Some(true), ..bold(12.0) }, Align::Left);
        to.props.space_before = Some(12.0);
        let mut out = vec![to];
        let end = |c: char| matches!(c, ';' | '.' | ',') || c.is_whitespace();
        for r in &self.recipients {
            let r = r.trim_start_matches(['-', ' ']).trim_end_matches(end);
            out.push(line(&format!("- {r};"), run(11.0), Align::Left));
        }
        out.push(line(&format!("- Lưu: {}.", self.archive.trim_end_matches(end)), run(11.0), Align::Left));
        out
    }

    fn table(&self, text_w: f32) -> Table {
        let left_w = (text_w * 0.45).round();
        layout_table([left_w, text_w - left_w], [self.recipient_lines(), Self::signer_lines(&self.titles, &self.signer)])
    }
}

/// The width of the text on the decree's page, points.
fn decree_text_width() -> f32 {
    A4.0 - mm(MARGINS_MM.2) - mm(MARGINS_MM.3)
}

/// Page numbers at the top centre, 14 pt, from page 2 on: every section's own header is replaced
/// by the number, and the first page's is empty.
fn number_pages(d: &mut Document) {
    let mut num = Paragraph::new().styled("Header");
    num.props.align = Some(Align::Center);
    num.props.indent_first = Some(0.0);
    let _ = num.insert_object(
        0,
        InlineObject::Field { instr: "PAGE".into(), result: "2".into(), locked: false, dirty: false, code: false, form: String::new() },
        &run(14.0),
    );
    let number = d.add_part(PartKind::Header, vec![para_block(num)]);
    let empty = d.add_part(PartKind::Header, vec![para_block(Paragraph::new().styled("Header"))]);
    let ends: Vec<usize> = d.sections().iter().map(|(e, _)| *e).collect();
    for (i, end) in ends.into_iter().enumerate() {
        let x = d.section_mut(end);
        x.headers.default = Some(number);
        x.headers.first = (i == 0).then_some(empty);
        x.headers.even = None;
        x.title_page = i == 0;
    }
    d.settings.even_odd_headers = false;
}

/// File › New › "Văn bản hành chính (NĐ 30/2020)".
pub fn nd30_document() -> Document {
    document(Kind::Other)
}

/// The template of a document type.
pub fn document(kind: Kind) -> Document {
    let mut d = Document::new();
    apply_to(&mut d, 14.0);
    let text_w = decree_text_width();
    let mut b = Header::placeholders(kind).blocks(text_w);
    let text = |t: &str| Block::Para(Paragraph::with_text(t, CharProps::default()));
    let heading = |t: &str| Block::Para(Paragraph::with_text(t, CharProps { bold: Some(true), ..Default::default() }));
    // Kính gửi: 14 pt upright, for the documents sent to someone.
    let to = || {
        let mut p = centred("Kính gửi: …", run(14.0));
        p.props.space_before = Some(12.0);
        p.props.space_after = Some(12.0);
        Block::Para(p)
    };
    let mut signature = Signature::placeholders();
    match kind {
        Kind::Other => b.extend([
            text("Nội dung văn bản: căn cứ ban hành, mục đích, yêu cầu và các nội dung cụ thể."),
            text("Mỗi đoạn văn lùi đầu dòng 1,27 cm, căn đều hai lề, cách đoạn sau 6 pt."),
            text("Đoạn kết thúc văn bản./."),
        ]),
        Kind::CongVan => b.extend([to(), text("Nội dung công văn …"), text("…"), text("Trân trọng./.")]),
        Kind::QuyetDinh => {
            signature.recipients = vec!["Như Điều …".into()];
            let mut who = centred("THẨM QUYỀN BAN HÀNH", bold(14.0));
            who.props.space_after = Some(12.0);
            b.push(Block::Para(who));
            // Căn cứ: italic, a semicolon after each and a full stop after the last (Mục II.6).
            for t in ["Căn cứ …;", "Căn cứ …;", "Theo đề nghị của …."] {
                b.push(Block::Para(Paragraph::with_text(t, CharProps { italic: Some(true), ..Default::default() })));
            }
            let mut decide = centred("QUYẾT ĐỊNH:", bold(14.0));
            decide.props.space_before = Some(12.0);
            decide.props.space_after = Some(12.0);
            b.push(Block::Para(decide));
            for (n, t) in [
                ("Điều 1.", " …"),
                ("Điều 2.", " …"),
                ("Điều 3.", " Quyết định này có hiệu lực kể từ ngày ký. … chịu trách nhiệm thi hành Quyết định này./."),
            ] {
                let mut p = Paragraph::with_text(n, CharProps { bold: Some(true), ..Default::default() });
                p.append(Paragraph::with_text(t, CharProps::default()));
                b.push(Block::Para(p));
            }
        }
        Kind::ToTrinh => b.extend([
            to(),
            text("Căn cứ …, … kính trình … xem xét, quyết định … với các nội dung sau:"),
            heading("1. Sự cần thiết"),
            text("…"),
            heading("2. Nội dung trình"),
            text("…"),
            heading("3. Kiến nghị, đề xuất"),
            text("…"),
            text("Kính trình … xem xét, quyết định./."),
        ]),
        Kind::BaoCao => b.extend([
            heading("I. TÌNH HÌNH VÀ KẾT QUẢ THỰC HIỆN"),
            text("…"),
            heading("II. TỒN TẠI, HẠN CHẾ VÀ NGUYÊN NHÂN"),
            text("…"),
            heading("III. PHƯƠNG HƯỚNG, NHIỆM VỤ"),
            text("…"),
            heading("IV. KIẾN NGHỊ, ĐỀ XUẤT"),
            text("…./."),
        ]),
        Kind::BienBan => b.extend([
            text("Thời gian bắt đầu: … giờ … phút, ngày … tháng … năm 20…"),
            text("Địa điểm: …"),
            text("Thành phần tham dự: …"),
            text("Chủ trì (chủ tọa): …"),
            text("Thư ký (người ghi biên bản): …"),
            heading("Nội dung (theo diễn biến cuộc họp):"),
            text("…"),
            text("Cuộc họp kết thúc vào … giờ … phút, ngày … tháng … năm 20…./."),
        ]),
        Kind::KeHoach => b.extend([
            heading("I. MỤC ĐÍCH, YÊU CẦU"),
            text("1. Mục đích: …"),
            text("2. Yêu cầu: …"),
            heading("II. NỘI DUNG THỰC HIỆN"),
            text("…"),
            heading("III. KINH PHÍ"),
            text("…"),
            heading("IV. TỔ CHỨC THỰC HIỆN"),
            text("…./."),
        ]),
    }
    if kind == Kind::BienBan {
        // Minutes are signed by the secretary and the chair; Nơi nhận goes under both.
        let half = text_w / 2.0;
        let side = |t: &str| Signature::signer_lines(&[t.to_string()], "Họ và tên");
        b.push(Block::Table(layout_table([half, text_w - half], [side("THƯ KÝ"), side("CHỦ TỌA")])));
        signature.recipients = vec!["…".into()];
        b.extend(signature.recipient_lines().into_iter().map(Block::Para));
    } else {
        b.push(Block::Table(signature.table(text_w)));
        // A table can't end the body: an empty paragraph after it, as Word keeps.
        b.push(Block::Para(Paragraph::new()));
    }
    d.body = b.into_iter().map(Arc::new).collect();
    number_pages(&mut d);
    d.core.title = if kind == Kind::Other || kind == Kind::CongVan { "Văn bản hành chính".into() } else { kind.title().into() };
    d
}

/// The two blocks go into the text itself, not a table cell, header or note.
fn body_only(s: &Session) -> Option<&'static str> {
    let f = &s.sel.focus;
    (f.story != StoryRef::Body || f.path.0.len() != 1).then_some("put the caret in the document's text, outside tables")
}

/// Put `blocks` before the caret's paragraph; the caret goes to the paragraph after them, or into
/// it when the caret's paragraph is where they went.
fn insert_blocks(s: &mut Session, blocks: Vec<Block>) -> CmdResult {
    if body_only(s).is_some() {
        return Err(CmdError::Disabled("put the caret in the document's text, outside tables".into()));
    }
    let at = s.sel.focus.path.last();
    let n = blocks.len();
    for (i, b) in blocks.into_iter().enumerate() {
        s.doc.insert_block(StoryRef::Body, &Path::top(at + i), b)?;
    }
    s.sel = Selection::caret(Pos { story: StoryRef::Body, path: Path::top(at + n), off: 0 });
    super::para::touch_all(s);
    super::sel_result(s)
}

/// The text width of the caret's section.
fn room(s: &Session) -> f32 {
    super::page::sect(s).text_width().clamp(200.0, 1500.0)
}

fn insert_header(s: &mut Session, v: &Value) -> CmdResult {
    let blocks = Header::read(v)?.blocks(room(s));
    insert_blocks(s, blocks)
}

fn insert_signature(s: &mut Session, v: &Value) -> CmdResult {
    let table = Signature::read(v)?.table(room(s));
    insert_blocks(s, vec![Block::Table(table)])
}
