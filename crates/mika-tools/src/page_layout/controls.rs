//! End-to-end controls built by dev/scan_fixtures.py. Only the portable
//! version replaces Windows decoding and recognition with independent tools.
use super::*;
use std::{fs, path::PathBuf};

fn input() -> PathBuf {
    std::env::var_os("MIKA_SCAN_FIXTURES")
        .expect("MIKA_SCAN_FIXTURES")
        .into()
}

fn check_invoice(page: &Page) {
    assert_eq!(page.status, Status::Read);
    let row = page
        .rows
        .iter()
        .find(|row| row.cells[0].text == "017")
        .expect("the code, including its leading zero");
    assert_eq!(row.cells.len(), 4);
    assert_eq!(row.check.as_ref().unwrap().expected, "96200");
    assert_eq!(row.check.as_ref().unwrap().matches, Some(true));
}

fn check_mixed(scan: &PageCoverage) {
    assert_eq!(scan.total, 4);
    assert_eq!(scan.pages[0].layer, TextLayer::Verified);
    assert_eq!(scan.pages[1].turn, 90);
    check_invoice(&scan.pages[1]);
    check_invoice(&scan.pages[2]);
    assert_eq!(scan.pages[2].layer, TextLayer::Verified);
    assert!(scan.pages[2].rows[0].repeated);
    assert_eq!(scan.pages[3].status, Status::Blank);
    assert!(!scan.ready);
}

#[cfg(windows)]
#[test]
#[ignore = "needs MIKA_SCAN_FIXTURES and English Windows OCR"]
fn native_mixed_pdf_rotated_photo_and_two_frames() {
    let run =
        |name, pdf| snapshot(fs::read(input().join(name)).unwrap(), pdf, 60, || true).unwrap();
    check_mixed(&run("mixed.pdf", true));
    for (name, total) in [("turned.jpg", 1), ("frames.tiff", 2)] {
        let scan = run(name, false);
        assert_eq!(scan.total, total);
        assert_eq!(scan.pages[0].turn, 90);
        for page in &scan.pages {
            check_invoice(page)
        }
    }
}

#[cfg(not(windows))]
#[test]
#[ignore = "needs MIKA_SCAN_FIXTURES created with --reference"]
fn mixed_pdf_with_independent_renders_and_real_ocr_words() {
    struct Controls;
    impl Reader for Controls {
        fn count(&self) -> u32 {
            4
        }
        fn installed(&self) -> Vec<Language> {
            vec![Language::En]
        }
        fn render(&self, index: usize) -> Result<Raster, Status> {
            let png = fs::read(input().join(format!("page-{}.png", index + 1))).unwrap();
            portable::Portable::open(&png, None).unwrap().render(0)
        }
        fn recognize(&self, frame: &Raster, _: Language) -> Result<Ocr, Status> {
            let name = format!("{:x}.tsv", Sha256::digest(&frame.rgb));
            let rows = fs::read_to_string(input().join(name)).unwrap();
            let mut words = vec![];
            for line in rows.lines().skip(1) {
                let cols: Vec<_> = line.split('\t').collect();
                if cols[0] == "5" {
                    words.push(OcrWord {
                        text: cols[11].into(),
                        line: cols[4].parse().unwrap(),
                        x: cols[6].parse().unwrap(),
                        y: cols[7].parse().unwrap(),
                        w: cols[8].parse().unwrap(),
                        h: cols[9].parse().unwrap(),
                    })
                }
            }
            Ok(Ocr { words, angle: 0. })
        }
    }
    let data = fs::read(input().join("mixed.pdf")).unwrap();
    let pdf = Pdf::open(&data).unwrap();
    let scan = read_pages(&Controls, Some(&pdf), 0, None, 60, &|| true).unwrap();
    check_mixed(&scan);
    let amount = &scan.pages[1].rows[1].cells[3];
    let source = Controls.render(1).unwrap().crop(amount.original);
    let aligned = Controls.render(2).unwrap().crop(amount.area);
    assert_eq!(source.align(90, 0.).unwrap().rgb, aligned.rgb);
}
