//! Smaller copies of comic archives, losing nothing: every JPEG page is repacked as JPEG XL
//! with the data needed to rebuild the original file byte for byte. The reader's own file is
//! never touched: the result is always a new file, and each page is checked on the way in
//! (rebuilt in pure Rust and compared with the original) before it is accepted. Pages that
//! don't check out, or don't get smaller, are copied as they are.
//!
//! Packing needs libjxl's `cjxl` tool (BSD-3-Clause) on the PATH; opening the pages and
//! turning them back into JPEG needs nothing but Inkreel (jxl-oxide, MIT/Apache-2.0).

use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
};

use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub entries: usize,
    /// JPEG pages now stored as JPEG XL (each one verified bit-exact).
    pub repacked: usize,
    /// JPEG pages kept as they were (didn't verify, or didn't shrink).
    pub kept: usize,
    pub bytes_before: u64,
    pub bytes_after: u64,
}

/// True for a JPEG XL file (bare codestream or container).
pub fn is_jxl(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xff, 0x0a]) || bytes.starts_with(&[0, 0, 0, 0x0c, b'J', b'X', b'L', b' ', 0x0d, 0x0a, 0x87, 0x0a])
}

/// The original JPEG file inside a repacked page, byte for byte.
pub fn jpeg_back(jxl: &[u8]) -> Result<Vec<u8>, String> {
    let image = jxl_oxide::JxlImage::builder().read(jxl).map_err(|e| format!("couldn't read JPEG XL page: {e}"))?;
    let mut out = Vec::new();
    image.reconstruct_jpeg(&mut out).map_err(|e| format!("this page has no original JPEG inside: {e}"))?;
    Ok(out)
}

/// Decode a JPEG XL page for the reader.
pub fn decode(jxl: &[u8]) -> Result<image::DynamicImage, String> {
    // A repacked JPEG decodes fastest and most faithfully as the JPEG it was.
    if let Ok(jpeg) = jpeg_back(jxl)
        && let Ok(img) = image::load_from_memory(&jpeg)
    {
        return Ok(img);
    }
    let decoder = jxl_oxide::integration::JxlDecoder::new(std::io::Cursor::new(jxl)).map_err(|e| format!("couldn't read JPEG XL page: {e}"))?;
    image::DynamicImage::from_decoder(decoder).map_err(|e| format!("couldn't read JPEG XL page: {e}"))
}

