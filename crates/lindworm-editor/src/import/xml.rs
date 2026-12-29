//! Reads the XML of Tiled into the shape of its JSON, so that one reader is enough for
//! both. Numbers stay texts, which the reader accepts as well.

use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use serde_json::{Map, Value, json};

/// A tag with all that is in it.
#[derive(Default)]
struct Element {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<Element>,
    text: String,
}

/// Turns a `.tmx`, `.tsx` or `.tx` file into what the same file is as JSON.
pub fn to_json(text: &str) -> Result<Value, String> {
    let root = parse(text)?;
    undamaged(&root, None)?;
    match root.name.as_str() {
        "map" => Ok(map(&root)),
        "tileset" => Ok(tileset(&root)),
        "template" => Ok(template(&root)),
        other => Err(format!("`{other}` is no map, tileset or template of Tiled")),
    }
}

/// The numbers that become tiles or shapes must be numbers. A damaged one would be read as
/// zero below, and the map would be imported with holes where the damage was, so it is
/// refused here instead.
fn undamaged(element: &Element, inherited: Option<&str>) -> Result<(), String> {
    // A chunk has no encoding of its own: it is read with the one of the data around it.
    let encoding = match element.name.as_str() {
        "data" => element.get("encoding"),
        _ => inherited,
    };
    match element.name.as_str() {
        "data" | "chunk" if encoding == Some("csv") => {
            let words = element.text.split(',').map(str::trim).filter(|word| !word.is_empty());
            for word in words {
                word.parse::<u32>().map_err(|_| format!("`{word}` is no tile of a layer"))?;
            }
        }
        "tile" => {
            if let Some(gid) = element.get("gid") {
                gid.parse::<u32>().map_err(|_| format!("`{gid}` is no tile"))?;
            }
        }
        "polygon" | "polyline" => {
            if let Some(points) = element.get("points") {
                for pair in points.split_whitespace() {
                    let point = || {
                        let (x, y) = pair.split_once(',')?;
                        x.parse::<f64>().ok()?;
                        y.parse::<f64>().ok()
                    };
                    if point().is_none() {
                        return Err(format!("`{pair}` is no point of a shape"));
                    }
                }
            }
        }
        _ => {}
    }
    for child in &element.children {
        undamaged(child, encoding)?;
    }
    Ok(())
}

/// How many tags can be inside of each other, which is what the JSON of the same files
/// allows. What reads them goes down one call for each.
const DEEPEST: usize = 128;

fn parse(text: &str) -> Result<Element, String> {
    let mut reader = Reader::from_str(text);
    let mut open = vec![Element::default()];
    loop {
        let event = reader.read_event().map_err(|error| format!("damaged XML: {error}"))?;
        match event {
            Event::Start(tag) if open.len() > DEEPEST => {
                let name = String::from_utf8_lossy(tag.name().as_ref()).into_owned();
                return Err(format!("`{name}` is nested more than {DEEPEST} deep"));
            }
            Event::Start(tag) => open.push(element(&tag)?),
            Event::Empty(tag) => put(&mut open, element(&tag)?),
            Event::End(_) => {
                let done = open.pop().unwrap_or_default();
                put(&mut open, done);
            }
            Event::Text(content) => {
                let content = content.decode().map_err(|error| error.to_string())?;
                add_text(&mut open, &content);
            }
            Event::CData(content) => {
                let content = content.decode().map_err(|error| error.to_string())?;
                add_text(&mut open, &content);
            }
            Event::GeneralRef(reference) => add_text(&mut open, &entity(&reference)?),
            Event::Eof => break,
            _ => {}
        }
    }
    let root = open.pop().filter(|_| open.is_empty());
    let root = root.and_then(|root| root.children.into_iter().next());
    root.ok_or_else(|| "damaged XML: a tag is not closed".to_owned())
}

/// What `&amp;` and the like stand for.
fn entity(reference: &BytesRef) -> Result<String, String> {
    if let Some(character) = reference.resolve_char_ref().map_err(|error| error.to_string())? {
        return Ok(character.to_string());
    }
    let name = reference.decode().map_err(|error| error.to_string())?;
    let known = quick_xml::escape::resolve_predefined_entity(&name);
    Ok(known.map_or_else(|| format!("&{name};"), str::to_owned))
}

