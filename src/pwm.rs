//! Software PWM for the 8 outputs of a shift register.
//!
//! One PWM period is divided into 255 ticks, and the output `i` is kept HIGH
//! for the first `pwm_levels[i]` ticks. Instead of sending the state of the
//! outputs on every tick, the period is represented as a sequence of (at most)
//! 9 steps, each of which is "keep this bit pattern for this number of ticks".
//! So, the bit pattern needs to be sent only when it changes.

/// The number of ticks in one PWM period.
pub const PWM_PERIOD: u8 = 255;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PwmStep {
    /// How long this step lasts in ticks. A step of length 0 should be skipped.
    pub length: u8,
    /// The bit pattern to send to the shift register. The bit `i` corresponds
    /// to `pwm_levels[i]`.
    pub data: u32,
}

pub struct PwmData {
    /// The duty of each output (0 = always LOW, 255 = always HIGH).
    pub pwm_levels: [u8; 8],
    /// Calculated from `pwm_levels` by `reflect()`.
    pub pwm_steps: [PwmStep; 9],
}

impl PwmData {
    pub const fn new() -> Self {
        let null_step = PwmStep { length: 0, data: 0 };

        // All outputs are LOW for the whole period. This is the same as what
        // `reflect()` generates when all the levels are 0.
        let mut pwm_steps = [null_step; 9];
        pwm_steps[8].length = PWM_PERIOD;

        Self {
            pwm_levels: [0; 8],
            pwm_steps,
        }
    }

    /// Update `pwm_steps` to reflect `pwm_levels`.
    pub fn reflect(&mut self) {
        // The outputs are turned off one by one in the ascending order of the levels.
        let mut indices: [usize; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
        indices.sort_unstable_by_key(|&i| self.pwm_levels[i]);

        let mut data: u32 = 0b11111111;
        let mut prev_level: u8 = 0;

        for (i, &cur_index) in indices.iter().enumerate() {
            let cur_level = self.pwm_levels[cur_index];

            self.pwm_steps[i].length = cur_level - prev_level;
            self.pwm_steps[i].data = data;

            data &= !(1 << cur_index); // turn off the pin

            prev_level = cur_level;
        }

        // period after all pins are set low
        self.pwm_steps[8] = PwmStep {
            length: PWM_PERIOD - prev_level,
            data: 0,
        };
    }
}

impl Default for PwmData {
    fn default() -> Self {
        Self::new()
    }
}
