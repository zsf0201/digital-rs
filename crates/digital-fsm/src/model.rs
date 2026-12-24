//! FSM data model: states, transitions, geometry, hit testing and layout forces.
//!
//! Port of `de.neemann.digital.fsm.{FSM,State,Transition,Movable,MouseMovable,
//! CircuitRepresentation}`.

use std::collections::HashMap;
use std::f64::consts::PI;

use digital_formats::xml::XmlElement;

use crate::error::FsmError;
use crate::expr::Expr;
use crate::svg::{Graphic, Style, draw_arrow, draw_text_cc, fsm_to_svg};
use crate::truth_table::TruthTable;

pub const DEFAULT_RAD: i32 = 70;
pub const INIT_RAD: i32 = 10;
pub const RASTER: f32 = 60.0;
const REACH: f32 = 2000.0;
const EXPANSION_TRANS: f32 = 0.001;
const MASS: f32 = 50.0;
const FRICTION: f32 = 0.8;
const MAX_FORCE: f32 = 100000.0;

/// 2D vector mirroring `VectorFloat` (f32 coordinates, y grows downwards).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

#[allow(clippy::should_implement_trait)]
impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Vec2 { x, y }
    }

    pub fn add(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x + o.x, self.y + o.y)
    }

    pub fn add_xy(self, dx: f32, dy: f32) -> Vec2 {
        Vec2::new(self.x + dx, self.y + dy)
    }

    pub fn sub(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x - o.x, self.y - o.y)
    }

    pub fn mul(self, a: f32) -> Vec2 {
        Vec2::new(self.x * a, self.y * a)
    }

    pub fn div(self, d: f32) -> Vec2 {
        Vec2::new(self.x / d, self.y / d)
    }

    pub fn dot(self, o: Vec2) -> f32 {
        self.x * o.x + self.y * o.y
    }

    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    pub fn norm(self) -> Vec2 {
        let l = self.len();
        Vec2::new(self.x / l, self.y / l)
    }

    /// Java `VectorFloat.getOrthogonal()` = `(y, -x)`.
    pub fn orthogonal(self) -> Vec2 {
        Vec2::new(self.y, -self.x)
    }

    /// Rounds to integer coordinates like Java's `new Vector(pos)`.
    pub fn rounded(self) -> Vec2 {
        Vec2::new(
            crate::svg::java_round_f32(self.x) as f32,
            crate::svg::java_round_f32(self.y) as f32,
        )
    }
}

/// Unknown XML attributes / child elements preserved for lossless round trips.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extras {
    pub attrs: Vec<(String, String)>,
    pub children: Vec<XmlElement>,
}

impl Extras {
    pub fn is_empty(&self) -> bool {
        self.attrs.is_empty() && self.children.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub number: i32,
    pub name: String,
    pub radius: i32,
    pub is_initial: bool,
    pub initial_angle: i32,
    pub default_dc: bool,
    pub values: String,
    pub position: Vec2,
    pub position_attrs: Vec<(String, String)>,
    pub extras: Extras,
}

impl Default for State {
    fn default() -> Self {
        State {
            number: -1,
            name: String::new(),
            radius: DEFAULT_RAD,
            is_initial: false,
            initial_angle: 12,
            default_dc: false,
            values: String::new(),
            position: Vec2::default(),
            position_attrs: Vec::new(),
            extras: Extras::default(),
        }
    }
}

impl State {
    pub fn new(name: impl Into<String>) -> Self {
        State {
            name: name.into(),
            ..State::default()
        }
    }

    pub fn with_number(mut self, number: i32) -> Self {
        self.number = number;
        self
    }

    pub fn with_values(mut self, values: impl Into<String>) -> Self {
        self.values = values.into();
        self
    }

    pub fn with_position(mut self, position: Vec2) -> Self {
        self.position = position;
        self
    }

    pub fn set_number(&mut self, number: i32) {
        self.number = number;
    }

    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
    }

    pub fn set_radius(&mut self, radius: i32) {
        self.radius = radius;
    }

    pub fn set_initial(&mut self, initial: bool) {
        self.is_initial = initial;
    }

    pub fn set_initial_angle(&mut self, angle: i32) {
        self.initial_angle = angle;
    }

    pub fn set_default_dc(&mut self, default_dc: bool) {
        self.default_dc = default_dc;
    }

    pub fn set_values(&mut self, values: impl Into<String>) {
        self.values = values.into();
    }

    pub fn set_position(&mut self, position: Vec2) {
        self.position = position;
    }

    pub fn visual_radius(&self) -> i32 {
        self.radius
    }

    pub fn radius_f32(&self) -> f32 {
        self.radius as f32
    }

    /// Java `State.getInitialMarkerPos`.
    pub fn initial_marker_pos(&self) -> Vec2 {
        let r = (self.radius + INIT_RAD * 6) as f64;
        let angle = 2.0 * PI / 32.0 * self.initial_angle as f64;
        self.position
            .add_xy((angle.cos() * r) as f32, -(angle.sin() * r) as f32)
    }

    /// Java `State.matches`.
    pub fn matches(&self, pos: Vec2) -> bool {
        pos.sub(self.position).len() <= self.radius as f32
    }

    /// Java `State.matchesInitial`.
    pub fn matches_initial(&self, pos: Vec2) -> bool {
        if !self.is_initial {
            return false;
        }
        pos.sub(self.initial_marker_pos()).len() <= INIT_RAD as f32
    }

