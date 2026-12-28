//! The springs things move on. There are three, by what a movement is for, and
//! no other can be made: only how fast it is differs (docs/hig.md, "Motion").

/// A spring: how fast it is, and which of the three.
///
/// What follows a finger or the pointer is on [`Spring::settle`] too, a fast
/// one, so it's close behind and never swings about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// How fast it would swing with nothing to damp it, in radians a second.
    rate: f32,
    /// How much of that is damped: at 1 it never goes past its place.
    damping: f32,
}

impl Spring {
    /// Never past its place: for what moves because something else did, such
    /// as a panel, a page or a colour.
    pub const fn settle(rate: f32) -> Spring {
        Spring { rate, damping: 1. }
    }

    /// Past its place by a sixty-fifth of the way, which is felt more than
    /// seen: for what the user moves, what makes room for that, and what opens.
    pub const fn lively(rate: f32) -> Spring {
        Spring { rate, damping: 0.8 }
    }

    /// Past its place by a sixth of the way: only for something small, such as
    /// a button let go.
    pub const fn bouncy(rate: f32) -> Spring {
        Spring { rate, damping: 0.5 }
    }

    /// Where something `offset` from its place and moving at `speed` a second
    /// is after `seconds`, and its speed then.
    pub fn after(self, offset: f32, speed: f32, seconds: f32) -> (f32, f32) {
        let decay = self.rate * self.damping;
        let left = (-decay * seconds).exp();
        let pull = speed + decay * offset;
        if self.damping >= 1. {
            let at = (offset + pull * seconds) * left;
            return (at, (speed - decay * pull * seconds) * left);
        }
        let swings = self.rate * (1. - self.damping * self.damping).sqrt();
        let (sin, cos) = (swings * seconds).sin_cos();
        let aside = pull / swings;
        (
            left * (offset * cos + aside * sin),
            left * ((aside * swings - decay * offset) * cos - (offset * swings + decay * aside) * sin),
        )
    }

    /// How hard it pulls on something `offset` from its place and moving at
    /// `speed`, for one whose place moves as it goes, taken in short steps.
    pub fn pull(self, offset: f32, speed: f32) -> f32 {
        -self.rate * self.rate * offset - 2. * self.damping * self.rate * speed
    }
}

#[cfg(test)]
mod tests {
    use super::Spring;

    /// How far past its place it goes, of the way there.
    fn past(spring: Spring) -> f32 {
        let places = (0..400).map(|n| spring.after(1., 0., n as f32 / 400.).0);
        -places.fold(0f32, f32::min)
    }

    #[test]
    fn each_goes_as_far_past_its_place_as_it_says_at_any_speed() {
        for rate in [15., 30., 60.] {
            assert_eq!(past(Spring::settle(rate)), 0.);
            let lively = past(Spring::lively(rate));
            assert!((lively - 0.015).abs() < 0.002, "{lively}");
            let bouncy = past(Spring::bouncy(rate));
            assert!((bouncy - 0.163).abs() < 0.004, "{bouncy}");
        }
    }

    #[test]
    fn short_steps_and_one_long_one_come_to_the_same() {
        for spring in [Spring::settle(20.), Spring::lively(20.), Spring::bouncy(20.)] {
            let (at, speed) = spring.after(1., 5., 0.1);
            let half = spring.after(1., 5., 0.05);
            let halves = spring.after(half.0, half.1, 0.05);
            assert!((halves.0 - at).abs() < 1e-4 && (halves.1 - speed).abs() < 1e-3);
            let (mut by, mut fast) = (1., 5.);
            for _ in 0..1000 {
                fast += spring.pull(by, fast) * 1e-4;
                by += fast * 1e-4;
            }
            assert!((by - at).abs() < 0.01 && (fast - speed).abs() < 0.1, "{by} {at}");
        }
    }
}
