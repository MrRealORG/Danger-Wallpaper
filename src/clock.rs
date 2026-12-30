//! Typography is rasterized only when the displayed time or date changes. The shader
//! animates the cached coverage mask independently of the wallpaper.
use crate::config::Settings;
use fontdue::{Font, FontSettings};
use windows::Win32::Foundation::SYSTEMTIME;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Glass,
    Pearl,
    Digital,
}

impl Style {
    pub const ALL: [Self; 3] = [Self::Glass, Self::Pearl, Self::Digital];
    pub fn name(self) -> &'static str {
        match self {
            Self::Glass => "glass",
            Self::Pearl => "pearl",
            Self::Digital => "digital",
        }
    }
    pub fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|v| v.name().eq_ignore_ascii_case(s)).unwrap_or(Self::Glass)
    }
}

pub const WIDTH: usize = 1536;
pub const HEIGHT: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    hour: u16,
    minute: u16,
    second: Option<u16>,
    date: Option<(u16, u16, u16)>,
    military: bool,
    crimson: bool,
}

impl Stamp {
    pub fn new(t: SYSTEMTIME, s: &Settings) -> Self {
        Self {
            hour: t.wHour,
            minute: t.wMinute,
            second: s.clock_seconds.then_some(t.wSecond),
            date: s.clock_date.then_some((t.wDayOfWeek, t.wMonth, t.wDay)),
            military: s.clock_24h,
            crimson: s.scene == crate::scene::Mode::Crimson,
        }
    }
    fn time(self) -> String {
        if self.military {
            format!("{:02}:{:02}", self.hour, self.minute)
        } else {
            format!("{}:{:02}", (self.hour + 11) % 12 + 1, self.minute)
        }
    }
}

pub struct Face {
    font: Font,
    pixels: Vec<u8>,
    condensed: Vec<(fontdue::Metrics, Vec<u8>)>,
    digits: Vec<(fontdue::Metrics, Vec<u8>)>,
}

impl Face {
    pub fn new() -> Self {
        let font = Font::from_bytes(include_bytes!("../assets/fonts/Manrope.ttf").as_slice(), FontSettings::default())
            .expect("bundled font");
        let digits = "0123456789:".chars().map(|ch| font.rasterize(ch, 414.)).collect();
        let condensed = Vec::new();
        Self { font, condensed, pixels: vec![0; WIDTH * HEIGHT], digits }
    }

    fn line(&mut self, text: &str, size: f32, center: i32, baseline: i32) {
        let glyphs: Vec<_> = text.chars().map(|ch| self.font.rasterize(ch, size)).collect();
        let mut x = center - glyphs.iter().map(|(m, _)| m.advance_width.round() as i32).sum::<i32>() / 2;
        for (m, data) in glyphs {
            self.paint(m, &data, x + m.xmin, baseline);
            x += m.advance_width.round() as i32;
        }
    }

    fn paint(&mut self, m: fontdue::Metrics, data: &[u8], x: i32, baseline: i32) {
        let y = baseline - m.ymin - m.height as i32;
        for row in 0..m.height {
            let dst = (y + row as i32) as usize;
            if dst >= HEIGHT || x < 0 || x as usize + m.width > WIDTH {
                continue;
            }
            let start = dst * WIDTH + x as usize;
            self.pixels[start..start + m.width].copy_from_slice(&data[row * m.width..(row + 1) * m.width]);
        }
    }

    pub fn rasterize(&mut self, stamp: Stamp) -> &[u8] {
        self.pixels.fill(0);
        let time = stamp.time();
        let ids = time.bytes().map(|ch| (ch - b'0') as usize);
        if stamp.crimson && self.condensed.is_empty() {
            let font = Font::from_bytes(include_bytes!("../assets/fonts/Anton.ttf").as_slice(), FontSettings::default()).expect("Anton");
            self.condensed = "0123456789:".chars().map(|ch| font.rasterize(ch, 354.)).collect();
        }
        if stamp.crimson { std::mem::swap(&mut self.digits, &mut self.condensed); }
        let gap = if stamp.crimson { 15 } else { 19 };
        let width = ids.clone().map(|i| self.digits[i].0.width as i32 + gap).sum::<i32>() - gap;
        let mut x = (WIDTH as i32 - width) / 2 - if stamp.second.is_some() { 70 } else { 0 };
        // Place by ink bounds so that a narrow 1 never leaves a hole next to the colon.
        let digits = std::mem::take(&mut self.digits);
        for i in ids {
            let (m, data) = &digits[i];
            if i == 10 {
                // Round, optically centered colon dots, independent of font punctuation.
                let diameter = m.width;
                let radius = diameter as f32 * 0.48;
                for center in [202, 316] {
                    for y in 0..diameter {
                        for dx in 0..diameter {
                            let d = (dx as f32 - radius).hypot(y as f32 - radius);
                            let row = center + y - diameter / 2;
                            self.pixels[row * WIDTH + x as usize + dx] = (255. * (radius + 0.5 - d).clamp(0., 1.)) as u8;
                        }
                    }
                }
            } else {
                self.paint(*m, data, x, 410);
            }
            x += m.width as i32 + gap;
        }
        self.digits = digits;
        if stamp.crimson { std::mem::swap(&mut self.digits, &mut self.condensed); }
        if let Some(ss) = stamp.second {
            self.line(&format!("{ss:02}"), 98., x + 65, 408);
        }
        if let Some((dow, month, day)) = stamp.date {
            let weekday = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][dow as usize];
            let month = [
                "",
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ][month as usize];
            if stamp.crimson {
                self.line(&format!("{}, {day} {}", &weekday[..3], &month[..3]), 45., 768, 68);
            } else {
                self.line(&format!("{weekday}, {month} {day}"), 48., 768, 68);
            }
        }
        // A separate strip for the preview button, outside the clock sample rect.
        self.line("Lock PC", 45., 768, 487);
        &self.pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_formats_and_coverage() {
        let mut s = Settings::default();
        let mut t = SYSTEMTIME { wMonth: 9, wDay: 30, wMinute: 7, ..Default::default() };
        assert_eq!(Stamp::new(t, &s).time(), "00:07");
        s.clock_24h = false;
        assert_eq!(Stamp::new(t, &s).time(), "12:07");
        t.wHour = 12;
        assert_eq!(Stamp::new(t, &s).time(), "12:07");
        t.wHour = 21;
        assert_eq!(Stamp::new(t, &s).time(), "9:07");
        let mut face = Face::new();
        s.clock_seconds = true;
        s.clock_24h = true;
        for hour in 0..24 {
            t.wHour = hour;
            t.wMinute = 58;
            let mask = face.rasterize(Stamp::new(t, &s));
            assert!(mask[100 * WIDTH..425 * WIDTH].iter().filter(|v| **v > 128).count() > 50_000);
            assert!(mask.chunks_exact(WIDTH).all(|r| r[0] == 0 && r[WIDTH - 1] == 0));
        }
    }
}
