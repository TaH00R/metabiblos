//! Cuts figures and formulas out of the original page, exactly as printed.

use std::{
    collections::BTreeMap,
    io::Cursor,
    panic::{AssertUnwindSafe, catch_unwind},
};

use web_time::Instant;

use hayro::{
    RenderCache, RenderSettings,
    hayro_interpret::{InterpreterSettings, TransformExt},
    kurbo::Affine,
    render_into, vello_cpu,
};
use hayro_syntax::Pdf;
use image::{
    ColorType, ImageEncoder,
    codecs::{jpeg::JpegEncoder, webp::WebPEncoder},
};
use metabiblos_model::EQUATION_PIXELS_PER_EM;

use crate::{
    parallel::ordered,
    pdf_regions::{Kind, Region},
};

const MAX_SIDE: f64 = 2400.0;
/// Fonts and glyphs are kept for this many pages, then dropped to bound memory.
const CACHED_PAGES: usize = 16;

/// Encoded pictures in the order of `regions`. `None` where there is nothing to show or no time left.
/// Also says whether time ran out.
pub(crate) fn cut<'a>(
    pdf: &'a Pdf,
    regions: &[Region],
    body: f64,
    deadline: Instant,
    tick: &mut dyn FnMut(f32),
) -> (Vec<Option<Vec<u8>>>, bool) {
    let mut by_page: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, region) in regions.iter().enumerate().filter(|(_, r)| r.grid.is_none()) {
        by_page.entry(region.page).or_default().push(i);
    }
    let pages: Vec<(u32, Vec<usize>)> = by_page.into_iter().collect();
    let step = |(cache, used): &mut (RenderCache<'a>, usize), at: usize| {
        let (page, members) = &pages[at];
        if *used == CACHED_PAGES {
            (*cache, *used) = (RenderCache::new(), 0);
        }
        *used += 1;
        let mut out = vec![];
        for i in members {
            if Instant::now() > deadline {
                return (out, true);
            }
            let result = catch_unwind(AssertUnwindSafe(|| draw(pdf, *page, &regions[*i], body, cache)));
            // What a crash left behind may not reach other pictures.
            if result.is_err() {
                *cache = RenderCache::new();
            }
            out.push((*i, result.ok().flatten()));
        }
        (out, false)
    };
    let mut images: Vec<Option<Vec<u8>>> = regions.iter().map(|_| None).collect();
    let mut late = false;
    for (done, stopped) in ordered(pages.len(), || (RenderCache::new(), 0), step, tick) {
        late |= stopped;
        done.into_iter().for_each(|(i, image)| images[i] = image);
    }
    (images, late)
}

fn draw<'a>(pdf: &'a Pdf, page: u32, region: &Region, body: f64, cache: &RenderCache<'a>) -> Option<Vec<u8>> {
    let page = pdf.pages().get(page as usize - 1)?;
    let [x0, y0, x1, y1] = region.area;
    let (w, h) = (x1 - x0, y1 - y0);
    let formula = region.kind == Kind::Equation;
    let scale = match region.kind {
        Kind::Equation => f64::from(EQUATION_PIXELS_PER_EM) / body,
        Kind::WholePage => 1.8,
        _ => 2.4,
    };
    // Formulas keep their scale, because their display size follows from it.
    let scale = if formula { scale } else { scale.min(MAX_SIDE / w.max(h)) };
    let (width, height) = ((w * scale).ceil(), (h * scale).ceil());
    if !(width >= 2.0 && height >= 2.0 && width <= 6000.0 && height <= 6000.0) {
        return None;
    }
    let (width, height) = (width as u16, height as u16);
    let mut context = vello_cpu::RenderContext::new(width, height);
    let transform =
        Affine::scale(scale) * Affine::translate((-x0, -y0)) * page.initial_transform(true).to_kurbo();
    render_into(
        page,
        cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &mut context,
        transform,
    );
    context.flush();
    let mut pixmap = vello_cpu::Pixmap::new(width, height);
    context.render_with(
        &mut pixmap,
        &mut vello_cpu::Resources::default(),
        vello_cpu::RasterizerSettings {
            target_init: vello_cpu::TargetInit::Clear(vello_cpu::color::palette::css::WHITE),
            ..Default::default()
        },
    );
    let pixels = pixmap.data_as_u8_slice().as_chunks::<4>().0;
    // Nothing visible: the region was covered up or damaged.
    let first = pixels[0];
    if pixels.iter().all(|p| (0..3).all(|i| p[i].abs_diff(first[i]) < 6)) {
        return None;
    }
    let (width, height) = (u32::from(width), u32::from(height));
    if formula {
        // Ink on a clear ground, so that dark themes can turn it light.
        let mut ink = Vec::with_capacity(pixels.len() * 2);
        for p in pixels {
            let light = (u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000;
            ink.extend([0, 255 - light as u8]);
        }
        return lossless(&ink, width, height, ColorType::La8);
    }
    let gray = pixels.iter().all(|p| p[0].abs_diff(p[1]) < 3 && p[1].abs_diff(p[2]) < 3);
    let (pixels, color) = if gray {
        (pixels.iter().map(|p| p[1]).collect::<Vec<u8>>(), ColorType::L8)
    } else {
        let mut rgb = Vec::with_capacity(pixels.len() * 3);
        pixels.iter().for_each(|p| rgb.extend_from_slice(&p[..3]));
        (rgb, ColorType::Rgb8)
    };
    let exact = lossless(&pixels, width, height, color)?;
    if exact.len() < 60_000 {
        return Some(exact);
    }
    let mut smaller = vec![];
    JpegEncoder::new_with_quality(&mut smaller, 88).write_image(&pixels, width, height, color.into()).ok()?;
    // Drawings stay sharp unless that costs a lot of space.
    Some(if smaller.len() * 2 < exact.len() { smaller } else { exact })
}

fn lossless(pixels: &[u8], width: u32, height: u32, color: ColorType) -> Option<Vec<u8>> {
    let mut out = Cursor::new(vec![]);
    WebPEncoder::new_lossless(&mut out).write_image(pixels, width, height, color.into()).ok()?;
    Some(out.into_inner())
}