    /// Java `State.toRaster`.
    pub fn to_raster(&mut self) {
        let x = crate::svg::java_round_f32(self.position.x / RASTER) as f32 * RASTER;
        let y = crate::svg::java_round_f32(self.position.y / RASTER) as f32 * RASTER;
        self.position = Vec2::new(x, y);
    }

    /// Java `State.getInitialMarkerMovable().setPosDragging`.
    pub fn drag_initial_marker(&mut self, pos: Vec2) -> bool {
        let delta = pos.sub(self.position);
        let mut angle = (-delta.y as f64).atan2(delta.x as f64) / PI * 16.0;
        if angle < 0.0 {
            angle += 32.0;
        }
        let ia = crate::svg::java_round_f64(angle);
        if self.initial_angle != ia {
            self.initial_angle = ia;
            true
        } else {
            false
        }
    }

    /// Java `State.toString`.
    pub fn display(&self) -> String {
        if !self.name.is_empty() {
            format!("{}/{}", self.name, self.number)
        } else {
            self.number.to_string()
        }
    }

    /// Java `State.calcExpansionForce` (repulsive force from other states).
    pub fn calc_expansion_force(&self, states: &[State]) -> Vec2 {
        let mut force = Vec2::default();
        for s in states {
            if std::ptr::eq(s, self) {
                continue;
            }
            add_repulsive(
                &mut force,
                self.position,
                s.position,
                REACH,
                Vec2::default(),
            );
        }
        force
    }

