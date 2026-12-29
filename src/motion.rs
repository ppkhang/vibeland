#[derive(Default)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    velocity: f32,
}

impl Spring {
    pub fn between(value: f32, target: f32) -> Self {
        Self { value, target, velocity: 0.0 }
    }

    pub fn step(&mut self, seconds: f32, stiffness: f32, damping: f32, animated: bool) -> bool {
        let distance = self.target - self.value;
        if !animated || (distance.abs() < 0.002 && self.velocity.abs() < 0.02) {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let part = seconds / 4.0;
        for _ in 0..4 {
            let pull = stiffness * (self.target - self.value);
            let drag = 2.0 * damping * stiffness.sqrt() * self.velocity;
            self.velocity += (pull - drag) * part;
            self.value += self.velocity * part;
        }
        true
    }
}

pub fn mix(from: f32, to: f32, amount: f32) -> f32 {
    from + (to - from) * amount
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_settles_on_its_target() {
        let mut spring = Spring::between(36.0, 180.0);
        let frames = (0..200).take_while(|_| spring.step(0.033, 700.0, 0.7, true)).count();
        assert!(frames < 200);
        assert_eq!(spring.value, 180.0);
    }

    #[test]
    fn reduced_motion_jumps_straight_there() {
        let mut spring = Spring::between(0.0, 1.0);
        assert!(!spring.step(0.016, 260.0, 0.74, false));
        assert_eq!(spring.value, 1.0);
    }
}
