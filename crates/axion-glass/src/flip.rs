//! Light/dark flip of small glass with hysteresis (spec §1.1, §1.3): small glass turns dark over
//! dark content and light over bright content; all members of a container share the decision.

/// What the luma probe measured under one container.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LumaStats {
    /// Mean OKLab lightness of the blurred backdrop.
    pub mean: f32,
    /// Variance of that lightness (busy content is high).
    pub variance: f32,
}

/// The flip decision of one container.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlipState {
    light: bool,
}

impl FlipState {
    /// Starts on the appearance's face.
    pub fn new(light: bool) -> Self {
        Self { light }
    }

    pub fn is_light(&self) -> bool {
        self.light
    }

    /// Feeds one probe result; the face only changes once the backdrop crossed the far
    /// threshold, so content hovering around one value does not make the glass flicker.
    pub fn update(&mut self, mean: f32, dark_below: f32, light_above: f32) -> bool {
        if self.light && mean < dark_below {
            self.light = false;
        } else if !self.light && mean > light_above {
            self.light = true;
        }
        self.light
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hysteresis_holds_between_thresholds() {
        let mut f = FlipState::new(true);
        assert!(f.update(0.5, 0.45, 0.6));
        assert!(!f.update(0.3, 0.45, 0.6));
        assert!(!f.update(0.5, 0.45, 0.6), "between the thresholds the dark face stays");
        assert!(f.update(0.7, 0.45, 0.6));
    }
}