    /// Java `State.drawTo`.
    pub fn draw_to(&self, gr: &mut dyn Graphic, highlight: bool) {
        let style = if highlight {
            Style::highlight()
        } else {
            Style::normal()
        };
        let rad = Vec2::new(self.radius as f32, self.radius as f32);
        gr.draw_circle(self.position.sub(rad), self.position.add(rad), &style);

        if self.is_initial {
            let init_rad = Vec2::new(INIT_RAD as f32, INIT_RAD as f32);
            let pos = self.initial_marker_pos();
            let filled = Style::filled();
            gr.draw_circle(pos.sub(init_rad), pos.add(init_rad), &filled);
            let delta = self.position.sub(pos).norm();
            let a0 = pos.add(delta.mul(INIT_RAD as f32 + filled.thickness as f32));
            let a1 = self
                .position
                .sub(delta.mul(self.radius as f32 + filled.thickness as f32));
            draw_arrow(gr, a0, None, None, a1, &Style::shape_pin());
        }

        let delta = Vec2::new(0.0, Style::normal().font_size as f32);
        let mut pos = self.position.add(delta.mul(-1.0));
        let mut text = self.number.to_string();
        if self.default_dc {
            text.push_str(" DC");
        }
        draw_text_cc(gr, pos, &text, &Style::normal());
        pos = pos.add(delta);
        draw_text_cc(gr, pos, &self.name, &Style::normal());
        if !self.values.is_empty() {
            pos = pos.add(delta);
            draw_text_cc(gr, pos, &self.values, &Style::inout());
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    pub from: usize,
    pub to: usize,
    pub condition: String,
    /// True when the `.fsm` file had no `<condition>` element at all (Java
    /// `null` condition, as opposed to an empty string). Preserved so that
    /// reading and writing a file is lossless.
    pub(crate) condition_missing: bool,
    pub values: String,
    pub position: Vec2,
    pub position_attrs: Vec<(String, String)>,
    pub extras: Extras,
}

impl Transition {
    pub fn new(from: usize, to: usize, condition: impl Into<String>) -> Self {
        Transition {
            from,
            to,
            condition: condition.into(),
            condition_missing: false,
            values: String::new(),
            position: Vec2::default(),
            position_attrs: Vec::new(),
            extras: Extras::default(),
        }
    }

    /// True if the condition was absent in the source file (Java `null`).
    pub fn is_condition_missing(&self) -> bool {
        self.condition_missing
    }

    pub fn with_values(mut self, values: impl Into<String>) -> Self {
        self.values = values.into();
        self
    }

    pub fn with_position(mut self, position: Vec2) -> Self {
        self.position = position;
        self
    }

    pub fn set_condition(&mut self, condition: impl Into<String>) {
        self.condition = condition.into();
        self.condition_missing = false;
    }

    pub fn set_values(&mut self, values: impl Into<String>) {
        self.values = values.into();
    }

    /// Java `Transition.posConstrain`.
    pub fn pos_constrain(&self, position: Vec2, states: &[State]) -> Vec2 {
        if self.from != self.to
            && let (Some(from), Some(to)) = (states.get(self.from), states.get(self.to))
        {
            let mut dist = to.position.sub(from.position);
            if dist.x != 0.0 || dist.y != 0.0 {
                dist = dist.norm();
                let start = from.position.add(dist.mul(from.radius as f32));
                let end = to.position.sub(dist.mul(to.radius as f32));
                let p = position.sub(start);
                let n = dist.orthogonal();
                let l = p.dot(n);
                return start.add(end).div(2.0).add(n.mul(l));
            }
        }
        position
    }

    /// Java `Transition.setPos` / `setPosDragging` (both constrain).
    pub fn set_position(&mut self, position: Vec2, states: &[State]) {
        self.position = self.pos_constrain(position, states);
    }

    /// Java `Transition.initPos` (midpoint of the two states).
    pub fn init_pos(&mut self, states: &[State]) {
        if let (Some(from), Some(to)) = (states.get(self.from), states.get(self.to)) {
            self.position = from.position.add(to.position).div(2.0);
        }
    }

    /// Java `Transition.matches`.
    pub fn matches(&self, pos: Vec2) -> bool {
        pos.sub(self.position).len() < 50.0
    }

    /// Java `Transition.getConditionExpression`: `None` for an empty condition.
    pub fn condition_expression(&self) -> Result<Option<Expr>, FsmError> {
        if self.condition.trim().is_empty() {
            return Ok(None);
        }
        match crate::expr::parse_expression(&self.condition) {
            Ok(e) => Ok(Some(e)),
            Err(_) => Err(FsmError::Condition(self.condition.clone())),
        }
    }

    pub fn has_condition(&self) -> Result<bool, FsmError> {
        Ok(self.condition_expression()?.is_some())
    }

    /// Java `Transition.drawTo`.
    pub fn draw_to(&self, gr: &mut dyn Graphic, states: &[State], highlight: bool) {
        let (Some(from), Some(to)) = (states.get(self.from), states.get(self.to)) else {
            return;
        };
        let style = if highlight {
            Style::highlight()
        } else {
            Style::shape_pin()
        };

        if self.from == self.to {
            let dif = self.position.sub(from.position).orthogonal().mul(0.5);
            let ps = self.position.add(dif);
            let pe = self.position.sub(dif);
            let start = from
                .position
                .add(ps.sub(from.position).norm().mul(from.radius as f32 + 4.0));
            let end = to
                .position
                .add(pe.sub(to.position).norm().mul(to.radius as f32 + 6.0));
            let d0 = start.sub(from.position);
            let d3 = end.sub(to.position);
            let t = if (d0.x + d3.x).abs() > (d0.y + d3.y).abs() {
                -4.0 * (start.x + end.x - 2.0 * self.position.x) / (3.0 * (d0.x + d3.x))
            } else {
                -4.0 * (start.y + end.y - 2.0 * self.position.y) / (3.0 * (d0.y + d3.y))
            };
            let anchor0 = start.add(d0.mul(t));
            let anchor = end.add(d3.mul(t));
            draw_arrow(gr, start, Some(anchor0), Some(anchor), end, &style);
        } else {
            let n = 1.75f32;
            let corrected = self
                .position
                .mul(n)
                .add(from.position.add(to.position).mul((1.0 - n) / 2.0));
            let start = from.position.add(
                corrected
                    .sub(from.position)
                    .norm()
                    .mul(from.radius as f32 + 4.0),
            );
            let end = to.position.add(
                corrected
                    .sub(to.position)
                    .norm()
                    .mul(to.radius as f32 + 6.0),
            );
            let anchor = self.position.mul(2.0).sub(start.div(2.0)).sub(end.div(2.0));
            draw_arrow(gr, start, None, Some(anchor), end, &style);
        }

        let mut strings: Vec<String> = Vec::new();
        if !self.condition.is_empty() {
            strings.push(format!("${}$", self.condition));
        }
        if !self.values.is_empty() {
            strings.push(format!("set ${}$", self.values));
        }
        if !strings.is_empty() {
            let font_size = Style::normal().font_size as f32;
            let mut text_pos = self
                .position
                .add_xy(0.0, -font_size * (strings.len() as f32 - 1.0) / 2.0);
            if from.position.y < self.position.y && to.position.y < self.position.y {
                text_pos = text_pos.add_xy(0.0, font_size * strings.len() as f32 / 2.0);
            }
            if from.position.y > self.position.y && to.position.y > self.position.y {
                text_pos = text_pos.add_xy(0.0, -font_size * strings.len() as f32 / 2.0);
            }
            for s in strings {
                draw_text_cc(gr, text_pos, &s, &Style::normal());
                text_pos = text_pos.add_xy(0.0, font_size);
            }
        }
    }
}

/// Java `CircuitRepresentation`: maps the value of the state signal to the
/// active state and transition.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CircuitRepresentation {
    pub state_mask: i32,
    pub trans_map: HashMap<i32, usize>,
    pub state_map: HashMap<i32, usize>,
}

impl CircuitRepresentation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_state_var_bits(&mut self, bits: u32) {
        self.state_mask = if bits < 32 { (1i32 << bits) - 1 } else { -1 };
        self.trans_map.clear();
        self.state_map.clear();
    }

    pub fn add_state(&mut self, number: i32, state_index: usize) {
        self.state_map.insert(number, state_index);
    }

    pub fn add_transition(&mut self, value: i32, transition_index: usize) {
        self.trans_map.insert(value, transition_index);
    }

    pub fn get_active_state(&self, active_state_transition: i32) -> Option<usize> {
        if active_state_transition >= 0 {
            self.state_map
                .get(&(active_state_transition & self.state_mask))
                .copied()
        } else {
            None
        }
    }

    pub fn get_active_transition(&self, active_state_transition: i32) -> Option<usize> {
        self.trans_map.get(&active_state_transition).copied()
    }
}

/// The three layout helper modes (`fsm_noMove`, `fsm_moveTrans`, `fsm_moveStates`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MovingState {
    #[default]
    Stop,
    Transitions,
    Both,
}

