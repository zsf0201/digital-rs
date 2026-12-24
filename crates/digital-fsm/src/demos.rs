//! Demo FSMs (port of `de.neemann.digital.fsm.FSMDemos`).
//!
//! The state order, numbers, values and transition order match the Java
//! implementation, including the historical `rotDecoder` quirk where the
//! state names `bottomSetLeft`/`bottomSetRight` are swapped relative to their
//! variable names. Transitions without a condition use `None` (Java `null`),
//! which is serialised without a `<condition>` element.

use crate::model::{Fsm, State};

pub struct FSMDemos;

impl FSMDemos {
    /// Blink: `off` (initial) and `on`, toggling unconditionally.
    pub fn blink() -> Fsm {
        let mut fsm = Fsm::new();
        let off = fsm.add_state(State::new("off"));
        let on = fsm.add_state(State::new("on"));
        fsm.add_transition_opt(on, off, None).unwrap();
        fsm.add_transition_opt(off, on, None).unwrap();
        fsm
    }

    /// Debounced rotary switch decoder.
    pub fn rot_decoder() -> Fsm {
        let mut fsm = Fsm::new();
        let init = fsm.add_state(State::new("init"));
        let top = fsm.add_state(State::new("top"));
        let top_set_left = fsm.add_state(State::new("topSetLeft").with_values("L=1"));
        let left_top = fsm.add_state(State::new("leftTop"));
        let left_bottom = fsm.add_state(State::new("leftBottom"));
        // Java quirk: variable names are swapped relative to the state names.
        let bottom_set_left = fsm.add_state(State::new("bottomSetRight").with_values("R=1"));
        let bottom = fsm.add_state(State::new("bottom"));
        let bottom_set_right = fsm.add_state(State::new("bottomSetLeft").with_values("L=1"));
        let right_bottom = fsm.add_state(State::new("rightBottom"));
        let right_top = fsm.add_state(State::new("rightTop"));
        let top_set_right = fsm.add_state(State::new("topSetRight").with_values("R=1"));

        let transitions: &[(usize, usize, Option<&str>)] = &[
            (init, top, Some("A=0 & B=0")),
            (init, bottom, Some("A=1 & B=1")),
            (top, left_top, Some("A=1 & B=0")),
            (top, right_top, Some("A=0 & B=1")),
            (top_set_left, top, None),
            (top_set_right, top, None),
            (right_top, top, Some("A=0 & B=0")),
            (right_bottom, top_set_right, Some("A=0 & B=0")),
            (left_top, top, Some("A=0 & B=0")),
            (left_bottom, top_set_left, Some("A=0 & B=0")),
            (bottom, left_bottom, Some("A=1 & B=0")),
            (bottom, right_bottom, Some("A=0 & B=1")),
            (bottom_set_left, bottom, None),
            (bottom_set_right, bottom, None),
            (right_bottom, bottom, Some("A=1 & B=1")),
            (right_top, bottom_set_right, Some("A=1 & B=1")),
            (left_bottom, bottom, Some("A=1 & B=1")),
            (left_top, bottom_set_left, Some("A=1 & B=1")),
        ];
        for &(from, to, condition) in transitions {
            fsm.add_transition_opt(from, to, condition).unwrap();
        }
        fsm
    }

    /// Counter with `n` states numbered `0..n` in a ring.
    pub fn counter(n: usize) -> Fsm {
        let mut fsm = Fsm::new();
        let mut last = None;
        for i in 0..n {
            let s = fsm.add_state(State::new("").with_number(i as i32));
            if let Some(prev) = last {
                fsm.add_transition_opt(prev, s, None).unwrap();
            }
            last = Some(s);
        }
        if let Some(prev) = last {
            fsm.add_transition_opt(prev, 0, None).unwrap();
        }
        fsm
    }

    /// Traffic light (Moore).
    pub fn traffic_light() -> Fsm {
        let mut fsm = Fsm::new();
        let red = fsm.add_state(State::new("red").with_number(0).with_values("R=1"));
        let red_yellow = fsm.add_state(
            State::new("red/yellow")
                .with_number(1)
                .with_values("R=1,Y=1"),
        );
        let green = fsm.add_state(State::new("green").with_number(2).with_values("G=1"));
        let yellow = fsm.add_state(State::new("yellow").with_number(3).with_values("Y=1"));
        fsm.add_transition(red, red_yellow, "!Stop").unwrap();
        fsm.add_transition_opt(red_yellow, green, None).unwrap();
        fsm.add_transition_opt(green, yellow, None).unwrap();
        fsm.add_transition_opt(yellow, red, None).unwrap();
        fsm
    }

    /// Traffic light (Medwedew) with an explicit `init` state.
    pub fn traffic_light_medwedew() -> Fsm {
        let mut fsm = Fsm::new();
        let init = fsm.add_state(State::new("init").with_number(0));
        let red = fsm.add_state(State::new("red").with_number(1).with_values("R=1"));
        let red_yellow = fsm.add_state(
            State::new("red/yellow")
                .with_number(3)
                .with_values("R=1, Y=1"),
        );
        let green = fsm.add_state(State::new("green").with_number(4).with_values("G=1"));
        let yellow = fsm.add_state(State::new("yellow").with_number(2).with_values("Y=1"));
        fsm.add_transition_opt(init, red, None).unwrap();
        fsm.add_transition(red, red_yellow, "!Stop").unwrap();
        fsm.add_transition_opt(red_yellow, green, None).unwrap();
        fsm.add_transition_opt(green, yellow, None).unwrap();
        fsm.add_transition_opt(yellow, red, None).unwrap();
        fsm
    }

