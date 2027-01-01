//! `dynamite-rust render NAME..`: pictures of the island for the settings
//! app, drawn by the code that draws the real one, without a running island.
//!
//! NAME is `pill:STYLE` or `menu:STYLE`, where STYLE is an id of `styles` or
//! `classic`. For each, stdout gets a line `NAME WIDTH HEIGHT` and then
//! WIDTH x HEIGHT x 4 bytes of premultiplied BGRA at twice the logical size.
//! Sizes and colours are those of the saved configuration. `--pill WxH` and
//! `--12h` or `--24h` show a pill that has not been saved yet.

use std::io::Write;

use crate::controlcenter_panel::{self as cc, ControlCenterData};
use crate::{styles, IslandState};

const S: u32 = 2;
/// Room for the shadow round a pill, in logical px.
const PAD: u32 = 10;

fn sample() -> ControlCenterData {
    let mut d = ControlCenterData::video_defaults();
    d.time_hhmm = crate::hhmm();
    d.wifi_ssid = Some("Home".into());
    d.bluetooth_on = false;
    d.power_source_text = Some("On battery".into());
    d
}

fn menu() -> (u32, u32, Vec<u8>) {
    let d = sample();
    let (font, icons) = (crate::ui_font(), crate::load_icon_font());
    if let Some(shot) = styles::control_center(&d, S, font, icons.as_ref()) { return shot; }
    let (w, h) = (cc::CC_W * S, cc::CC_H * S);
    let mut px = vec![0u8; (w * h * 4) as usize];
    cc::draw_controlcenter_panel(&mut px, w, h, font, icons.as_ref(), &d, (0.0, 0.0));
    (w, h, px)
}

/// The top row as the island draws it, cut to the pill.
fn pill() -> (u32, u32, Vec<u8>) {
    let (w, h) = IslandState::Collapsed.size();
    let (ox, oy) = crate::panel_origin(IslandState::Collapsed);
    let (sw, sh) = (crate::STAGE_W * S, (oy.ceil() as u32 + h + PAD) * S);
    let mut stage = vec![0u8; (sw * sh * 4) as usize];
    crate::draw_top_row_2x(&mut stage, sw, sh, crate::ui_font(), Some(0.0));
    let (bw, bh) = ((w + 2 * PAD) * S, (h + 2 * PAD) * S);
    let (x0, y0) = ((ox as i32 - PAD as i32) * S as i32, (oy as i32 - PAD as i32) * S as i32);
    let mut px = vec![0u8; (bw * bh * 4) as usize];
    for y in 0..bh as i32 {
        if !(0..sh as i32).contains(&(y + y0)) { continue; }
        let from = (((y + y0) * sw as i32 + x0) * 4) as usize;
        px[(y as u32 * bw * 4) as usize..][..(bw * 4) as usize].copy_from_slice(&stage[from..from + (bw * 4) as usize]);
    }
    (bw, bh, px)
}

pub fn cli(args: &[String]) -> Result<(), String> {
    crate::load_config();
    crate::library::refresh_accent_from_config();
    let mut out = std::io::stdout().lock();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--pill" => {
                let size = args.next().and_then(|v| v.split_once('x')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
                let (w, h) = size.filter(|(w, h)| (40..=600).contains(w) && (18..=80).contains(h)).ok_or("--pill takes WIDTHxHEIGHT")?;
                let mut c = crate::CONFIG.write().unwrap();
                (c.collapsed_width, c.bar_height) = (w, h);
            }
            "--12h" => crate::CONFIG.write().unwrap().clock_24h = false,
            "--24h" => crate::CONFIG.write().unwrap().clock_24h = true,
            name => {
                let (what, style) = name.split_once(':').ok_or_else(|| format!("unknown picture {name}"))?;
                if style != "classic" && styles::find(style).is_none() { return Err(format!("unknown style {style}")); }
                styles::select(style);
                let (pw, ph, px) = match what {
                    "pill" => pill(),
                    "menu" => menu(),
                    _ => return Err(format!("unknown picture {name}")),
                };
                writeln!(out, "{name} {pw} {ph}").and_then(|_| out.write_all(&px)).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_has_a_pill_and_a_menu() {
        let _guard = styles::test_lock();
        for id in std::iter::once("classic").chain(styles::ids()) {
            styles::select(id);
            for (w, h, px) in [menu(), pill()] {
                assert_eq!(px.len(), (w * h * 4) as usize, "{id}");
                assert!(px.chunks_exact(4).filter(|p| p[3] > 200).count() > 100, "{id} is empty");
            }
        }
        styles::select("classic");
    }

    #[test]
    fn nonsense_is_refused() {
        for bad in ["pill", "pill:nope", "song:classic"] { assert!(cli(&[bad.to_string()]).is_err(), "{bad}"); }
        assert!(cli(&["--pill".into(), "9x9000".into()]).is_err());
    }
}
