//! Accept only a single catalog, a flat page tree, and three objects per
//! page. Neither a comment outside a stream nor unused dictionary entries,
//! orphans, earlier revisions or a second image payload are allowed.
use super::*;
use crate::pdf_pages::encode_pdf;
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use lopdf::{dictionary, Dictionary, Document, Object, Stream};
use std::io::{Read, Write};

fn item<T>(v: lopdf::Result<T>) -> Check<T> {
    v.map_err(|_| BLOCK)
}
fn same(left: &Dictionary, right: &Dictionary) -> bool {
    left.len() == right.len()
        && right
            .iter()
            .all(|(key, value)| left.get(key).is_ok_and(|v| v == value))
}

pub(super) fn reopen(bytes: &[u8], pages: usize) -> Check<Pdf> {
    let mut pdf = Pdf::open(bytes).map_err(|_| BLOCK)?;
    let count = (2 + pages * 3) as u32;
    let doc = &mut pdf.doc;
    require(
        !pdf.signed
            && doc.version == "1.4"
            && doc.binary_mark == Document::new().binary_mark
            && doc.max_id == count
            && doc.objects.len() == count as usize
            && pdf.ids.len() == pages,
    )?;
    let root = (1, 0);
    let tree = (2, 0);
    require(same(
        &doc.trailer,
        &dictionary! {"Root"=>root,"Size"=>(count+1)as i64},
    ))?;
    require(same(
        item(doc.get_dictionary(root))?,
        &dictionary! {"Type"=>"Catalog","Pages"=>tree},
    ))?;
    let pages_list = (0..pages)
        .map(|n| Object::Reference((5 + n as u32 * 3, 0)))
        .collect::<Vec<_>>();
    require(same(
        item(doc.get_dictionary(tree))?,
        &dictionary! {"Type"=>"Pages","Count"=>pages as i64,"Kids"=>pages_list},
    ))?;
    // Parsing alone would miss bytes the xref does not point to.
    require(encode_pdf(doc).map_err(|_| BLOCK)? == bytes)?;
    Ok(pdf)
}

fn decode(image: &Stream, page: &Page) -> Check<Raster> {
    require(same(
        &image.dict,
        &dictionary! {
            "Type"=>"XObject","Subtype"=>"Image","Width"=>page.width as i64,"Height"=>page.height as i64,
            "BitsPerComponent"=>8,"ColorSpace"=>"DeviceRGB","Filter"=>"FlateDecode","Length"=>image.content.len()as i64
        },
    ))?;
    let len = (page.width * page.height * 3) as usize;
    let mut rgb = Vec::with_capacity(len);
    ZlibDecoder::new(&image.content[..])
        .take(len as u64 + 1)
        .read_to_end(&mut rgb)
        .map_err(|_| BLOCK)?;
    require(rgb.len() == len && <[u8; 32]>::from(Sha256::digest(&rgb)) == page.pixels)?;
    // Re-encode to rule out a payload following the end of the deflate
    // stream, including a second member with inaccessible original pixels.
    let mut encoded = ZlibEncoder::new(vec![], Compression::default());
    encoded.write_all(&rgb).map_err(|_| BLOCK)?;
    require(encoded.finish().map_err(|_| BLOCK)? == image.content)?;
    Raster::new(page.width, page.height, rgb).map_err(|_| BLOCK)
}

pub(super) fn pixels(pdf: &Pdf, index: usize, expected: &Page) -> Check<Raster> {
    let doc = &pdf.doc;
    let id = index as u32 * 3 + 3;
    let image = (id, 0);
    let content = (id + 1, 0);
    let page = (id + 2, 0);
    let (width, height) = expected.points;
    require(pdf.ids[index] == page)?;
    let mut attrs = item(doc.get_dictionary(page))?.clone();
    let bounds = attrs.remove(b"MediaBox").ok_or(BLOCK)?;
    let values = item(bounds.as_array())?;
    require(
        values.len() == 4
            && values
                .iter()
                .zip([0., 0., width, height])
                .all(|(v, n)| v.as_float_f64().is_ok_and(|x| x == n)),
    )?;
    require(same(
        &attrs,
        &dictionary! {
            "Type"=>"Page","Parent"=>(2,0),"Contents"=>content,
            "Resources"=>dictionary!{"XObject"=>dictionary!{"R"=>image}}
        },
    ))?;
    let body = item(doc.get_object(content).and_then(Object::as_stream))?;
    require(same(
        &body.dict,
        &dictionary! {"Length"=>body.content.len()as i64},
    ))?;
    require(body.content == format!("q\n{width} 0 0 {height} 0 0 cm\n/R Do\nQ\n").as_bytes())?;
    let layer = pdf.layer(index).ok_or(BLOCK)?;
    require(layer.image && layer.text.is_empty())?;
    decode(
        item(doc.get_object(image).and_then(Object::as_stream))?,
        expected,
    )
}
