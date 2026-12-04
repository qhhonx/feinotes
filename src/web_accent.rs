// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.

use crate::settings::{InterfaceStyle, Preferences};

#[derive(Clone, Copy, serde::Serialize)]
pub(crate) struct Palette {
    pub fill: u32,
    pub foreground: u32,
    pub ink: u32,
    pub focus: u32,
}

const BLUE: u32 = 0x306af2;
const AMBER: u32 = 0xfdc95d;

thread_local! {
    static PALETTES: std::cell::Cell<Option<[Palette; 2]>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn select(prefs: &Preferences) {
    PALETTES.set(Some([palette(prefs, false), palette(prefs, true)]));
}

pub(crate) fn current() -> Palette {
    let palettes = PALETTES.get().unwrap_or_else(|| {
        select(&Preferences::default());
        PALETTES.get().expect("palette initialized")
    });
    palettes[usize::from(crate::theme::dark())]
}

pub(crate) fn custom(value: &str) -> Option<u32> {
    let digits = value.strip_prefix('#')?;
    (digits.len() == 6).then(|| u32::from_str_radix(digits, 16).ok()).flatten()
}

pub(crate) fn selected(prefs: &Preferences) -> &'static str {
    match prefs.interface_accent.as_str() {
        "blue" => "blue",
        "amber" => "amber",
        value if custom(value).is_some() => "custom",
        _ if prefs.interface_style() == InterfaceStyle::Notes => "amber",
        _ => "blue",
    }
}

pub(crate) fn palette(prefs: &Preferences, dark: bool) -> Palette {
    let surface = if dark { 0x2c2c2e } else { 0xffffff };
    let seed = match selected(prefs) {
        "amber" => if dark { 0xe0c276 } else { AMBER },
        "custom" => custom(&prefs.interface_accent).expect("validated custom color"),
        _ => if dark { 0x80a3e8 } else { BLUE },
    };
    let fill = against(seed, surface, 3.0);
    let foreground = if contrast(fill, 0xffffff) >= 4.5 { 0xffffff } else { 0 };
    Palette { fill, foreground, ink: against(seed, surface, 4.5), focus: against(seed, surface, 3.0) }
}

fn against(color: u32, background: u32, minimum: f64) -> u32 {
    let toward = if contrast(background, 0) > contrast(background, 0xffffff) { 0 } else { 255 };
    for step in 0..=100 {
        let component = |shift: u32| (((color >> shift) & 255) * (100 - step) + toward * step) / 100;
        let candidate = (component(16) << 16) | (component(8) << 8) | component(0);
        if contrast(candidate, background) >= minimum { return candidate; }
    }
    unreachable!("black or white contrasts with the interface surface")
}

fn contrast(a: u32, b: u32) -> f64 {
    let luminance = |value: u32| {
        let linear = |shift: u32| {
            let component = f64::from((value >> shift) & 255) / 255.0;
            if component <= 0.04045 { component / 12.92 } else { ((component + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
