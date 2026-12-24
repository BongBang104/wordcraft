//! Vietnamese office work: sheets pasted into documents, Vietnamese text however it is encoded,
//! and the administrative document format (Nghị định 30/2020/NĐ-CP).

use serde_json::{Value, json};
use wordcraft_doc::props::{Align, Rgb};
use wordcraft_doc::{Block, Document, InlineObject, Paragraph, Path, Pos, StoryRef, Table};
use wordcraft_engine::{Selection, Session};

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn new() -> Session {
    Session::new(Document::new())
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

fn typed(lang: &str, t: &str) -> String {
    let mut s = new();
    s.set_editing_language(Some(lang));
    for c in t.chars() {
        run(&mut s, "text.insert", json!({"text": c.to_string()}));
    }
    text(&s)
}

/// The first table in the body and its block index.
fn table(s: &Session) -> (u32, Table) {
    let found = s.doc.body.iter().enumerate().find_map(|(i, b)| b.as_table().map(|t| (i as u32, t.clone())));
    found.expect("a table")
}

fn width(t: &Table) -> f32 {
    t.grid.iter().sum()
}

fn first_para(t: &Table, r: usize, c: usize) -> Paragraph {
    t.rows[r].cells[c].blocks.iter().find_map(|b| b.as_para()).cloned().expect("a paragraph")
}

fn caret_in(s: &mut Session, r: u32, c: u32) {
    let (i, _) = table(s);
    s.sel = Selection::caret(Pos { story: StoryRef::Body, path: Path(vec![i, r, c, 0]), off: 0 });
}

/// The page Excel puts on the clipboard for three wide columns: cell formats in the head's style
/// sheet, the fragment starting inside the table.
fn excel_page() -> String {
    "<html><head><style><!--table {mso-displayed-decimal-separator:\"\\,\";}\n\
     td {color:black; font-size:11.0pt; font-family:Calibri, sans-serif; border:none; white-space:nowrap;}\n\
     .xl65 {font-weight:700; text-align:center; border:.5pt solid windowtext; background:yellow;}\n\
     .xl67 {border:.5pt solid windowtext;}\n--></style></head><body>\n\
     <table border=0 width=1100 style='border-collapse:collapse;width:825pt'>\n<!--StartFragment-->\n \
     <col width=64 style='width:48pt'><col width=400 style='width:300pt'><col width=636 style='width:477pt'>\n \
     <tr><td class=xl65>STT</td><td class=xl65>H&#7885; tên</td><td class=xl65>S&#7889; ti&#7873;n</td></tr>\n \
     <tr><td class=xl67 align=right>1</td><td class=xl67>Nguyễn Văn Ứng</td><td class=xl67 align=right>1.250.000</td></tr>\n \
     <tr><td colspan=2 class=xl65>T&#7893;ng c&#7897;ng</td><td class=xl67 align=right>1.250.000</td></tr>\n\
     <!--EndFragment-->\n</table></body></html>"
        .into()
}

/// `page` as a Windows clipboard holds it: byte offsets first.
fn cf_html(page: &str) -> String {
    let header =
        |a: usize, b: usize| format!("Version:1.0\r\nStartHTML:0000000089\r\nEndHTML:0000000000\r\nStartFragment:{a:010}\r\nEndFragment:{b:010}\r\n");
    let n = header(0, 0).len();
    let a = page.find("<!--StartFragment-->").expect("start") + "<!--StartFragment-->".len();
    let b = page.find("<!--EndFragment-->").expect("end");
    format!("{}{page}", header(a + n, b + n))
}

/// Where each line of the body starts and ends on the first page: (path, left, right, top).
fn lines(s: &mut Session) -> Vec<(Vec<u32>, f32, f32, f32)> {
    let l = s.layout();
    wordcraft_layout::hit::page_lines(&l.pages[0], StoryRef::Body).iter().map(|h| (h.path.0.clone(), h.left, h.right, h.top)).collect()
}

#[test]
fn nd30_format_leaves_table_cells_without_a_first_line_indent() {
    let mut before = new();
    run(&mut before, "insert.table", json!({"rows": 1, "cols": 1}));
    run(&mut before, "layout.applyNd30", json!({}));
    let mut after = new();
    run(&mut after, "layout.applyNd30", json!({}));
    run(&mut after, "insert.table", json!({"rows": 1, "cols": 1}));
    let mut pasted = new();
    run(&mut pasted, "layout.applyNd30", json!({}));
    run(&mut pasted, "edit.paste", json!({"text": "a\tb"}));
    for s in [&mut before, &mut after, &mut pasted] {
        let margin = s.doc.last_section.margin_left;
        let l = lines(s);
        let cell = l.iter().find(|x| x.0.len() == 4).expect("a cell line");
        let body = l.iter().find(|x| x.0.len() == 1).expect("a body line");
        assert!(cell.1 < margin + 10.0 && body.1 > margin + 30.0, "{l:?}");
    }
}

#[test]
fn nd30_templates_lay_out_as_the_decree_asks() {
    for kind in ["nd30", "nd30.congVan", "nd30.quyetDinh", "nd30.toTrinh", "nd30.baoCao", "nd30.bienBan", "nd30.keHoach"] {
        let mut s = new();
        run(&mut s, "file.new", json!({"template": kind}));
        assert_eq!(s.layout().pages.len(), 1, "{kind}");
        let l = lines(&mut s);
        let of = |path: [u32; 4]| l.iter().filter(|x| x.0 == path).collect::<Vec<_>>();
        // Quốc hiệu, tiêu ngữ and the agency's name on one line each; the rule under the motto is
        // about as long as it, the one under the agency a part of its cell.
        assert!((0..2).all(|i| of([0, 0, 1, i]).len() == 1 && of([0, 0, 0, i]).len() == 1), "{kind}: {l:?}");
        let (motto, agency) = (of([0, 0, 1, 2])[0], of([0, 0, 0, 2])[0]);
        let cell = of([0, 0, 0, 0])[0];
        assert!(agency.2 - agency.1 < (cell.2 - cell.1) / 2.0 && motto.2 - motto.1 > 100.0, "{kind}: {l:?}");
        // Số and địa danh side by side.
        assert!((of([0, 0, 0, 3])[0].3 - of([0, 0, 1, 3])[0].3).abs() < 3.0, "{kind}");
        // It is the same document as a Word file.
        let bytes = wordcraft_engine::io::save_bytes("x.docx", &s.doc).expect("save");
        let back = wordcraft_engine::io::open_bytes("x.docx", &bytes).expect("reopen");
        assert_eq!(back.plain_text(StoryRef::Body), text(&s), "{kind}");
    }
}

#[test]
fn nd30_blocks_go_into_an_open_document() {
    let mut s = new();
    run(&mut s, "document.setText", json!({"text": "Nội dung"}));
    s.sel = Selection::caret(Pos::body(0, 0));
    run(
        &mut s,
        "insert.nd30Header",
        json!({"kind": "toTrinh", "parent": "Công ty mẹ", "agency": "Trung tâm A", "number": 5, "symbol": "TTr-A", "date": "2026-01-05", "subject": "Về việc mua sắm"}),
    );
    let t = text(&s);
    for want in ["CÔNG TY MẸ", "TRUNG TÂM A", "Số: 05/TTr-A", "ngày 05 tháng 01 năm 2026", "TỜ TRÌNH", "Về việc mua sắm"] {
        assert!(t.contains(want), "{want} in {t}");
    }
    assert!(t.trim_end().ends_with("Nội dung"));
    for (authority, want) in [
        (
            json!({"authority": "KT", "for": "Giám đốc", "position": "Phó Giám đốc", "signer": "Nguyễn A"}),
            vec!["KT. GIÁM ĐỐC", "PHÓ GIÁM ĐỐC", "Nguyễn A"],
        ),
        (json!({"authority": "TM.", "for": "Ủy ban nhân dân"}), vec!["TM. ỦY BAN NHÂN DÂN"]),
        (json!({"authority": "Q", "position": "Giám đốc"}), vec!["Q. GIÁM ĐỐC"]),
        (json!({"authority": "TUQ"}), vec!["TUQ. "]),
        (json!({"recipients": ["Phòng B", "- Phòng C;"], "archive": "VT, KSVKL."}), vec!["- Phòng B;", "- Phòng C;", "- Lưu: VT, KSVKL."]),
    ] {
        let mut s = new();
        run(&mut s, "insert.nd30Signature", authority);
        assert!(want.iter().all(|w| text(&s).contains(w)), "{want:?} in {}", text(&s));
        run(&mut s, "edit.undo", json!({}));
        assert!(text(&s).trim().is_empty());
    }
    let mut s = new();
    for (id, bad) in [
        ("insert.nd30Signature", json!({"authority": "XX"})),
        ("insert.nd30Header", json!({"kind": "x"})),
        ("insert.nd30Header", json!({"date": "2026-13-40"})),
        ("layout.applyNd30", json!({"lineSpacing": 3})),
    ] {
        assert!(s.run(id, &bad).is_err(), "{id} {bad}");
    }
    run(&mut s, "insert.table", json!({}));
    assert!(s.run("insert.nd30Header", &json!({})).is_err(), "not inside a table");
}

#[test]
fn nd30_page_numbers_start_on_page_two() {
    let mut s = new();
    run(&mut s, "layout.applyNd30", json!({"pageNumbers": true, "lineSpacing": 1.5}));
    let x = &s.doc.last_section;
    let header = |id: Option<u32>| id.and_then(|id| s.doc.parts.get(&id)).and_then(|p| p.blocks.first()?.as_para().cloned()).expect("a header");
    assert!(x.title_page && header(x.headers.first).objects.is_empty());
    assert!(matches!(header(x.headers.default).objects.first(), Some(InlineObject::Field { instr, .. }) if instr == "PAGE"));
    assert!(matches!(&*s.doc.body[0], Block::Para(_)));
}