impl MovingState {
    pub const NO_MOVE: MovingState = MovingState::Stop;
    pub const MOVE_TRANS: MovingState = MovingState::Transitions;
    pub const MOVE_STATES: MovingState = MovingState::Both;

    pub fn from_mode(mode: &str) -> Option<Self> {
        match mode {
            "noMove" => Some(MovingState::Stop),
            "moveTrans" => Some(MovingState::Transitions),
            "moveStates" => Some(MovingState::Both),
            _ => None,
        }
    }

    pub fn mode_name(self) -> &'static str {
        match self {
            MovingState::Stop => "noMove",
            MovingState::Transitions => "moveTrans",
            MovingState::Both => "moveStates",
        }
    }
}

/// A hit-testable element (Java `MouseMovable`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovableRef {
    State(usize),
    InitialMarker(usize),
    Transition(usize),
}

/// Java `FSM`.
#[derive(Clone, Debug)]
pub struct Fsm {
    pub states: Vec<State>,
    pub transitions: Vec<Transition>,
    pub extras: Extras,
    pub states_extras: Extras,
    pub transitions_extras: Extras,
    modified: bool,
    moving_state: MovingState,
    active_state_transition: i32,
    circuit_representation: Option<CircuitRepresentation>,
    state_speeds: Vec<Vec2>,
    trans_speeds: Vec<Vec2>,
}

impl Default for Fsm {
    fn default() -> Self {
        Fsm {
            states: Vec::new(),
            transitions: Vec::new(),
            extras: Extras::default(),
            states_extras: Extras::default(),
            transitions_extras: Extras::default(),
            modified: false,
            moving_state: MovingState::Stop,
            active_state_transition: -1,
            circuit_representation: None,
            state_speeds: Vec::new(),
            trans_speeds: Vec::new(),
        }
    }
}

impl PartialEq for Fsm {
    fn eq(&self, other: &Self) -> bool {
        self.states == other.states
            && self.transitions == other.transitions
            && self.extras == other.extras
            && self.states_extras == other.states_extras
            && self.transitions_extras == other.transitions_extras
    }
}

impl Fsm {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn states(&self) -> &[State] {
        &self.states
    }

    pub fn states_mut(&mut self) -> &mut [State] {
        &mut self.states
    }

    pub fn transitions(&self) -> &[Transition] {
        &self.transitions
    }

    pub fn transitions_mut(&mut self) -> &mut [Transition] {
        &mut self.transitions
    }

    pub fn state(&self, index: usize) -> Option<&State> {
        self.states.get(index)
    }

    pub fn state_mut(&mut self, index: usize) -> Option<&mut State> {
        self.states.get_mut(index)
    }

    pub fn transition(&self, index: usize) -> Option<&Transition> {
        self.transitions.get(index)
    }

    pub fn transition_mut(&mut self, index: usize) -> Option<&mut Transition> {
        self.transitions.get_mut(index)
    }

    pub fn is_modified(&self) -> bool {
        self.modified
    }

    pub fn set_modified(&mut self, modified: bool) {
        self.modified = modified;
    }

    pub(crate) fn sync_speeds(&mut self) {
        self.state_speeds.resize(self.states.len(), Vec2::default());
        self.trans_speeds
            .resize(self.transitions.len(), Vec2::default());
    }

    /// Resets transient runtime state after loading a file.
    pub(crate) fn finish_parse(&mut self) {
        self.modified = false;
        self.moving_state = MovingState::Stop;
        self.active_state_transition = -1;
        self.circuit_representation = None;
        self.state_speeds.clear();
        self.trans_speeds.clear();
        self.sync_speeds();
    }

    /// Java `FSM.add(State)`.
    pub fn add_state(&mut self, mut state: State) -> usize {
        if state.number < 0 {
            state.number = self.states.len() as i32;
        }
        if self.states.is_empty() {
            state.is_initial = true;
        }
        self.states.push(state);
        self.sync_speeds();
        self.modified = true;
        self.states.len() - 1
    }

    /// Java `FSM.add(Transition)`.
    pub fn add_transition(
        &mut self,
        from: usize,
        to: usize,
        condition: &str,
    ) -> Result<usize, FsmError> {
        self.add_transition_opt(from, to, Some(condition))
    }

    /// Adds a transition; `None` models Java's `null` condition (no
    /// `<condition>` element in the `.fsm` file).
    pub fn add_transition_opt(
        &mut self,
        from: usize,
        to: usize,
        condition: Option<&str>,
    ) -> Result<usize, FsmError> {
        if from >= self.states.len() {
            return Err(FsmError::IndexOutOfRange(format!(
                "State index {from} out of range!"
            )));
        }
        if to >= self.states.len() {
            return Err(FsmError::IndexOutOfRange(format!(
                "State index {to} out of range!"
            )));
        }
        let mut t = Transition::new(from, to, condition.unwrap_or(""));
        t.condition_missing = condition.is_none();
        t.init_pos(&self.states);
        self.transitions.push(t);
        self.sync_speeds();
        self.modified = true;
        Ok(self.transitions.len() - 1)
    }

    pub fn find_state_by_name(&self, name: &str) -> Option<usize> {
        self.states.iter().position(|s| s.name == name)
    }

    pub fn find_state_by_number(&self, number: i32) -> Option<usize> {
        self.states.iter().position(|s| s.number == number)
    }

