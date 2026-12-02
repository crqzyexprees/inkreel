//! EPUB comics: the pictures of each spine document, in spine order. EPUBs that are mostly text
//! (novels) are refused here; they open in the novel reader instead (`crate::novel`).

use std::{collections::HashMap, io::Read, path::Path};

/// Returned by [`pages`] for novels; the reader then hands the book to the novel reader.
pub const NOVEL: &str = "This EPUB is a novel (text), so it opens in the novel reader";

/// A spine document counts as a comic page if it has a picture and little text.
const MAX_PAGE_TEXT: usize = 300;

type Zip = zip::ZipArchive<std::io::BufReader<std::fs::File>>;

fn read(zip: &mut Zip, name: &str) -> Result<String, String> {
    let mut entry = zip.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    let mut s = String::new();
    entry.read_to_string(&mut s).map_err(|e| format!("{name}: {e}"))?;
    Ok(s)
}

/// The zip and its package document (path, text).
fn package(path: &Path) -> Result<(Zip, String, String), String> {
    let file = std::fs::File::open(path).map_err(|e| format!("couldn't open {}: {e}", path.display()))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| format!("not a valid EPUB: {e}"))?;
    let container = read(&mut zip, "META-INF/container.xml")?;
    let opf_path = xml(&container)?
        .descendants()
        .find(|n| n.has_tag_name_local("rootfile"))
        .and_then(|n| n.attribute("full-path"))
        .map(str::to_owned)
        .ok_or("the EPUB has no package file")?;
    let opf_src = read(&mut zip, &opf_path)?;
    Ok((zip, opf_path, opf_src))
}

/// A novel's cover picture: the EPUB 3 `cover-image`, else the EPUB 2 `<meta name="cover">`.
pub fn cover(path: &Path) -> Result<Vec<u8>, String> {
    let (mut zip, opf_path, opf_src) = package(path)?;
    let opf = xml(&opf_src)?;
    let base = parent(&opf_path);
    let items: Vec<_> = opf.descendants().filter(|n| n.has_tag_name_local("item")).collect();
    let by_property =
        items.iter().find(|n| n.attribute("properties").is_some_and(|p| p.split_whitespace().any(|p| p == "cover-image")));
    let meta_id = opf
        .descendants()
        .find(|n| n.has_tag_name_local("meta") && n.attribute("name") == Some("cover"))
        .and_then(|n| n.attribute("content"));
    let by_meta = meta_id.and_then(|id| items.iter().find(|n| n.attribute("id") == Some(id)));
    let declared = by_property
        .or(by_meta)
        .filter(|n| n.attribute("media-type").is_some_and(|m| m.starts_with("image/")))
        .and_then(|n| n.attribute("href"))
        .map(|href| resolve(&base, href));
    let name = match declared {
        Some(name) => name,
        // No declared cover: the first picture in the first few spine documents.
        None => {
            let docs: HashMap<&str, String> = items
                .iter()
                .filter_map(|n| Some((n.attribute("id")?, resolve(&base, n.attribute("href")?))))
                .collect();
            let spine: Vec<String> = opf
                .descendants()
                .filter(|n| n.has_tag_name_local("itemref"))
                .filter_map(|n| docs.get(n.attribute("idref")?).cloned())
                .take(3)
                .collect();
            spine
                .iter()
                .find_map(|href| read(&mut zip, href).ok().and_then(|doc| pictures(&doc, &parent(href)).into_iter().next()))
                .ok_or("this EPUB has no cover picture")?
        }
    };
    let mut entry = zip.by_name(&name).map_err(|e| format!("{name}: {e}"))?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).map_err(|e| format!("{name}: {e}"))?;
    Ok(bytes)
}

/// Picture entries in reading order.
pub fn pages(path: &Path) -> Result<Vec<String>, String> {
    let (mut zip, opf_path, opf_src) = package(path)?;
    let opf = xml(&opf_src)?;
    let base = parent(&opf_path);

    let prepaginated = opf.descendants().any(|n| {
        n.has_tag_name_local("meta")
            && n.attribute("property") == Some("rendition:layout")
            && n.text().is_some_and(|t| t.trim() == "pre-paginated")
    });
    let manifest: HashMap<&str, (String, &str)> = opf
        .descendants()
        .filter(|n| n.has_tag_name_local("item"))
        .filter_map(|n| Some((n.attribute("id")?, (resolve(&base, n.attribute("href")?), n.attribute("media-type").unwrap_or("")))))
        .collect();
    let spine: Vec<&(String, &str)> = opf
        .descendants()
        .filter(|n| n.has_tag_name_local("itemref") && n.attribute("linear") != Some("no"))
        .filter_map(|n| manifest.get(n.attribute("idref")?))
        .collect();

    let mut out: Vec<String> = Vec::new();
    let (mut docs, mut picture_pages) = (0usize, 0usize);
    for (href, media) in spine {
        if media.starts_with("image/") {
            picture_pages += 1;
            docs += 1;
            out.push(href.clone());
            continue;
        }
        let Ok(doc) = read(&mut zip, href) else { continue };
        docs += 1;
        let pics = pictures(&doc, &parent(href));
        if !pics.is_empty() && visible_text_len(&doc) <= MAX_PAGE_TEXT {
            picture_pages += 1;
        }
        for p in pics {
            if out.last() != Some(&p) {
                out.push(p);
            }
        }
    }
    // Comics are (nearly) all picture pages; novels with a few illustrations are not.
    if out.is_empty() || (!prepaginated && picture_pages * 10 < docs * 7) {
        return Err(NOVEL.into());
    }
    let names: std::collections::HashSet<String> = zip.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).collect();
    out.retain(|p| names.contains(p));
    if out.is_empty() {
        return Err("this EPUB's pictures are missing".into());
    }
    Ok(out)
}

