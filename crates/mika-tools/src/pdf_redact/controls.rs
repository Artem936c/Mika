//! Only dev/redaction_fixtures.py creates these synthetic inputs. The
//! portable integration test sends them to local programs over stdin.
use super::*;
use crate::pdf_verify::verify_redaction;
use std::{fs, path::PathBuf};
fn fixture(name: &str) -> Vec<u8> {
    let root = PathBuf::from(
        std::env::var_os("MIKA_REDACTION_CONTROLS").expect("MIKA_REDACTION_CONTROLS"),
    );
    fs::read(root.join(name)).unwrap()
}
fn build(pdf: &Pdf, source: &dyn Reader) -> Candidate {
    let review = inspect(pdf, source, &|| true).unwrap();
    let plan = review
        .find(&[tests::TOKEN.into()], &["017".into(), "96200".into()])
        .unwrap();
    assert!(plan.pages[0].text && plan.pages[0].field);
    assert!(plan.pages[1].image);
    assert!(plan.missing.is_empty());
    redact_copy(&review, &plan, &[], source, &|| true).unwrap()
}

#[cfg(windows)]
#[test]
#[ignore = "needs MIKA_REDACTION_CONTROLS and English Windows OCR"]
fn native_two_page_redaction_uses_a_fresh_windows_reader() {
    let candidate = page_layout::with_reader(fixture("source.pdf"), true, |source, pdf| {
        Ok(build(pdf.unwrap(), source))
    })
    .unwrap();
    let report = page_layout::with_reader(candidate.bytes.clone(), true, move |proof, _| {
        verify_redaction(&candidate.bytes, &candidate.expectations, proof, &|| true)
    })
    .unwrap();
    assert_eq!((report.pages, report.kept), (2, 2));
}

#[cfg(not(windows))]
mod reference {
    use super::*;
    use crate::{
        page_layout::{Ocr, Status},
        sys::OcrWord,
    };
    use std::{
        io::Write,
        process::{Command, Stdio},
    };

    fn run(program: &str, flags: &[&str], input: &[u8]) -> Vec<u8> {
        let mut command = Command::new(program)
            .args(flags)
            .env("OMP_THREAD_LIMIT", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        command.stdin.take().unwrap().write_all(input).unwrap();
        let output = command.wait_with_output().unwrap();
        assert!(output.status.success());
        output.stdout
    }

    fn ppm(frame: &Raster) -> Vec<u8> {
        let mut bytes = format!("P6\n{} {}\n255\n", frame.w, frame.h).into_bytes();
        bytes.extend_from_slice(&frame.rgb);
        bytes
    }

    struct Reference<'a>(&'a [u8], u32);
    impl Reader for Reference<'_> {
        fn count(&self) -> u32 {
            self.1
        }
        fn installed(&self) -> Vec<Language> {
            vec![Language::En]
        }
        fn render(&self, index: usize) -> Result<Raster, Status> {
            let n = (index + 1).to_string();
            let image = run(
                "pdftoppm",
                &["-singlefile", "-scale-to", "1680", "-f", &n, "-l", &n, "-"],
                self.0,
            );
            let mut parts = image.splitn(4, |&b| b == b'\n');
            assert_eq!(parts.next(), Some(b"P6".as_slice()));
            let mut size = std::str::from_utf8(parts.next().unwrap())
                .unwrap()
                .split_whitespace()
                .map(|n| n.parse::<u32>().unwrap());
            assert_eq!(parts.next(), Some(b"255".as_slice()));
            Raster::new(
                size.next().unwrap(),
                size.next().unwrap(),
                parts.next().unwrap().to_vec(),
            )
        }
        fn recognize(&self, frame: &Raster, _language: Language) -> Result<Ocr, Status> {
            let tsv = run(
                "tesseract",
                &["stdin", "stdout", "-l", "eng", "--psm", "6", "tsv"],
                &ppm(frame),
            );
            let mut words = vec![];
            for line in std::str::from_utf8(&tsv).unwrap().lines().skip(1) {
                let row = line.split('\t').collect::<Vec<_>>();
                if row[0] == "5" {
                    words.push(OcrWord {
                        text: row[11].to_owned(),
                        line: row[4].parse().unwrap(),
                        x: row[6].parse().unwrap(),
                        y: row[7].parse().unwrap(),
                        w: row[8].parse().unwrap(),
                        h: row[9].parse().unwrap(),
                    })
                }
            }
            Ok(Ocr { words, angle: 0. })
        }
    }

    #[test]
    #[ignore = "needs MIKA_REDACTION_CONTROLS, a new MIKA_REDACTION_RESULTS, Poppler and Tesseract"]
    fn external_redaction_resists_recovery_in_saved_copy() {
        let original = fixture("source.pdf");
        let source = Reference(&original, 2);
        let clean = build(&Pdf::open(&original).unwrap(), &source);
        let bad = fixture("covered.pdf");
        assert!(
            verify_redaction(&bad, &clean.expectations, &Reference(&bad, 2), &|| true).is_err()
        );
        let proof = Reference(&clean.bytes, 2);
        let checked =
            verify_redaction(&clean.bytes, &clean.expectations, &proof, &|| true).unwrap();
        let out = PathBuf::from(
            std::env::var_os("MIKA_REDACTION_RESULTS").expect("MIKA_REDACTION_RESULTS"),
        );
        fs::create_dir(&out).unwrap();
        fs::write(out.join("clean.pdf"), clean.bytes).unwrap();
        fs::write(
            out.join("coverage.json"),
            serde_json::to_vec_pretty(&checked).unwrap(),
        )
        .unwrap();
    }

    #[test]
    #[ignore = "needs MIKA_PDF_RESULTS, MIKA_TEST_EXAMPLES, MIKA_REDACTION_CHAIN, Poppler and Tesseract"]
    fn external_assembled_and_flat_controls_keep_the_order_details() {
        let dir = |name: &str| PathBuf::from(std::env::var_os(name).expect(name));
        let batch = dir("MIKA_PDF_RESULTS").join("review.pdf");
        let plain = dir("MIKA_TEST_EXAMPLES").join("04_Формы/Заполнено.pdf");
        let out = dir("MIKA_REDACTION_CHAIN");
        let mut ready = vec![];
        for (path, pages, value, name) in [
            (batch, 4, "Май", "assembled.pdf"),
            (plain, 1, "office-17@example.invalid", "flat.pdf"),
        ] {
            let data = fs::read(path).unwrap();
            let reader = Reference(&data, pages);
            let review = inspect(&Pdf::open(&data).unwrap(), &reader, &|| true).unwrap();
            let plan = review
                .find(&[value.into()], &["017".into(), "96200".into()])
                .unwrap();
            let extra = if pages == 1 {
                vec![Extra {
                    page: 1,
                    target: 0,
                    area: [85, 602, 390, 52],
                }]
            } else {
                vec![]
            };
            let copy = redact_copy(&review, &plan, &extra, &reader, &|| true).unwrap();
            let proof = Reference(&copy.bytes, pages);
            let checked =
                verify_redaction(&copy.bytes, &copy.expectations, &proof, &|| true).unwrap();
            assert_eq!((checked.kept, checked.pages), (2, pages as usize));
            ready.push((name, copy.bytes));
        }
        fs::create_dir(&out).unwrap();
        for (name, bytes) in ready {
            fs::write(out.join(name), bytes).unwrap()
        }
    }
}