    /// Java `FSM.transition(String, String, String)`.
    pub fn transition_by_name(
        &mut self,
        from: &str,
        to: &str,
        condition: &str,
    ) -> Result<usize, FsmError> {
        let from_idx = self
            .find_state_by_name(from)
            .ok_or_else(|| FsmError::StateNotFound(from.to_string()))?;
        let to_idx = self
            .find_state_by_name(to)
            .ok_or_else(|| FsmError::StateNotFound(to.to_string()))?;
        self.add_transition(from_idx, to_idx, condition)
    }

    /// Java `FSM.transition(int, int, String)`.
    pub fn transition_by_number(
        &mut self,
        from: i32,
        to: i32,
        condition: &str,
    ) -> Result<usize, FsmError> {
        let from_idx = self
            .find_state_by_number(from)
            .ok_or_else(|| FsmError::StateNotFound(from.to_string()))?;
        let to_idx = self
            .find_state_by_number(to)
            .ok_or_else(|| FsmError::StateNotFound(to.to_string()))?;
        self.add_transition(from_idx, to_idx, condition)
    }

    /// Java `FSM.remove(State)`: removes the state and all transitions touching it.
    pub fn remove_state(&mut self, index: usize) {
        if index >= self.states.len() {
            return;
        }
        self.states.remove(index);
        self.transitions
            .retain(|t| t.from != index && t.to != index);
        for t in &mut self.transitions {
            if t.from > index {
                t.from -= 1;
            }
            if t.to > index {
                t.to -= 1;
            }
        }
        self.sync_speeds();
        self.modified = true;
    }

    /// Java `FSM.remove(Transition)`.
    pub fn remove_transition(&mut self, index: usize) {
        if index >= self.transitions.len() {
            return;
        }
        self.transitions.remove(index);
        self.sync_speeds();
        self.modified = true;
    }

    /// Java `FSM.getInitState`.
    pub fn get_init_state(&self) -> Result<i32, FsmError> {
        for s in &self.states {
            if s.is_initial {
                return Ok(s.number);
            }
        }
        Err(FsmError::NoInitialState)
    }

    /// Java `FSM.clearInitial`.
    pub fn clear_initial(&mut self) {
        let mut changed = false;
        for s in &mut self.states {
            if s.is_initial {
                s.is_initial = false;
                changed = true;
            }
        }
        if changed {
            self.modified = true;
        }
    }

    /// Sets the initial state, clearing the flag on all other states.
    pub fn set_initial(&mut self, index: usize) {
        if index >= self.states.len() {
            return;
        }
        for (i, s) in self.states.iter_mut().enumerate() {
            s.is_initial = i == index;
        }
        self.modified = true;
    }

    /// Java `FSM.setMovingState`.
    pub fn set_moving_state(&mut self, state: MovingState) {
        if self.moving_state != state {
            self.moving_state = state;
            if state != MovingState::Both {
                for i in 0..self.states.len() {
                    self.states[i].to_raster();
                    if state == MovingState::Stop {
                        self.reconstrain_transitions_for_state(i);
                    }
                }
                self.modified = true;
            }
        }
    }

    pub fn moving_state(&self) -> MovingState {
        self.moving_state
    }

    fn reconstrain_transitions_for_state(&mut self, state_index: usize) {
        let states = &self.states;
        for t in &mut self.transitions {
            if t.from == state_index || t.to == state_index {
                t.position = t.pos_constrain(t.position, states);
            }
        }
    }

    /// Java `FSM.wasModified` for a state position change.
    pub fn set_state_pos(&mut self, index: usize, pos: Vec2, dragging: bool) {
        let Some(st) = self.states.get_mut(index) else {
            return;
        };
        if dragging {
            if st.position == pos {
                return;
            }
            st.position = pos;
        } else {
            st.position = pos;
            if self.moving_state != MovingState::Both {
                st.to_raster();
            }
        }
        self.modified = true;
        if self.moving_state == MovingState::Stop {
            self.reconstrain_transitions_for_state(index);
        }
    }

    /// Java `Transition.setPos` / `setPosDragging`.
    pub fn set_transition_pos(&mut self, index: usize, pos: Vec2, _dragging: bool) {
        let Some(t) = self.transitions.get_mut(index) else {
            return;
        };
        let constrained = t.pos_constrain(pos, &self.states);
        if t.position == constrained {
            return;
        }
        t.position = constrained;
        self.modified = true;
    }

    /// Java `State.getInitialMarkerMovable().setPosDragging`.
    pub fn set_initial_angle_from_drag(&mut self, index: usize, pos: Vec2) -> bool {
        let Some(st) = self.states.get_mut(index) else {
            return false;
        };
        if st.drag_initial_marker(pos) {
            self.modified = true;
            true
        } else {
            false
        }
    }

    pub fn set_state_number(&mut self, index: usize, number: i32) {
        if let Some(s) = self.states.get_mut(index)
            && s.number != number
        {
            s.number = number;
            self.modified = true;
        }
    }

    pub fn set_state_name(&mut self, index: usize, name: impl Into<String>) {
        if let Some(s) = self.states.get_mut(index) {
            let name = name.into();
            if s.name != name {
                s.name = name;
                self.modified = true;
            }
        }
    }