    /// Selectable counter.
    pub fn sel_counter() -> Fsm {
        let mut fsm = Fsm::new();
        let s0 = fsm.add_state(State::new("s0").with_number(0));
        let s1 = fsm.add_state(State::new("s1").with_number(1));
        let s2 = fsm.add_state(State::new("s2").with_number(2));
        let s3 = fsm.add_state(State::new("s3").with_number(3));
        let transitions: &[(usize, usize, Option<&str>)] = &[
            (s0, s1, None),
            (s0, s0, Some("!T0  !T1")),
            (s1, s2, None),
            (s1, s0, Some("T0 !T1")),
            (s2, s3, None),
            (s2, s0, Some("!T0 T1")),
            (s3, s0, None),
        ];
        for &(from, to, condition) in transitions {
            fsm.add_transition_opt(from, to, condition).unwrap();
        }
        fsm
    }

    /// Stepper controller (Moore).
    pub fn stepper() -> Fsm {
        let mut fsm = Fsm::new();
        let s0 = fsm.add_state(State::new("s0").with_number(0).with_values("P0=1,P1=1"));
        let s1 = fsm.add_state(State::new("s1").with_number(1).with_values("P1=1,P2=1"));
        let s2 = fsm.add_state(State::new("s2").with_number(2).with_values("P2=1,P3=1"));
        let s3 = fsm.add_state(State::new("s3").with_number(3).with_values("P3=1,P0=1"));
        let transitions: &[(usize, usize, Option<&str>)] = &[
            (s0, s1, Some("D")),
            (s1, s2, Some("D")),
            (s2, s3, Some("D")),
            (s3, s0, Some("D")),
            (s1, s0, Some("!D")),
            (s2, s1, Some("!D")),
            (s3, s2, Some("!D")),
            (s0, s3, Some("!D")),
        ];
        for &(from, to, condition) in transitions {
            fsm.add_transition_opt(from, to, condition).unwrap();
        }
        fsm
    }

    /// Stepper controller (Medwedew).
    pub fn stepper_medwedew() -> Fsm {
        let mut fsm = Fsm::new();
        let init = fsm.add_state(
            State::new("init")
                .with_number(0)
                .with_values("P0=2,P1=2,P2=2,P3=2"),
        );
        let s0 = fsm.add_state(State::new("s0").with_number(3).with_values("P0=1,P1=1"));
        let s1 = fsm.add_state(State::new("s1").with_number(6).with_values("P1=1,P2=1"));
        let s2 = fsm.add_state(State::new("s2").with_number(12).with_values("P2=1,P3=1"));
        let s3 = fsm.add_state(State::new("s3").with_number(9).with_values("P3=1,P0=1"));
        let transitions: &[(usize, usize, Option<&str>)] = &[
            (init, s0, None),
            (s0, s1, Some("D")),
            (s1, s2, Some("D")),
            (s2, s3, Some("D")),
            (s3, s0, Some("D")),
            (s1, s0, Some("!D")),
            (s2, s1, Some("!D")),
            (s3, s2, Some("!D")),
            (s0, s3, Some("!D")),
        ];
        for &(from, to, condition) in transitions {
            fsm.add_transition_opt(from, to, condition).unwrap();
        }
        fsm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_shapes() {
        assert_eq!(FSMDemos::blink().states.len(), 2);
        assert_eq!(FSMDemos::blink().transitions.len(), 2);
        assert_eq!(FSMDemos::rot_decoder().states.len(), 11);
        assert_eq!(FSMDemos::rot_decoder().transitions.len(), 18);
        assert_eq!(FSMDemos::counter(10).states.len(), 10);
        assert_eq!(FSMDemos::counter(10).transitions.len(), 10);
        assert_eq!(FSMDemos::traffic_light().states.len(), 4);
        assert_eq!(FSMDemos::traffic_light_medwedew().states.len(), 5);
        assert_eq!(FSMDemos::sel_counter().transitions.len(), 7);
        assert_eq!(FSMDemos::stepper().transitions.len(), 8);
        assert_eq!(FSMDemos::stepper_medwedew().states.len(), 5);
    }

    #[test]
    fn rot_decoder_keeps_java_quirk() {
        let fsm = FSMDemos::rot_decoder();
        assert_eq!(fsm.states[5].name, "bottomSetRight");
        assert_eq!(fsm.states[5].values, "R=1");
        assert_eq!(fsm.states[7].name, "bottomSetLeft");
        assert_eq!(fsm.states[7].values, "L=1");
    }

    #[test]
    fn counter_numbers_and_initial() {
        let fsm = FSMDemos::counter(4);
        assert_eq!(fsm.states[0].number, 0);
        assert!(fsm.states[0].is_initial);
        assert_eq!(fsm.states[3].number, 3);
        assert_eq!(fsm.transitions[3].from, 3);
        assert_eq!(fsm.transitions[3].to, 0);
    }
}