trait LocalName {
    fn has_tag_name_local(&self, name: &str) -> bool;
}

impl LocalName for roxmltree::Node<'_, '_> {
    fn has_tag_name_local(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }
}

fn xml(src: &str) -> Result<roxmltree::Document<'_>, String> {
    roxmltree::Document::parse_with_options(src, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() })
        .map_err(|e| format!("the EPUB is damaged: {e}"))
}

fn parent(path: &str) -> String {
    path.rsplit_once('/').map(|(d, _)| d.to_owned()).unwrap_or_default()
}

/// Join a relative, percent-encoded href onto a zip directory and normalise `.`/`..`.
fn resolve(base: &str, href: &str) -> String {
    let href = percent_decode(href.split(['#', '?']).next().unwrap_or(""));
    let mut parts: Vec<&str> = if href.starts_with('/') { Vec::new() } else { base.split('/').filter(|s| !s.is_empty()).collect() };
    for seg in href.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `src` of `<img>` and `href`/`xlink:href` of SVG `<image>`, resolved against `dir`.
/// Scanned as text: XHTML in the wild often has entities a strict XML parser rejects.
fn pictures(doc: &str, dir: &str) -> Vec<String> {
    let lower = doc.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find('<').map(|i| i + at) {
        let end = lower[i..].find('>').map_or(lower.len(), |e| e + i);
        let tag = &doc[i + 1..end];
        at = end;
        let name: String = tag.chars().take_while(|c| !c.is_whitespace() && *c != '/').collect::<String>().to_ascii_lowercase();
        let wanted: &[&str] = match name.as_str() {
            "img" => &["src"],
            "image" | "svg:image" => &["xlink:href", "href"],
            _ => continue,
        };
        let attrs = attributes(tag);
        if let Some(v) = wanted.iter().find_map(|w| attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(w)).map(|(_, v)| v)) {
            out.push(resolve(dir, &unescape(v)));
        }
    }
    out
}

fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = tag.split_once(char::is_whitespace).map_or("", |(_, r)| r);
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim().rsplit(char::is_whitespace).next().unwrap_or("").to_owned();
        let after = rest[eq + 1..].trim_start();
        let (value, next) = match after.chars().next() {
            Some(q @ ('"' | '\'')) => match after[1..].find(q) {
                Some(close) => (&after[1..1 + close], &after[close + 2..]),
                None => (&after[1..], ""),
            },
            _ => after.split_once(char::is_whitespace).unwrap_or((after, "")),
        };
        out.push((key, value.to_owned()));
        rest = next;
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">")
}

/// Characters of text inside `<body>`, ignoring tags and whitespace.
fn visible_text_len(doc: &str) -> usize {
    let body = doc.to_ascii_lowercase().find("<body").map_or(doc, |i| &doc[i..]);
    let mut in_tag = false;
    body.chars()
        .filter(|&c| {
            match c {
                '<' => in_tag = true,
                '>' => {
                    in_tag = false;
                    return false;
                }
                _ => {}
            }
            !in_tag && !c.is_whitespace()
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn epub(dir: &Path, name: &str, docs: &[(&str, &str)], extra: &[(&str, &[u8])]) -> std::path::PathBuf {
        let path = dir.join(name);
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("mimetype", o).unwrap();
        z.write_all(b"application/epub+zip").unwrap();
        z.start_file("META-INF/container.xml", o).unwrap();
        z.write_all(br#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#).unwrap();
        let items: String = docs.iter().enumerate().map(|(i, (h, _))| format!(r#"<item id="d{i}" href="{h}" media-type="application/xhtml+xml"/>"#)).collect();
        let refs: String = (0..docs.len()).map(|i| format!(r#"<itemref idref="d{i}"/>"#)).collect();
        z.start_file("OEBPS/content.opf", o).unwrap();
        write!(z, r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><manifest>{items}</manifest><spine>{refs}</spine></package>"#).unwrap();
        for (h, body) in docs {
            z.start_file(format!("OEBPS/{}", percent_decode(h)), o).unwrap();
            write!(z, "<html><body>{body}</body></html>").unwrap();
        }
        for (n, b) in extra {
            z.start_file(*n, o).unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap();
        path
    }

    #[test]
    fn comic_pages_in_spine_order() {
        let dir = std::env::temp_dir().join(format!("inkreel-epub-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = epub(
            &dir,
            "comic.epub",
            &[
                ("text/p%201.xhtml", r#"<img src="../images/a%201.jpg" alt="x"/>"#),
                ("text/p2.xhtml", r#"<svg><image width="1" xlink:href="../images/b.png"/></svg>"#),
                ("p3.xhtml", "<IMG SRC='images/c.webp'>&nbsp;"),
            ],
            &[("OEBPS/images/a 1.jpg", b"1"), ("OEBPS/images/b.png", b"2"), ("OEBPS/images/c.webp", b"3")],
        );
        assert_eq!(pages(&p).unwrap(), ["OEBPS/images/a 1.jpg", "OEBPS/images/b.png", "OEBPS/images/c.webp"]);

        let long = "word ".repeat(400);
        let novel = epub(&dir, "novel.epub", &[("c.xhtml", r#"<img src="cover.jpg"/>"#), ("1.xhtml", &long), ("2.xhtml", &long)], &[("OEBPS/cover.jpg", b"1")]);
        assert_eq!(pages(&novel).unwrap_err(), NOVEL);
        // No declared cover: the first picture of the opening pages.
        assert_eq!(cover(&novel).unwrap(), b"1");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
