use super::*;
use lopdf::{dictionary, text_string};

fn add_kid(doc: &mut Document, parent: ObjectId, id: ObjectId) -> Result<()> {
    doc.get_dictionary_mut(parent)
        .and_then(|p| p.get_mut(b"Kids"))
        .and_then(Object::as_array_mut)
        .map_err(|_| Error::Write)?
        .push(Object::Reference(id));
    Ok(())
}

fn control(field: &Field) -> Dictionary {
    let name = field.path.last().expect("parsed partial field name");
    let mut d = dictionary! {"T"=>text_string(name),"Ff"=>field.flags};
    if field.kind.button() {
        d.set("FT", "Btn");
        d.set("V", Object::Name(field.value.as_bytes().to_vec()));
        return d;
    }
    d.set("V", text_string(&field.value));
    d.set("DA", Object::string_literal("0 g /Mika 12 Tf"));
    if field.kind == Kind::Text {
        d.set("FT", "Tx");
        if field.limit < 512 {
            d.set("MaxLen", field.limit as i64);
        }
    } else {
        d.set("FT", "Ch");
        d.set(
            "Opt",
            field
                .options
                .iter()
                .map(|o| {
                    if o.value == o.label {
                        text_string(&o.value)
                    } else {
                        Object::Array(vec![text_string(&o.value), text_string(&o.label)])
                    }
                })
                .collect::<Vec<_>>(),
        );
        if let Some(i) = field.options.iter().position(|o| o.value == field.value) {
            d.set("I", vec![Object::Integer(i as i64)]);
        }
    }
    d
}

fn widget(
    doc: &mut Document,
    ink: &mut Ink,
    field: &Field,
    item: &Widget,
    page: ObjectId,
) -> Result<Dictionary> {
    let mut d = dictionary! {
        "Type"=>"Annot","Subtype"=>"Widget","Rect"=>item.rect.object(),"F"=>4,"P"=>page
    };
    let (w, h) = (item.rect.width(), item.rect.height());
    if field.kind.button() {
        let blank = doc.add_object(appearance::button(w, h, field.kind, false)?);
        let marked = doc.add_object(appearance::button(w, h, field.kind, true)?);
        let mut normal = dictionary! {"Off"=>blank};
        normal.set(item.state.as_bytes(), marked);
        d.set("AP", dictionary! {"N"=>normal});
        let selected = if field.value == item.state {
            item.state.as_str()
        } else {
            "Off"
        };
        d.set("AS", Object::Name(selected.as_bytes().to_vec()));
    } else {
        let size = ((h - 2.) / 1.30).floor().min(12.);
        let normal = doc.add_object(ink.label(w, h, size, field.label(), true)?);
        d.set("AP", dictionary! {"N"=>normal});
    }
    Ok(d)
}

/// Build fresh controls from the reviewed values and new page numbers.
/// Never transplant source events, scripts, old appearances or submit URLs.
pub(crate) fn write(
    doc: &mut Document,
    ink: &mut Ink,
    fields: &[Field],
    pages: &[ObjectId],
) -> Result<ObjectId> {
    let mut roots = vec![];
    let mut groups = BTreeMap::new();
    let mut annotations = vec![vec![]; pages.len()];
    for field in fields {
        let mut parent = None;
        for level in 1..field.path.len() {
            let path = &field.path[..level];
            if let Some(id) = groups.get(path) {
                parent = Some(*id);
                continue;
            }
            let mut d =
                dictionary! {"T"=>text_string(&path[level-1]),"Kids"=>Object::Array(vec![])};
            if let Some(parent) = parent {
                d.set("Parent", parent);
            }
            let id = doc.add_object(d);
            if let Some(parent) = parent {
                add_kid(doc, parent, id)?
            } else {
                roots.push(Object::Reference(id))
            }
            groups.insert(path.to_vec(), id);
            parent = Some(id);
        }
        let id = doc.new_object_id();
        let mut d = control(field);
        if let Some(parent) = parent {
            d.set("Parent", parent);
            add_kid(doc, parent, id)?;
        } else {
            roots.push(Object::Reference(id))
        }
        let merged = field.widgets.len() == 1 && field.kind != Kind::Radio;
        let mut kids = vec![];
        for item in &field.widgets {
            let index = item.page as usize - 1;
            let mut annot = widget(doc, ink, field, item, pages[index])?;
            let aid = if merged {
                for (key, value) in annot {
                    d.set(key, value);
                }
                id
            } else {
                annot.set("Parent", id);
                let aid = doc.add_object(annot);
                kids.push(Object::Reference(aid));
                aid
            };
            annotations[index].push(Object::Reference(aid));
        }
        if !kids.is_empty() {
            d.set("Kids", kids)
        }
        doc.set_object(id, d);
    }
    for (i, annots) in annotations.into_iter().enumerate() {
        if !annots.is_empty() {
            doc.get_dictionary_mut(pages[i])
                .map_err(|_| Error::Write)?
                .set("Annots", annots);
        }
    }
    Ok(doc.add_object(dictionary! {
        "Fields"=>roots, "NeedAppearances"=>false,
        "DR"=>dictionary!{"Font"=>dictionary!{"Mika"=>ink.id}},
        "DA"=>Object::string_literal("0 g /Mika 12 Tf")
    }))
}
