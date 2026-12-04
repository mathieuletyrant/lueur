//! Timings of the hot paths, printed: `cargo test --release bench -- --ignored --nocapture`.

use crate::analyze::{self, SAMPLE_H, SAMPLE_W};
use crate::color::Look;
use crate::hue::{Channel, Position};
use crate::render::Renderer;
use crate::track::Track;
use std::time::Instant;

/// A film-like Track: colors drift slowly, with a cut now and then.
pub fn film(frames: usize) -> Track {
    let (cells, edge_cells) = (16 * 9, 2 * (64 + 36));
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut walk = |n: usize, out: &mut Vec<u8>| {
        let mut cur: Vec<u8> = (0..n * 3).map(|_| rnd() as u8).collect();
        for f in 0..frames {
            let cut = f % 97 == 0;
            for v in cur.iter_mut() {
                let r = rnd();
                *v = if cut { r as u8 } else if r % 4 == 0 { v.saturating_add_signed((r >> 8) as i8 % 3) } else { *v };
            }
            out.extend_from_slice(&cur);
        }
    };
    let (mut grid, mut edges) = (Vec::new(), Vec::new());
    walk(cells, &mut grid);
    walk(edge_cells, &mut edges);
    Track { fps: 24.0, cols: 16, rows: 9, source: "/x/film.mkv".into(), frames: grid, edge_cols: 64, edge_rows: 36, edges, ..Track::default() }
}

fn time<T>(what: &str, runs: u32, mut f: impl FnMut() -> T) -> T {
    let start = Instant::now();
    let mut last = f();
    for _ in 1..runs {
        last = f();
    }
    println!("{what:<44} {:>12.3?}", start.elapsed() / runs);
    last
}

#[test]
#[ignore]
fn bench() {
    let dir = std::env::temp_dir().join(format!("lueur-bench-{}", std::process::id()));
    let path = dir.join("film.lueur");
    let two_hours = film(2 * 3600 * 24);
    time("save a 2 h Track", 1, || two_hours.save(&path).unwrap());
    println!("{:<44} {:>9.1} MB", "  file", std::fs::metadata(&path).unwrap().len() as f64 / 1e6);
    let track = time("load a 2 h Track", 3, || Track::load(&path).unwrap());
    time("barcode of a 2 h Track (loaded)", 3, || track.barcode(240));
    std::fs::remove_dir_all(dir).ok();

    let ch = |id, x, z| Channel { channel_id: id, position: Position { x, y: 0.0, z } };
    let area: Vec<Channel> = (0..7).map(|i| ch(i, -0.4 + i as f32 * 0.13, 0.3)).collect();
    let strip = crate::wled::channels(&crate::config::WledConfig { top: 65, left: 35, right: 35, ..Default::default() }).unwrap();
    let look = Look::default();
    for (name, mut r) in [("area, 7 lights", Renderer::for_area(&area)), ("strip, 135 LEDs", Renderer::for_strip(&strip))] {
        let mut t = 100.0;
        time(&format!("one frame on the lights ({name})"), 20_000, || {
            t += 0.02;
            r.colors(&track, t, &look, 0.02).len()
        });
    }
    let mut t = 100.0;
    time("picture brightness (diagnostics)", 20_000, || {
        t += 0.02;
        track.brightness(t)
    });

    let px: Vec<u8> = (0..SAMPLE_W * SAMPLE_H * 3).map(|i| (i * 31 % 251) as u8).collect();
    time("one analyzed frame (bars, grid, Edges)", 5_000, || analyze::bench_frame(&px));
    let wide: Vec<u8> = (0..SAMPLE_W * SAMPLE_H * 6).map(|i| (i * 31 % 251) as u8).collect();
    time("one HDR frame tone-mapped", 2_000, || analyze::bench_hdr(&wide));
}
