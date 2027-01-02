//! Where the time goes, step by step, over the last seconds.
use crate::Us;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// From the screen to the first packet.
    Encode,
    /// From the first packet leaving to the picture being whole.
    Line,
    Decode,
    /// Waiting for the viewer's screen.
    Show,
    /// From the host's screen to the viewer's.
    All,
    /// From a hand on the viewer's mouse to the picture that knows of it.
    Hand,
}
const STEPS: usize = 6;
/// Four seconds at 120 pictures.
const KEPT: usize = 480;

#[derive(Debug, Default)]
pub struct Meter {
    steps: [(Vec<u32>, usize); STEPS],
}
/// In microseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Took {
    pub middle: u32,
    /// 95 of 100 took no longer.
    pub most: u32,
}
impl Meter {
    pub fn add(&mut self, step: Step, took: Us) {
        let (all, next) = &mut self.steps[step as usize];
        let took = took.min(u32::MAX.into()) as u32;
        if all.len() < KEPT {
            all.push(took);
        } else {
            all[*next] = took;
        }
        *next = (*next + 1) % KEPT;
    }
    pub fn took(&self, step: Step) -> Option<Took> {
        let mut all = self.steps[step as usize].0.clone();
        all.sort_unstable();
        Some(Took {
            middle: *all.get(all.len() / 2)?,
            most: all[(all.len() * 95 / 100).min(all.len() - 1)],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_tells_the_middle_and_the_worst_of_lately() {
        let mut m = Meter::default();
        assert_eq!(m.took(Step::Line), None);
        (0..5_000).for_each(|_| m.add(Step::Line, 900_000));
        (1..=KEPT as u64).for_each(|i| m.add(Step::Line, i));
        let took = m.took(Step::Line).unwrap();
        assert_eq!((took.middle, took.most), (241, 457));
        assert_eq!(m.took(Step::Decode), None);
    }
}
