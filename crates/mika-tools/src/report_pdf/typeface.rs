//! Font metrics and the exact Unicode map used by the local exporter.
use super::{Result, E};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use std::{collections::BTreeMap, fmt::Write};
use ttf_parser::Face;

pub(crate) struct Typeface {
    name: &'static str,
    bytes: &'static [u8],
    face: Face<'static>,
    // Widths are measured in exactly the 1/1000 em units used by the PDF.
    chars: BTreeMap<u16, (char, u16)>,
}
impl Typeface {
    pub fn new(bold: bool) -> Result<Self> {
        let (name, bytes) = if bold {
            ("DejaVuSans-Bold", dejavu::sans::bold())
        } else {
            ("DejaVuSans", dejavu::sans::regular())
        };
        let face = Face::parse(bytes, 0).map_err(|_| E::UnsupportedFont)?;
        Ok(Self {
            name,
            bytes,
            face,
            chars: BTreeMap::new(),
        })
    }
    fn code(&self, ch: char) -> Result<(u16, u16)> {
        let id = self
            .face
            .glyph_index(ch)
            .filter(|v| v.0 != 0)
            .ok_or(E::UnsupportedFont)?;
        let raw = self.face.glyph_hor_advance(id).ok_or(E::UnsupportedFont)?;
        let em = u32::from(self.face.units_per_em());
        let width = ((u32::from(raw) * 1000 + em / 2) / em) as u16;
        if width == 0 {
            return Err(E::UnsupportedFont);
        }
        Ok((id.0, width))
    }
    pub fn width(&self, text: &str, size: f64) -> Result<f64> {
        let mut sum = 0u32;
        for ch in text.chars() {
            sum += u32::from(self.code(ch)?.1)
        }
        Ok(sum as f64 * size / 1000.)
    }
    pub fn encode(&mut self, text: &str) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        for ch in text.chars() {
            let (id, w) = self.code(ch)?;
            if self.chars.insert(id, (ch, w)).is_some_and(|(v, _)| v != ch) {
                return Err(E::UnsupportedFont);
            }
            out.extend_from_slice(&id.to_be_bytes())
        }
        Ok(out)
    }
    fn map(&self) -> Vec<u8> {
        let mut map = String::from(concat!(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n",
            "/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n",
            "/CMapName /MikaUnicode def\n/CMapType 2 def\n",
            "1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n"
        ));
        for group in self.chars.iter().collect::<Vec<_>>().chunks(96) {
            writeln!(map, "{} beginbfchar", group.len()).unwrap();
            for (id, (ch, _)) in group {
                write!(map, "<{id:04X}> <").unwrap();
                for unit in ch.encode_utf16(&mut [0; 2]) {
                    write!(map, "{unit:04X}").unwrap()
                }
                map.push_str(">\n")
            }
            map.push_str("endbfchar\n")
        }
        map.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        map.into_bytes()
    }
    pub fn install(&self, doc: &mut Document) -> ObjectId {
        let mut file = Stream::new(
            dictionary! {"Length1"=>self.bytes.len() as i64},
            self.bytes.to_vec(),
        );
        let _ = file.compress();
        let file = doc.add_object(file);
        let bounds = self.face.global_bounding_box();
        let scaled =
            |i: i16| Object::Integer(i64::from(i) * 1000 / i64::from(self.face.units_per_em()));
        let font=doc.add_object(dictionary!{
            "Type"=>"FontDescriptor","FontName"=>self.name,"FontFile2"=>file,"Flags"=>32,
            "FontBBox"=>vec![scaled(bounds.x_min),scaled(bounds.y_min),scaled(bounds.x_max),scaled(bounds.y_max)],
            "ItalicAngle"=>0,"Ascent"=>scaled(self.face.ascender()),"Descent"=>scaled(self.face.descender()),
            "CapHeight"=>scaled(self.face.capital_height().unwrap_or(self.face.ascender())),
            "StemV"=>if self.face.is_bold(){130}else{80}
        });
        let mut widths = Vec::<Object>::new();
        for (&id, &(_, width)) in &self.chars {
            widths.push(i64::from(id).into());
            widths.push(Object::Array(vec![i64::from(width).into()]))
        }
        let cid=doc.add_object(dictionary!{
            "Type"=>"Font","Subtype"=>"CIDFontType2","BaseFont"=>self.name,
            "CIDSystemInfo"=>dictionary!{
                "Registry"=>Object::string_literal("Adobe"),"Ordering"=>Object::string_literal("Identity"),"Supplement"=>0
            },
            "FontDescriptor"=>font,"CIDToGIDMap"=>"Identity","W"=>widths
        });
        let unicode = doc.add_object(Stream::new(dictionary! {}, self.map()));
        doc.add_object(dictionary! {
            "Type"=>"Font","Subtype"=>"Type0","BaseFont"=>self.name,"Encoding"=>"Identity-H",
            "DescendantFonts"=>vec![Object::Reference(cid)],"ToUnicode"=>unicode
        })
    }
}