fn element(tag: &BytesStart) -> Result<Element, String> {
    let name = String::from_utf8_lossy(tag.name().as_ref()).into_owned();
    let mut attributes = Vec::new();
    for attribute in tag.attributes() {
        let attribute = attribute.map_err(|error| format!("damaged XML: {error}"))?;
        let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
        let value = attribute.normalized_value(XmlVersion::Implicit1_0);
        let value = value.map_err(|error| format!("damaged XML: {error}"))?;
        attributes.push((key, value.into_owned()));
    }
    Ok(Element { name, attributes, ..Element::default() })
}

fn put(open: &mut [Element], element: Element) {
    if let Some(outer) = open.last_mut() {
        outer.children.push(element);
    }
}

fn add_text(open: &mut [Element], text: &str) {
    if let Some(element) = open.last_mut() {
        element.text.push_str(text);
    }
}

impl Element {
    fn get(&self, name: &str) -> Option<&str> {
        let (_, value) = self.attributes.iter().find(|(key, _)| key == name)?;
        Some(value)
    }

    fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|child| child.name == name)
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.children.iter().filter(move |child| child.name == name)
    }

    /// Its attributes as they are, under the same names.
    fn attributes(&self) -> Map<String, Value> {
        let pairs = self.attributes.iter();
        pairs.map(|(key, value)| (key.clone(), Value::from(value.as_str()))).collect()
    }
}

fn map(element: &Element) -> Value {
    let mut map = element.attributes();
    map.insert("type".to_owned(), "map".into());
    let tilesets: Vec<Value> = element.all("tileset").map(tileset).collect();
    map.insert("tilesets".to_owned(), tilesets.into());
    map.insert("layers".to_owned(), layers(element).into());
    insert_properties(&mut map, element);
    map.into()
}

/// All kinds of layers, in the order of the file.
fn layers(element: &Element) -> Vec<Value> {
    let kind = |name: &str| match name {
        "layer" => Some("tilelayer"),
        "objectgroup" => Some("objectgroup"),
        "imagelayer" => Some("imagelayer"),
        "group" => Some("group"),
        _ => None,
    };
    let found = element.children.iter();
    let found = found.filter_map(|child| Some((child, kind(&child.name)?)));
    found.map(|(child, kind)| layer(child, kind)).collect()
}

fn layer(element: &Element, kind: &str) -> Value {
    let mut layer = element.attributes();
    layer.insert("type".to_owned(), kind.into());
    insert_properties(&mut layer, element);
    match kind {
        "group" => {
            layer.insert("layers".to_owned(), layers(element).into());
        }
        "objectgroup" => {
            let objects: Vec<Value> = element.all("object").map(object).collect();
            layer.insert("objects".to_owned(), objects.into());
        }
        "imagelayer" => {
            if let Some(image) = element.child("image") {
                insert_image(&mut layer, image);
            }
        }
        _ => {
            if let Some(data) = element.child("data") {
                insert_data(&mut layer, data);
            }
        }
    }
    layer.into()
}

/// The tiles of a layer, which are in one piece or, for maps without an end, in chunks.
fn insert_data(layer: &mut Map<String, Value>, data: &Element) {
    let encoding = data.get("encoding");
    for key in ["encoding", "compression"] {
        if let Some(value) = data.get(key) {
            layer.insert(key.to_owned(), value.into());
        }
    }
    let chunks: Vec<Value> = data
        .all("chunk")
        .map(|chunk| {
            let mut values = chunk.attributes();
            values.insert("data".to_owned(), cells(chunk, encoding));
            values.into()
        })
        .collect();
    if chunks.is_empty() {
        layer.insert("data".to_owned(), cells(data, encoding));
    } else {
        layer.insert("chunks".to_owned(), chunks.into());
    }
}

/// A list of numbers, or the text of a packed one.
fn cells(element: &Element, encoding: Option<&str>) -> Value {
    match encoding {
        Some("base64") => element.text.trim().into(),
        Some("csv") => {
            let numbers = element.text.split(',').map(str::trim).filter(|word| !word.is_empty());
            let numbers = numbers.map(|word| Value::from(word.parse::<u32>().unwrap_or(0)));
            numbers.collect::<Vec<_>>().into()
        }
        _ => {
            let gid = |tile: &Element| tile.get("gid").and_then(|gid| gid.parse::<u32>().ok());
            let tiles = element.all("tile").map(|tile| Value::from(gid(tile).unwrap_or(0)));
            tiles.collect::<Vec<_>>().into()
        }
    }
}

