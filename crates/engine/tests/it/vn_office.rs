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

#[test]
fn a_sheet_wider_than_the_page_is_pasted_to_fit_it() {
    let mut s = new();
    run(&mut s, "edit.paste", json!({"html": excel_page(), "text": "x"}));
    let (_, t) = table(&s);
    let room = s.doc.last_section.text_width();
    assert!(width(&t) <= room + 1.0, "{} in {room}", width(&t));
    // The columns keep their proportions, and the cells their widths' sums.
    assert!((t.grid[1] / t.grid[0] - 300.0 / 48.0).abs() < 0.1, "{:?}", t.grid);
    assert_eq!(t.rows[2].cells[0].span(), 2);
    assert_eq!(first_para(&t, 1, 2).props.align, Some(Align::Right));
}

#[test]
fn a_windows_clipboard_copy_of_cells_keeps_its_table_and_formats() {
    let mut s = new();
    run(&mut s, "edit.paste", json!({"html": cf_html(&excel_page()), "text": "x"}));
    let (_, t) = table(&s);
    assert_eq!((t.rows.len(), t.cols()), (3, 3));
    assert_eq!(first_para(&t, 1, 1).text, "Nguyễn Văn Ứng");
    let head = &t.rows[0].cells[0];
    assert_eq!(head.props.shading, Some(Rgb(255, 255, 0)));
    assert!(head.props.borders.is_some_and(|b| b.any_visible()));
    assert_eq!(first_para(&t, 0, 0).runs[0].props.bold, Some(true));
}

#[test]
fn a_nested_table_stays_inside_its_cell() {
    let mut s = new();
    let html = "<table border=1><tr><td><p>trên</p><table border=1><tr><td>một</td><td>hai</td></tr></table></td><td>phải</td></tr></table>";
    run(&mut s, "edit.paste", json!({"html": html, "text": "x"}));
    let (_, t) = table(&s);
    let inner = t.rows[0].cells[0].blocks.iter().find_map(|b| b.as_table()).expect("nested");
    assert!(width(inner) < t.grid[0], "{} in {}", width(inner), t.grid[0]);
}

#[test]
fn a_sheet_with_more_columns_than_a_table_holds_loses_none() {
    let cell = |c: usize| format!("c{c}x");
    let tsv = (0..80).map(cell).collect::<Vec<_>>().join("\t");
    let html = format!("<table><tr>{}</tr></table>", (0..80).map(|c| format!("<td>{}</td>", cell(c))).collect::<String>());
    let mut s = new();
    run(&mut s, "edit.paste", json!({"html": html, "text": tsv}));
    assert!((0..80).all(|c| text(&s).contains(&cell(c))));
}

#[test]
fn numbers_in_plain_text_cells_go_to_the_right() {
    let mut s = new();
    run(&mut s, "edit.paste", json!({"text": "Mã\tTiền\n0123\t1.250.000\n12/5\t-8,5"}));
    let (_, t) = table(&s);
    let align = |r, c| first_para(&t, r, c).props.align;
    assert_eq!((align(1, 1), align(2, 1)), (Some(Align::Right), Some(Align::Right)));
    assert!([align(0, 0), align(0, 1), align(1, 0), align(2, 0)].iter().all(|a| *a != Some(Align::Right)));
}

#[test]
fn find_reads_every_spelling_of_a_vietnamese_letter() {
    // Composed, decomposed, and the letter composed with its tone apart.
    let mut s = new();
    run(&mut s, "document.setText", json!({"text": "kiểm, kie\u{302}\u{309}m, kiê\u{309}m, kiem; mệt, me\u{323}\u{302}t"}));
    for q in ["kiểm", "kie\u{302}\u{309}m", "kiê\u{309}m", "KIỂM"] {
        assert_eq!(run(&mut s, "edit.find", json!({"text": q}))["count"], json!(3), "{q:?}");
    }
    assert_eq!(run(&mut s, "edit.find", json!({"text": "mệ?", "wildcards": true}))["count"], json!(2));
    assert_eq!(run(&mut s, "edit.replaceAll", json!({"text": "kiểm", "with": "soát"}))["replaced"], json!(3));
    assert!(text(&s).starts_with("soát, soát, soát, kiem"), "{}", text(&s));
}

#[test]
fn autocorrect_leaves_vietnamese_abbreviations_and_hyphens() {
    for lang in ["vi-VN", "en-US"] {
        for (t, want) in [
            ("Theo TTr số 5 ", "Theo TTr số 5 "),
            ("Theo CTr công tác ", "Theo CTr công tác "),
            ("Đến ngày 1/2 ", "Đến ngày 1/2 "),
            ("Đề nghị, v.v. và các ", "Đề nghị, v.v. và các "),
            ("Độc lập - Tự do - Hạnh phúc ", "Độc lập - Tự do - Hạnh phúc "),
            ("Quy định tại điểm i ", "Quy định tại điểm i "),
        ] {
            assert_eq!(typed(lang, t), want, "{lang}");
        }
    }
    // English keeps its corrections.
    assert_eq!(typed("en-US", "He - and i - ate 1/2 "), "He – and I – ate ½ ");
}