    pub fn set_state_values(&mut self, index: usize, values: impl Into<String>) {
        if let Some(s) = self.states.get_mut(index) {
            let values = values.into();
            if s.values != values {
                s.values = values;
                self.modified = true;
            }
        }
    }

    pub fn set_state_radius(&mut self, index: usize, radius: i32) {
        if let Some(s) = self.states.get_mut(index)
            && s.radius != radius
        {
            s.radius = radius;
            self.modified = true;
        }
    }

    pub fn set_state_default_dc(&mut self, index: usize, default_dc: bool) {
        if let Some(s) = self.states.get_mut(index)
            && s.default_dc != default_dc
        {
            s.default_dc = default_dc;
            self.modified = true;
        }
    }

    pub fn set_state_initial(&mut self, index: usize, initial: bool) {
        if initial {
            self.set_initial(index);
        } else if let Some(s) = self.states.get_mut(index)
            && s.is_initial
        {
            s.is_initial = false;
            self.modified = true;
        }
    }

    pub fn set_state_initial_angle(&mut self, index: usize, angle: i32) {
        if let Some(s) = self.states.get_mut(index)
            && s.initial_angle != angle
        {
            s.initial_angle = angle;
            self.modified = true;
        }
    }

    pub fn set_transition_condition(&mut self, index: usize, condition: impl Into<String>) {
        if let Some(t) = self.transitions.get_mut(index) {
            let condition = condition.into();
            if t.condition != condition || t.condition_missing {
                t.condition = condition;
                t.condition_missing = false;
                self.modified = true;
            }
        }
    }

    pub fn set_transition_values(&mut self, index: usize, values: impl Into<String>) {
        if let Some(t) = self.transitions.get_mut(index) {
            let values = values.into();
            if t.values != values {
                t.values = values;
                self.modified = true;
            }
        }
    }

    pub fn movable_pos(&self, movable: MovableRef) -> Option<Vec2> {
        match movable {
            MovableRef::State(i) => self.states.get(i).map(|s| s.position),
            MovableRef::InitialMarker(i) => self.states.get(i).map(|s| s.initial_marker_pos()),
            MovableRef::Transition(i) => self.transitions.get(i).map(|t| t.position),
        }
    }

    pub fn set_movable_pos_dragging(&mut self, movable: MovableRef, pos: Vec2) {
        match movable {
            MovableRef::State(i) => self.set_state_pos(i, pos, true),
            MovableRef::InitialMarker(i) => {
                self.set_initial_angle_from_drag(i, pos);
            }
            MovableRef::Transition(i) => self.set_transition_pos(i, pos, true),
        }
    }

    pub fn set_movable_pos(&mut self, movable: MovableRef, pos: Vec2) {
        match movable {
            MovableRef::State(i) => self.set_state_pos(i, pos, false),
            MovableRef::InitialMarker(i) => {
                self.set_initial_angle_from_drag(i, pos);
            }
            MovableRef::Transition(i) => self.set_transition_pos(i, pos, false),
        }
    }

    /// Java `FSM.getMovable(Vector)`: initial marker, then transitions, then states.
    pub fn get_movable(&self, pos: Vec2) -> Option<MovableRef> {
        let pos = pos.rounded();
        for (i, s) in self.states.iter().enumerate() {
            if s.matches_initial(pos) {
                return Some(MovableRef::InitialMarker(i));
            }
        }

        let mut found = None;
        let mut dist = f32::MAX;
        for (i, t) in self.transitions.iter().enumerate() {
            if t.matches(pos) {
                let d = pos.sub(t.position).len();
                if d < dist {
                    dist = d;
                    found = Some(MovableRef::Transition(i));
                }
            }
        }
        if found.is_some() {
            return found;
        }

        dist = f32::MAX;
        for (i, s) in self.states.iter().enumerate() {
            if s.matches(pos) {
                let d = pos.sub(s.position).len();
                if d < dist {
                    dist = d;
                    found = Some(MovableRef::State(i));
                }
            }
        }
        found
    }

    /// Java `FSM.circle`: places all states on a circle and re-centres transitions.
    pub fn circle(&mut self) -> &mut Self {
        let n = self.states.len();
        if n > 0 {
            let delta = 2.0 * PI / n as f64;
            let mut circumference = 0.0f64;
            for s in &self.states {
                circumference += s.visual_radius() as f64 * 2.0;
            }
            circumference += n as f64 * DEFAULT_RAD as f64 * 2.0;
            let rad = circumference / PI / 2.0;
            let mut phi = 0.0f64;
            for s in &mut self.states {
                s.position = Vec2::new((phi.sin() * rad) as f32, -(phi.cos() * rad) as f32);
                phi += delta;
            }
            let states = &self.states;
            for t in &mut self.transitions {
                t.init_pos(states);
            }
            self.modified = true;
        }
        self
    }

