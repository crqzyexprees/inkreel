//! Comic files read from disk: CBZ (also used for Downloads), image folders, CBR/CB7/CBT, PDF and
//! EPUB comics. EPUB novels only give their cover here; `crate::novel` shows them.
//! Each book lists its pages by name; the reader and the cover loader ask for pages by that name.
//! All functions except [`Book::prepare`] block, so call them from `spawn_blocking`.

pub mod archive;
pub mod epub;
pub mod pdf;
pub mod repack;

use std::path::PathBuf;

use inkreel_core::local::{Kind, LocalItem};

use crate::pages::{self, DecodedPage};

#[derive(Clone, Debug)]
pub enum Book {
    Cbz(PathBuf),
    Folder(PathBuf),
    /// CBR, CB7 or CBT (unpacked through libarchive).
    Archive(PathBuf),
    Pdf(PathBuf),
    Epub(PathBuf),
}

impl Book {
    pub fn from_local(item: &LocalItem) -> Result<Self, String> {
        let p = item.path.clone();
        Ok(match item.kind {
            Kind::Cbz => Book::Cbz(p),
            Kind::Folder => Book::Folder(p),
            Kind::Pdf => Book::Pdf(p),
            Kind::Epub => Book::Epub(p),
            // Many .cbr files are really ZIPs with the wrong extension; those open like a CBZ.
            Kind::Cbr if is_zip(&p) => Book::Cbz(p),
            Kind::Cbr | Kind::Cb7 | Kind::Cbt => Book::Archive(p),
        })
    }

    /// One-time setup before the first page (PDF: fetch the PDF engine if it isn't installed).
    pub async fn prepare(&self) -> Result<(), String> {
        match self {
            Book::Pdf(_) => pdf::ensure().await,
            _ => Ok(()),
        }
    }

    /// Page names in reading order.
    pub fn pages(&self) -> Result<Vec<String>, String> {
        match self {
            Book::Cbz(p) => crate::downloads::cbz_pages(p),
            Book::Folder(p) => crate::screens::local::folder_pages(p),
            Book::Archive(p) => archive::pages(p),
            Book::Pdf(p) => Ok((1..=pdf::page_count(p)?).map(|i| i.to_string()).collect()),
            Book::Epub(p) => epub::pages(p),
        }
    }

    /// One page, decoded and scaled to at most `width` pixels wide.
    pub fn page(&self, name: &str, width: u32) -> Result<DecodedPage, String> {
        match self {
            Book::Pdf(p) => Ok(pages::from_image(pdf::render(p, pdf_index(name)?, width)?, width)),
            _ => pages::decode(&self.raw(name)?, width),
        }
    }

    /// The first page as an image (for covers).
    pub fn first_page(&self, width: u32) -> Result<image::DynamicImage, String> {
        match self {
            Book::Pdf(p) => return pdf::render(p, 0, width),
            Book::Archive(p) => return image::load_from_memory(&archive::first_page(p)?).map_err(|e| format!("bad cover image: {e}")),
            _ => {}
        }
        let pages = match (self, self.pages()) {
            (Book::Epub(p), Err(e)) if e == epub::NOVEL => {
                return image::load_from_memory(&epub::cover(p)?).map_err(|e| format!("bad cover image: {e}"));
            }
            (_, r) => r?,
        };
        let first = pages.into_iter().next().ok_or("this book has no pages")?;
        image::load_from_memory(&self.raw(&first)?).map_err(|e| format!("bad cover image: {e}"))
    }

    fn raw(&self, name: &str) -> Result<Vec<u8>, String> {
        match self {
            Book::Cbz(p) | Book::Epub(p) => crate::downloads::cbz_read(p, name),
            Book::Archive(p) => archive::read(p, name),
            Book::Folder(dir) => std::fs::read(dir.join(name)).map_err(|e| format!("couldn't read {name}: {e}")),
            Book::Pdf(_) => Err("PDF pages are rendered, not read".into()),
        }
    }
}

fn is_zip(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 4];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok() && magic == *b"PK\x03\x04"
}

fn pdf_index(name: &str) -> Result<usize, String> {
    name.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).ok_or_else(|| format!("bad PDF page {name}"))
}