/// `cjxl` from the PATH, if installed.
pub fn find_cjxl() -> Option<PathBuf> {
    let name = if cfg!(windows) { "cjxl.exe" } else { "cjxl" };
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

/// One JPEG to JPEG XL, verified: `None` when it can't be done bit-exactly or doesn't shrink.
pub fn pack_jpeg(cjxl: &Path, jpeg: &[u8], work: &Path) -> Option<Vec<u8>> {
    let (src, dst) = (work.join("in.jpg"), work.join("out.jxl"));
    let _ = std::fs::remove_file(&dst);
    std::fs::write(&src, jpeg).ok()?;
    let ok = Command::new(cjxl).arg(&src).arg(&dst).args(["--lossless_jpeg=1", "-e", "7", "--quiet"]).output().ok()?.status.success();
    let jxl = if ok { std::fs::read(&dst).ok()? } else { return None };
    (jxl.len() < jpeg.len() && jpeg_back(&jxl).is_ok_and(|back| back == jpeg)).then_some(jxl)
}

fn create_new(dst: &Path) -> Result<(PathBuf, std::fs::File), String> {
    if dst.exists() {
        return Err(format!("{} already exists; nothing was written", dst.display()));
    }
    let part = dst.with_extension("part");
    let file = std::fs::File::create(&part).map_err(|e| format!("couldn't create {}: {e}", part.display()))?;
    Ok((part, file))
}

fn rewrite(src: &Path, dst: &Path, mut page: impl FnMut(&str, Vec<u8>, &mut Report) -> (String, Vec<u8>)) -> Result<Report, String> {
    if src == dst {
        return Err("the copy can't replace the original".into());
    }
    let file = std::fs::File::open(src).map_err(|e| format!("couldn't open {}: {e}", src.display()))?;
    let mut zip = ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| format!("couldn't read this archive: {e}"))?;
    let (part, out) = create_new(dst)?;
    let mut w = ZipWriter::new(std::io::BufWriter::new(out));
    let mut report = Report::default();
    let run = (|| -> Result<(), String> {
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().map_err(|e| e.to_string())?.into_owned();
            let mut bytes = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut bytes).map_err(|e| format!("couldn't read {name}: {e}"))?;
            report.entries += 1;
            report.bytes_before += bytes.len() as u64;
            let (name, bytes) = page(&name, bytes, &mut report);
            report.bytes_after += bytes.len() as u64;
            // Pictures are already compressed; small text files (ComicInfo.xml) deflate.
            let picture = inkreel_core::local::is_image(Path::new(&name));
            let method = if picture { CompressionMethod::Stored } else { CompressionMethod::Deflated };
            w.start_file(name, SimpleFileOptions::default().compression_method(method)).map_err(|e| e.to_string())?;
            w.write_all(&bytes).map_err(|e| e.to_string())?;
        }
        w.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())
    })();
    match run.and_then(|()| std::fs::rename(&part, dst).map_err(|e| e.to_string())) {
        Ok(()) => Ok(report),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// Write `dst`, a copy of the CBZ/ZIP at `src` with its JPEG pages repacked. `src` is only read.
pub fn repack_cbz(src: &Path, dst: &Path, cjxl: &Path) -> Result<Report, String> {
    let work = std::env::temp_dir().join(format!("inkreel-repack-{}", std::process::id()));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = rewrite(src, dst, |name, bytes, report| {
        if !bytes.starts_with(&[0xff, 0xd8]) {
            return (name.to_owned(), bytes);
        }
        match pack_jpeg(cjxl, &bytes, &work) {
            Some(jxl) => {
                report.repacked += 1;
                (Path::new(name).with_extension("jxl").to_string_lossy().into_owned(), jxl)
            }
            None => {
                report.kept += 1;
                (name.to_owned(), bytes)
            }
        }
    });
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// The way back: write `dst` with every repacked page turned into its original JPEG bytes.
pub fn restore_cbz(src: &Path, dst: &Path) -> Result<Report, String> {
    rewrite(src, dst, |name, bytes, report| match is_jxl(&bytes).then(|| jpeg_back(&bytes)) {
        Some(Ok(jpeg)) => {
            report.repacked += 1;
            (Path::new(name).with_extension("jpg").to_string_lossy().into_owned(), jpeg)
        }
        _ => (name.to_owned(), bytes),
    })
}

/// `inkreel repack <in.cbz> <out.cbz>` and `inkreel restore <in.cbz> <out.cbz>`.
/// Returns the process exit code when the arguments were one of these commands.
pub fn cli(args: &[String]) -> Option<i32> {
    let (cmd, src, dst) = match args {
        [_, cmd, src, dst] if cmd == "repack" || cmd == "restore" => (cmd.as_str(), Path::new(src), Path::new(dst)),
        _ => return None,
    };
    let started = std::time::Instant::now();
    let result = if cmd == "repack" {
        match find_cjxl() {
            Some(cjxl) => repack_cbz(src, dst, &cjxl),
            None => Err("packing needs the cjxl tool from libjxl (for example: apt install libjxl-tools)".into()),
        }
    } else {
        restore_cbz(src, dst)
    };
    Some(match result {
        Ok(r) => {
            let pct = if r.bytes_before > 0 { 100.0 * (1.0 - r.bytes_after as f64 / r.bytes_before as f64) } else { 0.0 };
            println!(
                "{cmd}: {} files, {} pages converted, {} kept as they were; {} -> {} bytes ({pct:.1}% smaller) in {:.1}s; wrote {}",
                r.entries, r.repacked, r.kept, r.bytes_before, r.bytes_after, started.elapsed().as_secs_f64(), dst.display()
            );
            0
        }
        Err(e) => {
            eprintln!("{cmd}: {e}");
            1
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg() -> Vec<u8> {
        let img = image::RgbImage::from_fn(96, 64, |x, y| image::Rgb([(x * 2) as u8, (y * 3) as u8, ((x ^ y) * 5) as u8]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        out.into_inner()
    }

    fn cbz(path: &Path, files: &[(&str, &[u8])]) {
        let mut w = ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, bytes) in files {
            w.start_file(*name, SimpleFileOptions::default().compression_method(CompressionMethod::Stored)).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap();
    }

    fn entries(path: &Path) -> Vec<(String, Vec<u8>)> {
        let mut zip = ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut e = zip.by_index(i).unwrap();
                let mut b = Vec::new();
                e.read_to_end(&mut b).unwrap();
                (e.name().unwrap().into_owned(), b)
            })
            .collect()
    }

    #[test]
    fn repack_then_restore_gives_back_every_byte_and_leaves_the_original_alone() {
        let Some(cjxl) = find_cjxl() else {
            eprintln!("skipped: cjxl is not installed");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let (src, small, back) = (dir.path().join("a.cbz"), dir.path().join("a.jxl.cbz"), dir.path().join("a.back.cbz"));
        let page = jpeg();
        cbz(&src, &[("001.jpg", &page), ("sub/002.jpeg", &page), ("003.png", b"not a jpeg"), ("ComicInfo.xml", b"<ComicInfo/>")]);
        let before = std::fs::read(&src).unwrap();

        let r = repack_cbz(&src, &small, &cjxl).unwrap();
        assert_eq!((r.entries, r.repacked, r.kept), (4, 2, 0));
        assert!(r.bytes_after < r.bytes_before);
        assert_eq!(std::fs::read(&src).unwrap(), before, "the original must not change");
        let packed = entries(&small);
        assert_eq!(packed.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["001.jxl", "sub/002.jxl", "003.png", "ComicInfo.xml"]);
        assert!(is_jxl(&packed[0].1));
        assert_eq!(decode(&packed[0].1).unwrap().width(), 96);

        // An existing file is never overwritten.
        assert!(repack_cbz(&src, &small, &cjxl).is_err());
        assert!(repack_cbz(&src, &src, &cjxl).is_err());

        restore_cbz(&small, &back).unwrap();
        let restored = entries(&back);
        assert_eq!(restored[0], ("001.jpg".to_owned(), page.clone()));
        assert_eq!(restored[1], ("sub/002.jpg".to_owned(), page));
        assert_eq!(restored[2].1, b"not a jpeg");
    }

    #[test]
    fn a_plain_jxl_without_a_jpeg_inside_is_left_alone_on_restore() {
        assert!(!is_jxl(b"\xff\xd8\xff"));
        assert!(jpeg_back(b"\xff\x0a").is_err());
    }
}