    /// Java `FSM.move(int dt, MouseMovable except)`.
    pub fn move_elements(&mut self, dt: i32, except: Option<MovableRef>) {
        if self.moving_state == MovingState::Stop {
            return;
        }
        self.sync_speeds();
        let n = self.states.len();
        let m = self.transitions.len();
        let mut state_forces = vec![Vec2::default(); n];
        let mut trans_forces = vec![Vec2::default(); m];

        for i in 0..n {
            for j in 0..n {
                if i == j {
                    continue;
                }
                let jitter = Vec2::new(
                    (((i * 31 + j * 17) as f32) * 0.618_034).fract() - 0.5,
                    (((i * 13 + j * 29) as f32) * 0.754_877).fract() - 0.5,
                )
                .mul(2.0);
                add_repulsive(
                    &mut state_forces[i],
                    self.states[i].position,
                    self.states[j].position,
                    REACH,
                    jitter,
                );
            }
        }

        for i in 0..m {
            let (from_idx, to_idx) = (self.transitions[i].from, self.transitions[i].to);
            let (Some(from), Some(to)) = (self.states.get(from_idx), self.states.get(to_idx))
            else {
                continue;
            };
            let preferred_dist = from.radius.max(to.radius) as f32 * 5.0;
            if from_idx != to_idx {
                let mut dir = from.position.sub(to.position);
                let len = dir.len();
                let d = len - preferred_dist;
                dir = dir.mul(EXPANSION_TRANS * d);
                state_forces[to_idx] = state_forces[to_idx].add(dir);
                state_forces[from_idx] = state_forces[from_idx].sub(dir);
            }

            let mut force = Vec2::default();
            let center = from.position.add(to.position).mul(0.5);
            add_attractive_to(&mut force, self.transitions[i].position, center, 1.0);
            for (s_idx, s) in self.states.iter().enumerate() {
                if (s_idx == from_idx) == (s_idx == to_idx) {
                    add_repulsive(
                        &mut force,
                        self.transitions[i].position,
                        s.position,
                        REACH,
                        Vec2::default(),
                    );
                }
            }
            for j in 0..m {
                if j != i {
                    add_repulsive(
                        &mut force,
                        self.transitions[i].position,
                        self.transitions[j].position,
                        1500.0,
                        Vec2::default(),
                    );
                }
            }
            trans_forces[i] = force;
        }

        let dt_f = dt as f32;
        if self.moving_state == MovingState::Both {
            for i in 0..n {
                if except == Some(MovableRef::State(i)) {
                    continue;
                }
                let mut force = state_forces[i];
                clamp_force(&mut force);
                let speed = self.state_speeds[i].add(force.mul(dt_f / MASS));
                let new_pos = self.states[i].position.add(speed.mul(dt_f / 1000.0));
                self.state_speeds[i] = speed.mul(FRICTION);
                self.states[i].position = new_pos;
                self.modified = true;
            }
        }
        for i in 0..m {
            if except == Some(MovableRef::Transition(i)) {
                continue;
            }
            let mut force = trans_forces[i];
            clamp_force(&mut force);
            let speed = self.trans_speeds[i].add(force.mul(dt_f / MASS));
            let new_pos = self.transitions[i].position.add(speed.mul(dt_f / 1000.0));
            self.trans_speeds[i] = speed.mul(FRICTION);
            let constrained = self.transitions[i].pos_constrain(new_pos, &self.states);
            self.transitions[i].position = constrained;
            self.modified = true;
        }
    }

    /// Java `FSM.getActiveState` (via `CircuitRepresentation`).
    pub fn get_active_state(&self) -> Option<usize> {
        self.circuit_representation
            .as_ref()
            .and_then(|cr| cr.get_active_state(self.active_state_transition))
    }

    /// Java `FSM.getActiveTransition` (via `CircuitRepresentation`).
    pub fn get_active_transition(&self) -> Option<usize> {
        self.circuit_representation
            .as_ref()
            .and_then(|cr| cr.get_active_transition(self.active_state_transition))
    }

    /// Java `FSM.setActiveStateTransition`.
    pub fn set_active_state_transition(&mut self, value: i32) -> bool {
        if self.active_state_transition != value {
            self.active_state_transition = value;
            true
        } else {
            false
        }
    }

    pub fn active_state_transition(&self) -> i32 {
        self.active_state_transition
    }

    /// Java `FSM.setCircuitRepresentation`.
    pub fn set_circuit_representation(&mut self, cr: CircuitRepresentation) {
        self.circuit_representation = Some(cr);
    }

    pub fn circuit_representation(&self) -> Option<&CircuitRepresentation> {
        self.circuit_representation.as_ref()
    }

    /// Java `FSM.drawTo`.
    pub fn draw_to(&self, gr: &mut dyn Graphic) {
        let active_state = self.get_active_state();
        let active_transition = self.get_active_transition();
        for (i, s) in self.states.iter().enumerate() {
            s.draw_to(gr, active_state == Some(i));
        }
        for (i, t) in self.transitions.iter().enumerate() {
            t.draw_to(gr, &self.states, active_transition == Some(i));
        }
    }

    /// Java `FSM.createTruthTable`.
    pub fn create_truth_table(
        &self,
        state_signal_name: Option<&str>,
    ) -> Result<TruthTable, FsmError> {
        crate::transition_table::TransitionTableCreator::new(self, state_signal_name).create()
    }

    /// Creates the truth table and attaches the resulting
    /// [`CircuitRepresentation`] to this FSM for run-time highlighting.
    pub fn create_truth_table_with_representation(
        &mut self,
        state_signal_name: Option<&str>,
    ) -> Result<TruthTable, FsmError> {
        let (table, cr) =
            crate::transition_table::TransitionTableCreator::new(self, state_signal_name)
                .create_with_representation()?;
        self.set_circuit_representation(cr);
        Ok(table)
    }

