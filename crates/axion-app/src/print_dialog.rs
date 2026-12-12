//! The print dialog: a sheet with the options of "Save as PDF" (paper, orientation,
//! margins, scale, backgrounds, header and footer), drawn by `browser/screens/print.rs`. The
//! choices are kept in `[print]`.

use axion_config::{Config, PaperSize, PrintMargins};
use axion_engine::PdfOptions;

use axion_i18n::tr;

/// The scale stepper: its step and bounds (percent; the stepper snaps to steps from the minimum).
pub const SCALE_STEP: u32 = 10;
pub const SCALE_MIN: u32 = 20;
pub const SCALE_MAX: u32 = 200;

/// The papers offered, in their order.
pub const PAPERS: [PaperSize; 5] =
    [PaperSize::A4, PaperSize::A3, PaperSize::A5, PaperSize::Letter, PaperSize::Legal];
/// The margins offered, in their order.
pub const MARGINS: [PrintMargins; 4] =
    [PrintMargins::None, PrintMargins::Narrow, PrintMargins::Default, PrintMargins::Wide];

/// Paper size in inches (portrait).
pub fn paper_inches(paper: PaperSize) -> (f64, f64) {
    match paper {
        PaperSize::A4 => (8.27, 11.69),
        PaperSize::A3 => (11.69, 16.54),
        PaperSize::A5 => (5.83, 8.27),
        PaperSize::Letter => (8.5, 11.0),
        PaperSize::Legal => (8.5, 14.0),
    }
}

pub fn paper_name(paper: PaperSize) -> &'static str {
    match paper {
        PaperSize::A4 => "A4",
        PaperSize::A3 => "A3",
        PaperSize::A5 => "A5",
        PaperSize::Letter => "Letter",
        PaperSize::Legal => "Legal",
    }
}

pub fn margin_name(margins: PrintMargins) -> &'static str {
    match margins {
        PrintMargins::None => tr("None"),
        PrintMargins::Narrow => tr("Narrow"),
        PrintMargins::Default => tr("Default"),
        PrintMargins::Wide => tr("Wide"),
    }
}

/// The engine's options for the dialog's choices.
pub fn pdf_options(config: &Config) -> PdfOptions {
    let p = &config.print;
    let (w, h) = paper_inches(p.paper);
    let (paper_width, paper_height) = if p.landscape { (h, w) } else { (w, h) };
    let margin = f64::from(match p.margins {
        PrintMargins::None => 0.0,
        PrintMargins::Narrow => p.margin_narrow_inches,
        PrintMargins::Default => p.margin_default_inches,
        PrintMargins::Wide => p.margin_wide_inches,
    });
    PdfOptions {
        landscape: false,
        print_background: p.backgrounds,
        scale: f64::from(p.scale_percent.clamp(SCALE_MIN, SCALE_MAX)) / 100.0,
        paper_width,
        paper_height,
        margin_top: margin,
        margin_right: margin,
        margin_bottom: margin,
        margin_left: margin,
        header_footer: p.header_footer,
        page_ranges: String::new(),
    }
}

/// The print sheet: open for the page called `page` (`None`: closed).
#[derive(Default)]
pub struct PrintDialog {
    page: Option<String>,
}

impl PrintDialog {
    pub fn is_open(&self) -> bool {
        self.page.is_some()
    }

    /// The page's title (while open).
    pub fn page(&self) -> Option<&str> {
        self.page.as_deref()
    }

    /// Opens the sheet for the page called `page`.
    pub fn show(&mut self, page: &str) {
        self.page = Some(page.to_owned());
    }

    pub fn close(&mut self) {
        self.page = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landscape_swaps_the_paper_and_margins_follow_the_preset() {
        let mut config = Config::default();
        config.print.paper = PaperSize::Letter;
        config.print.landscape = true;
        config.print.margins = PrintMargins::Wide;
        let o = pdf_options(&config);
        assert_eq!((o.paper_width, o.paper_height), (11.0, 8.5));
        assert_eq!(o.margin_left, 1.0);
        config.print.margins = PrintMargins::None;
        assert_eq!(pdf_options(&config).margin_top, 0.0);
    }

    #[test]
    fn scale_stays_in_bounds() {
        let mut config = Config::default();
        config.print.scale_percent = 9999;
        assert_eq!(pdf_options(&config).scale, 2.0);
    }
}