#[test]
fn vietnamese_tables_add_up_and_sort_in_a_document_marked_english() {
    let mut s = new();
    s.set_editing_language(Some("en-US"));
    run(&mut s, "edit.paste", json!({"text": "Tên\tTiền\nVũ An\t1.250.000\nTrần Ứng\t2.500,5\nLê Ân\t300\nĐỗ Bình\t1.000"}));
    caret_in(&mut s, 4, 1);
    run(&mut s, "table.insertRowBelow", json!({}));
    caret_in(&mut s, 5, 1);
    let r = run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE) \\# \"#.##0,0\""}));
    assert_eq!(r["result"], json!("1.253.800,5"));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "table.deleteRow", json!({}));
    let column = |s: &Session, c: usize| {
        let (_, t) = table(s);
        (1..t.rows.len()).map(|r| first_para(&t, r, c).text).collect::<Vec<_>>()
    };
    caret_in(&mut s, 1, 0);
    run(&mut s, "table.sort", json!({"column": 1, "header": true}));
    assert_eq!(column(&s, 1), ["300", "1.000", "2.500,5", "1.250.000"]);
    run(&mut s, "table.sort", json!({"column": 0, "header": true}));
    assert_eq!(column(&s, 0), ["Đỗ Bình", "Lê Ân", "Trần Ứng", "Vũ An"]);
    run(&mut s, "table.sort", json!({"column": 0, "header": true, "givenName": true}));
    assert_eq!(column(&s, 0), ["Vũ An", "Lê Ân", "Đỗ Bình", "Trần Ứng"]);
}

#[test]
fn a_totals_row_sums_the_columns_of_numbers_only() {
    let mut s = new();
    s.set_editing_language(Some("vi-VN"));
    run(&mut s, "edit.paste", json!({"text": "STT\tTên\tTiền\tHệ số\n1\tAn\t1.250.000\t1,5\n2\tBình\t2.000.000\t\n3\tCúc\t500.000\t2,25"}));
    caret_in(&mut s, 1, 1);
    let r = run(&mut s, "table.totals", json!({}));
    let results: Vec<&str> = r["totals"].as_array().expect("totals").iter().filter_map(|t| t["result"].as_str()).collect();
    assert_eq!(results, ["3.750.000", "3,75"]);
    let (_, t) = table(&s);
    assert_eq!(t.rows.len(), 5);
    assert_eq!((first_para(&t, 4, 0).text.as_str(), t.rows[4].cells[0].span()), ("Tổng cộng", 2));
    // The sums are fields, brought up to date like any formula.
    assert!(matches!(first_para(&t, 4, 1).objects.first(), Some(InlineObject::Field { instr, .. }) if instr.contains("ABOVE")));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(table(&s).1.rows.len(), 4);
    // Nothing to add up.
    let mut s = new();
    run(&mut s, "edit.paste", json!({"text": "a\tb\nc\td"}));
    caret_in(&mut s, 0, 0);
    assert!(s.run("table.totals", &json!({})).is_err());
}

#[test]
fn an_amount_is_written_out_after_or_over_the_number() {
    let words = "Một triệu hai trăm năm mươi nghìn đồng";
    let mut s = new();
    run(&mut s, "document.setText", json!({"text": "Tổng: 1.250.000 đồng."}));
    s.sel = Selection { anchor: Pos::body(0, "Tổng: ".len()), focus: Pos::body(0, "Tổng: 1.250.000 đồng".len()) };
    run(&mut s, "insert.amountInWords", json!({}));
    assert_eq!(text(&s), format!("Tổng: 1.250.000 đồng (Bằng chữ: {words})."));
    run(&mut s, "edit.undo", json!({}));
    s.sel = Selection::caret(Pos::body(0, "Tổng: 1.250".len()));
    run(&mut s, "insert.amountInWords", json!({"mode": "replace"}));
    assert_eq!(text(&s), format!("Tổng: {words} đồng."));
    for bad in [json!({"number": 1.5}), json!({"number": "abc"}), json!({"mode": "x"}), json!({"number": "9".repeat(500)})] {
        assert!(s.run("insert.amountInWords", &bad).is_err(), "{bad}");
    }
}

#[test]
fn old_fonts_and_decomposed_text_become_unicode() {
    let mut s = new();
    run(&mut s, "document.setText", json!({"text": "Céng hßa\nñöôøng\nVie\u{323}\u{302}t"}));
    for (i, font) in [(0, ".VnTime"), (1, "VNI-Times")] {
        s.sel = Selection { anchor: Pos::body(i, 0), focus: s.doc.clamp(&Pos::body(i, 999)) };
        run(&mut s, "format.font", json!({"name": font}));
    }
    let r = run(&mut s, "tools.toUnicode", json!({}));
    assert_eq!(text(&s), "Cộng hòa\nđường\nViệt");
    assert_eq!(r["fonts"], json!([".VnTime", "VNI-Times"]));
    assert!(s.doc.body.iter().filter_map(|b| b.as_para()).take(2).all(|p| p.runs[0].props.font.as_deref() == Some("Times New Roman")));
    run(&mut s, "edit.undo", json!({}));
    assert!(text(&s).starts_with("Céng"));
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