    /// Java `FSM.transition.toString()`.
    pub fn transition_display(&self, index: usize) -> String {
        let Some(t) = self.transitions.get(index) else {
            return String::new();
        };
        let from = self
            .states
            .get(t.from)
            .map(|s| s.display())
            .unwrap_or_default();
        let to = self
            .states
            .get(t.to)
            .map(|s| s.display())
            .unwrap_or_default();
        format!("{from} --[{}]-> {to}", t.condition)
    }

    /// Exports the diagram as SVG (same layout as `FSMFrame`'s SVG export).
    pub fn to_svg(&self) -> String {
        fsm_to_svg(self)
    }

    /// Writes the SVG export to `path`.
    pub fn export_svg(&self, path: impl AsRef<std::path::Path>) -> Result<(), FsmError> {
        std::fs::write(path, self.to_svg())?;
        Ok(())
    }
}

fn clamp_force(force: &mut Vec2) {
    let check = MAX_FORCE / std::f32::consts::SQRT_2;
    if force.x.abs() > check || force.y.abs() > check {
        let len = force.len();
        if len > MAX_FORCE {
            *force = force.norm().mul(MAX_FORCE);
        }
    }
}

fn add_repulsive(force: &mut Vec2, position: Vec2, other: Vec2, reach: f32, zero_jitter: Vec2) {
    let dif = position.sub(other);
    let dist = dif.len();
    if dist == 0.0 {
        *force = force.add(zero_jitter);
    } else {
        let f = reach * reach / (dist * dist) / 2.0;
        *force = force.add(dif.norm().mul(f));
    }
}

fn add_attractive_to(force: &mut Vec2, position: Vec2, target: Vec2, scale: f32) {
    *force = force.add(target.sub(position).mul(scale));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_geometry_and_hit_testing() {
        let mut s = State::new("a").with_position(Vec2::new(0.0, 0.0));
        assert!(s.matches(Vec2::new(10.0, 10.0)));
        assert!(!s.matches(Vec2::new(100.0, 0.0)));
        s.set_initial(true);
        let marker = s.initial_marker_pos();
        assert!(s.matches_initial(marker));
        assert!(!s.matches_initial(Vec2::new(0.0, 0.0)));
        s.set_position(Vec2::new(31.0, -31.0));
        s.to_raster();
        assert_eq!(s.position, Vec2::new(60.0, -60.0));
    }

    #[test]
    fn state_expansion_force_decreases_with_distance() {
        let a = State::new("a").with_position(Vec2::new(0.0, 0.0));
        let b = State::new("b").with_position(Vec2::new(100.0, 0.0));
        let f1 = a.calc_expansion_force(&[a.clone(), b.clone()]);
        assert!(f1.y.abs() < 1e-5);
        assert!(f1.x <= 0.0);
        let b2 = State::new("b").with_position(Vec2::new(200.0, 0.0));
        let f2 = a.calc_expansion_force(&[a.clone(), b2]);
        assert!(f2.x <= 0.0);
        assert!(f2.x.abs() < f1.x.abs());
    }

    #[test]
    fn transition_force_directions() {
        let a = State::new("a").with_position(Vec2::new(0.0, 0.0));
        let b = State::new("b").with_position(Vec2::new(10.0, 0.0));
        let mut fsm = Fsm::new();
        fsm.add_state(a);
        fsm.add_state(b);
        fsm.add_transition(0, 1, "").unwrap();
        // preferred distance is 70*5 = 350, so the states are pulled apart
        fsm.set_moving_state(MovingState::Both);
        fsm.move_elements(10, None);
        assert!(fsm.states[0].position.x < 0.0);
        assert!(fsm.states[1].position.x > 10.0);
    }

    #[test]
    fn hit_testing_priority() {
        let mut fsm = Fsm::new();
        let s0 = fsm.add_state(State::new("a").with_position(Vec2::new(0.0, 0.0)));
        let s1 = fsm.add_state(State::new("b").with_position(Vec2::new(300.0, 0.0)));
        let t = fsm.add_transition(s0, s1, "x").unwrap();
        assert_eq!(
            fsm.get_movable(Vec2::new(0.0, 0.0)),
            Some(MovableRef::State(s0))
        );
        assert_eq!(
            fsm.get_movable(Vec2::new(300.0, 0.0)),
            Some(MovableRef::State(s1))
        );
        let tpos = fsm.transitions[t].position;
        assert_eq!(fsm.get_movable(tpos), Some(MovableRef::Transition(t)));
        let marker = fsm.states[0].initial_marker_pos();
        assert_eq!(fsm.get_movable(marker), Some(MovableRef::InitialMarker(s0)));
    }

    #[test]
    fn remove_state_removes_transitions_and_fixes_indices() {
        let mut fsm = Fsm::new();
        let s0 = fsm.add_state(State::new("a"));
        let s1 = fsm.add_state(State::new("b"));
        let s2 = fsm.add_state(State::new("c"));
        fsm.add_transition(s0, s1, "").unwrap();
        fsm.add_transition(s1, s2, "").unwrap();
        fsm.add_transition(s2, s0, "").unwrap();
        fsm.remove_state(s1);
        assert_eq!(fsm.states.len(), 2);
        assert_eq!(fsm.transitions.len(), 1);
        assert_eq!(fsm.transitions[0].from, 1);
        assert_eq!(fsm.transitions[0].to, 0);
    }
}
