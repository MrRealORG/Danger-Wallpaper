//! Time of day for the landscape and ocean scenes.
//!
//! The palette follows the local clock through keyframes (night, dawn, day, dusk) and is
//! re-evaluated once a minute, never per frame. During the day the moon disc becomes the sun.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkyMode {
    Auto,
    Night,
    Dawn,
    Day,
    Dusk,
}

impl SkyMode {
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" | "clock" | "" => Some(Self::Auto),
            "night" => Some(Self::Night),
            "dawn" | "sunrise" => Some(Self::Dawn),
            "day" | "noon" => Some(Self::Day),
            "dusk" | "sunset" => Some(Self::Dusk),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Night => "night",
            Self::Dawn => "dawn",
            Self::Day => "day",
            Self::Dusk => "dusk",
        }
    }
}

/// Everything the shader needs about the sky at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyState {
    pub top: [f32; 3],
    pub horizon: [f32; 3],
    /// Main light colour (moonlight at night, sunlight by day).
    pub light: [f32; 3],
    /// 0..1 star visibility.
    pub stars: f32,
    /// 0 = the disc is the moon, 1 = the disc is the sun.
    pub sun: f32,
}

const NIGHT: SkyState = SkyState {
    top: [0.006, 0.010, 0.030],
    horizon: [0.075, 0.095, 0.165],
    light: [0.62, 0.70, 0.92],
    stars: 1.0,
    sun: 0.0,
};
const DAWN: SkyState = SkyState {
    top: [0.11, 0.13, 0.30],
    horizon: [0.86, 0.50, 0.36],
    light: [1.00, 0.72, 0.56],
    stars: 0.25,
    sun: 0.75,
};
const DAY: SkyState = SkyState {
    top: [0.16, 0.36, 0.74],
    horizon: [0.62, 0.76, 0.92],
    light: [1.10, 1.04, 0.94],
    stars: 0.0,
    sun: 1.0,
};
const DUSK: SkyState = SkyState {
    top: [0.13, 0.07, 0.23],
    horizon: [0.96, 0.43, 0.19],
    light: [1.00, 0.56, 0.36],
    stars: 0.3,
    sun: 0.8,
};

fn mix(a: &SkyState, b: &SkyState, t: f32) -> SkyState {
    let t = t * t * (3.0 - 2.0 * t);
    let l = |x: [f32; 3], y: [f32; 3]| [x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t];
    SkyState {
        top: l(a.top, b.top),
        horizon: l(a.horizon, b.horizon),
        light: l(a.light, b.light),
        stars: a.stars + (b.stars - a.stars) * t,
        sun: a.sun + (b.sun - a.sun) * t,
    }
}

/// Sky for a local time in hours (0..24).
pub fn at_hour(h: f32) -> SkyState {
    // (hour, keyframe)
    let keys: [(f32, &SkyState); 8] = [
        (0.0, &NIGHT),
        (4.6, &NIGHT),
        (6.2, &DAWN),
        (8.2, &DAY),
        (16.8, &DAY),
        (18.5, &DUSK),
        (20.2, &NIGHT),
        (24.0, &NIGHT),
    ];
    let h = h.rem_euclid(24.0);
    for w in keys.windows(2) {
        let (h0, a) = w[0];
        let (h1, b) = w[1];
        if h >= h0 && h <= h1 {
            let t = if h1 > h0 { (h - h0) / (h1 - h0) } else { 0.0 };
            return mix(a, b, t);
        }
    }
    NIGHT
}

pub fn state(mode: SkyMode) -> SkyState {
    match mode {
        SkyMode::Night => NIGHT,
        SkyMode::Dawn => DAWN,
        SkyMode::Day => DAY,
        SkyMode::Dusk => DUSK,
        SkyMode::Auto => at_hour(local_hour()),
    }
}

/// Local wall-clock time in fractional hours.
pub fn local_hour() -> f32 {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    st.wHour as f32 + st.wMinute as f32 / 60.0
}

/// Minute stamp used to refresh the sky at most once a minute.
pub fn minute_stamp() -> u32 {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    st.wHour as u32 * 60 + st.wMinute as u32
}