fn object(element: &Element) -> Value {
    let mut object = element.attributes();
    insert_properties(&mut object, element);
    for flag in ["ellipse", "point", "capsule"] {
        if element.child(flag).is_some() {
            object.insert(flag.to_owned(), true.into());
        }
    }
    for shape in ["polygon", "polyline"] {
        if let Some(found) = element.child(shape) {
            object.insert(shape.to_owned(), points(found.get("points").unwrap_or_default()));
        }
    }
    if let Some(text) = element.child("text") {
        let mut values = text.attributes();
        values.insert("text".to_owned(), text.text.as_str().into());
        object.insert("text".to_owned(), values.into());
    }
    object.into()
}

/// Such as `0,0 16,0 16,8`.
fn points(text: &str) -> Value {
    let number = |word: &str| word.parse::<f64>().unwrap_or(0.0);
    let points = text.split_whitespace().filter_map(|pair| pair.split_once(','));
    let points = points.map(|(x, y)| json!({ "x": number(x), "y": number(y) }));
    points.collect::<Vec<_>>().into()
}

fn tileset(element: &Element) -> Value {
    let mut tileset = element.attributes();
    if let Some(image) = element.child("image") {
        insert_image(&mut tileset, image);
    }
    if let Some(offset) = element.child("tileoffset") {
        tileset.insert("tileoffset".to_owned(), offset.attributes().into());
    }
    if let Some(grid) = element.child("grid") {
        tileset.insert("grid".to_owned(), grid.attributes().into());
    }
    insert_properties(&mut tileset, element);
    let tiles: Vec<Value> = element.all("tile").map(tile).collect();
    tileset.insert("tiles".to_owned(), tiles.into());
    tileset.into()
}

fn tile(element: &Element) -> Value {
    let mut tile = element.attributes();
    if let Some(image) = element.child("image") {
        insert_image(&mut tile, image);
    }
    if let Some(shapes) = element.child("objectgroup") {
        tile.insert("objectgroup".to_owned(), layer(shapes, "objectgroup"));
    }
    if let Some(animation) = element.child("animation") {
        let frames = animation.all("frame").map(|frame| Value::from(frame.attributes()));
        tile.insert("animation".to_owned(), frames.collect::<Vec<_>>().into());
    }
    insert_properties(&mut tile, element);
    tile.into()
}

/// An image has its path and size next to what it belongs to in JSON.
fn insert_image(values: &mut Map<String, Value>, image: &Element) {
    let keys = [("source", "image"), ("width", "imagewidth"), ("height", "imageheight")];
    for (from, to) in keys.into_iter().chain([("trans", "transparentcolor")]) {
        if let Some(value) = image.get(from) {
            values.insert(to.to_owned(), value.into());
        }
    }
}

fn insert_properties(values: &mut Map<String, Value>, element: &Element) {
    if let Some(properties) = element.child("properties") {
        let found: Vec<Value> = properties.all("property").map(property).collect();
        values.insert("properties".to_owned(), found.into());
    }
}

fn property(element: &Element) -> Value {
    let mut values = element.attributes();
    let kind = element.get("type").unwrap_or("string");
    // A long text is inside of the tag.
    let text = element.get("value").unwrap_or(element.text.as_str());
    let value = match kind {
        "int" | "object" => text.parse::<i64>().map_or(Value::Null, Value::from),
        "float" => text.parse::<f64>().map_or(Value::Null, Value::from),
        "bool" => Value::from(text == "true"),
        "class" => {
            let members = element
                .child("properties")
                .into_iter()
                .flat_map(|found| found.all("property").map(property));
            let pairs = members.filter_map(|member| {
                Some((member.get("name")?.as_str()?.to_owned(), member.get("value")?.clone()))
            });
            Value::from(pairs.collect::<Map<_, _>>())
        }
        _ => Value::from(text),
    };
    values.insert("value".to_owned(), value);
    values.into()
}

fn template(element: &Element) -> Value {
    let mut template = element.attributes();
    template.insert("type".to_owned(), "template".into());
    if let Some(found) = element.child("tileset") {
        template.insert("tileset".to_owned(), tileset(found));
    }
    if let Some(found) = element.child("object") {
        template.insert("object".to_owned(), object(found));
    }
    template.into()
}
