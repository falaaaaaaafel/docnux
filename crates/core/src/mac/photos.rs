//! Photos in your folders that look nearly the same. macOS reads the pictures; `similar` compares them. The library of
//! the Photos app is one file here, like every library, and nothing looks inside.
use crate::dupes::Progress;
use crate::similar::{self, Group, Look, Photo, Small};
use crate::{paths, walk};
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColorSpace, CGContext, CGImage};
use objc2_image_io::*;
use rayon::prelude::*;
use std::ffi::c_void;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::Ordering;
use std::sync::Mutex;

/// What cameras and phones write, and what is saved from the web. Not the raw files of cameras: they are the original of
/// the photo next to them, and look just like it.
const KINDS: &[&str] = &["jpg", "jpeg", "heic", "heif", "png", "tif", "tiff", "webp", "avif"];
const LEAST: u64 = 100 << 10;
const MOST: u64 = 400 << 20;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C-unwind" {
    fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bits: usize, row: usize, space: Option<&CGColorSpace>, info: u32) -> Option<NonNull<CGContext>>;
}
/// Red, green, blue and an unused byte, in this order.
const RGBX: u32 = 5 | 4 << 12;

struct Seen { w: u32, h: u32, taken: Option<i64>, small: Small }

/// A small copy of a picture, the right way up, and what the file says about it.
fn read(p: &Path, max: i32) -> Option<Seen> {
    autoreleasepool(|_| unsafe {
        let src = CGImageSource::with_url(&*CFURL::from_file_path(p)?, None)?;
        let on: &CFType = CFBoolean::new(true).as_ref();
        let n = CFNumber::new_i32(max);
        // from the picture itself: the small copy inside a photo can be older than the photo
        let how = CFDictionary::<CFString, CFType>::from_slices(&[kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize], &[on, on, n.as_ref()]);
        let img = src.thumbnail_at_index(0, Some(how.as_opaque()))?;
        let (w, h) = (CGImage::width(Some(&img)), CGImage::height(Some(&img)));
        if w == 0 || h == 0 || w > 4096 || h > 4096 { return None; }
        let mut rgba = vec![255u8; w * h * 4];
        {
            let space = CGColorSpace::new_device_rgb()?;
            let c = CFRetained::from_raw(CGBitmapContextCreate(rgba.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), RGBX)?);
            CGContext::draw_image(Some(&c), CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)), Some(&img));
        }
        for p in rgba.chunks_exact_mut(4) { p[3] = 255; }
        let info: CFRetained<CFDictionary<CFString, CFType>> = CFRetained::cast_unchecked(src.properties_at_index(0, None)?);
        let num = |k: &CFString| info.get(k).and_then(|v| v.downcast::<CFNumber>().ok()?.as_i64()).filter(|n| (1..1 << 24).contains(n)).map(|n| n as u32);
        let exif = info.get(kCGImagePropertyExifDictionary).and_then(|v| v.downcast::<CFDictionary>().ok()).map(|d| CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(d));
        let taken = exif.and_then(|e| e.get(kCGImagePropertyExifDateTimeOriginal)?.downcast::<CFString>().ok()).and_then(|s| similar::moment(&s.to_string()));
        Some(Seen { w: num(kCGImagePropertyPixelWidth)?, h: num(kCGImagePropertyPixelHeight)?, taken, small: Small { w: w as u32, h: h as u32, rgba } })
    })
}
/// A small copy to show.
pub fn small(p: &Path, max: i32) -> Option<Small> { read(p, max).map(|s| s.small) }

pub fn roots() -> Vec<PathBuf> { ["Pictures", "Desktop", "Downloads", "Documents"].iter().map(|d| paths::home().join(d)).filter(|p| p.is_dir()).collect() }

pub fn find(roots: &[PathBuf], pr: &Progress) -> Vec<Group> {
    let found = Mutex::new(vec![]);
    for r in roots {
        walk::for_each_file(r, &|n: &str| n.starts_with('.') || matches!(n, "node_modules" | "target" | "vendor" | "__pycache__"), &|p, md| {
            if !md.is_file() { return; }
            pr.scanned.fetch_add(1, Ordering::Relaxed);
            if !(LEAST..MOST).contains(&md.len()) || !p.extension().and_then(|e| e.to_str()).is_some_and(|e| KINDS.contains(&e.to_lowercase().as_str())) { return; }
            found.lock().unwrap_or_else(|e| e.into_inner()).push((p.to_path_buf(), md.len(), (md.dev(), md.ino())));
        });
    }
    let mut v = found.into_inner().unwrap_or_else(|e| e.into_inner());
    // two names of one file are one photo
    v.sort();
    let mut seen = std::collections::HashSet::new();
    v.retain(|f| seen.insert(f.2));
    pr.scanned.store(0, Ordering::Relaxed);
    pr.phase.store(1, Ordering::Relaxed);
    let photos = v.into_par_iter().filter_map(|(path, bytes, _)| {
        pr.scanned.fetch_add(1, Ordering::Relaxed);
        let s = read(&path, 160)?;
        Some(Photo { path, bytes, w: s.w, h: s.h, taken: s.taken, look: Look::new(&s.small) })
    }).collect();
    similar::group(photos)
}
