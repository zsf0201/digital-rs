//! Headless FSM editor logic (port of `fsm.gui.FSMComponent` / `FSMFrame`).
//!
//! The editor owns the FSM, a view transform (zoom/pan/fit), drag state and
//! the "new transition" gesture. UI code can either call the high level
//! `mouse_*` methods or use the returned [`ClickAction`] to open its own
//! dialogs for creating/editing states and transitions.

use crate::model::{Fsm, MovableRef, MovingState, State, Vec2};
use crate::svg::{Graphic, MinMaxGraphic, Polygon, Style, java_round_f64};

/// Affine view transform: `screen = world * scale + (tx, ty)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewTransform {
    pub scale: f64,
    pub tx: f64,
    pub ty: f64,
}

impl Default for ViewTransform {
    fn default() -> Self {
        ViewTransform {
            scale: 1.0,
            tx: 0.0,
            ty: 0.0,
        }
    }
}

impl ViewTransform {
    pub fn screen_to_world(&self, screen: Vec2) -> Vec2 {
        Vec2::new(
            ((screen.x as f64 - self.tx) / self.scale) as f32,
            ((screen.y as f64 - self.ty) / self.scale) as f32,
        )
    }

    /// Java `FSMComponent.getPosVector`: inverse transform rounded to integers.
    pub fn screen_to_world_rounded(&self, screen: Vec2) -> Vec2 {
        let wx = (screen.x as f64 - self.tx) / self.scale;
        let wy = (screen.y as f64 - self.ty) / self.scale;
        Vec2::new(java_round_f64(wx) as f32, java_round_f64(wy) as f32)
    }

    pub fn world_to_screen(&self, world: Vec2) -> Vec2 {
        Vec2::new(
            (world.x as f64 * self.scale + self.tx) as f32,
            (world.y as f64 * self.scale + self.ty) as f32,
        )
    }

    /// Java wheel zoom: keeps the world point under the cursor fixed.
    pub fn zoom_at_world(&mut self, world: Vec2, factor: f64) {
        let old = self.scale;
        self.scale *= factor;
        self.tx += (old - self.scale) * world.x as f64;
        self.ty += (old - self.scale) * world.y as f64;
    }

    /// Java `transform.translate(delta.x / s, delta.y / s)` in screen space.
    pub fn pan_screen(&mut self, dx: f64, dy: f64) {
        self.tx += dx;
        self.ty += dy;
    }

    /// Java `FSMComponent.fitFSM`. Returns `false` if the content is empty or
    /// the viewport has zero size (the transform is left unchanged).
    pub fn fit(&mut self, min: Vec2, max: Vec2, width: f32, height: f32) -> bool {
        if width == 0.0 || height == 0.0 {
            return false;
        }
        let delta_x = (max.x - min.x) as f64;
        let delta_y = (max.y - min.y) as f64;
        let sx = width as f64 / (delta_x + 8.0);
        let sy = height as f64 / (delta_y + 8.0);
        let s = sx.min(sy);
        let center_x = ((min.x as i32 + max.x as i32) / 2) as f64;
        let center_y = ((min.y as i32 + max.y as i32) / 2) as f64;
        let dif_x = (width as i32 / 2) as f64;
        let dif_y = (height as i32 / 2) as f64;
        self.scale = s;
        self.tx = dif_x - s * center_x;
        self.ty = dif_y - s * center_y;
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Primary,
    Secondary,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClickAction {
    CreateState(Vec2),
    EditState(usize),
    EditTransition(usize),
}

#[derive(Clone, Copy, Debug)]
struct DragState {
    element: MovableRef,
    delta: Vec2,
}

#[derive(Clone, Copy, Debug)]
struct NewTransitionState {
    from_state: usize,
    start_pos: Vec2,
}

pub struct FsmEditor {
    pub fsm: Fsm,
    pub view: ViewTransform,
    viewport: (f32, f32),
    is_manual_scale: bool,
    drag: Option<DragState>,
    new_transition: Option<NewTransitionState>,
    last_mouse_pos: Vec2,
    press_pos: Vec2,
    screen_drag: bool,
    last_condition: String,
}

impl Default for FsmEditor {
    fn default() -> Self {
        FsmEditor::new(Fsm::new())
    }
}

impl FsmEditor {
    pub fn new(fsm: Fsm) -> Self {
        FsmEditor {
            fsm,
            view: ViewTransform::default(),
            viewport: (0.0, 0.0),
            is_manual_scale: false,
            drag: None,
            new_transition: None,
            last_mouse_pos: Vec2::default(),
            press_pos: Vec2::default(),
            screen_drag: false,
            last_condition: String::new(),
        }
    }

    pub fn fsm(&self) -> &Fsm {
        &self.fsm
    }

    pub fn fsm_mut(&mut self) -> &mut Fsm {
        &mut self.fsm
    }

    pub fn viewport(&self) -> (f32, f32) {
        self.viewport
    }

    pub fn is_manual_scale(&self) -> bool {
        self.is_manual_scale
    }

    pub fn last_condition(&self) -> &str {
        &self.last_condition
    }

    pub fn set_last_condition(&mut self, condition: impl Into<String>) {
        self.last_condition = condition.into();
    }

    pub fn screen_to_world(&self, screen: Vec2) -> Vec2 {
        self.view.screen_to_world_rounded(screen)
    }

    pub fn world_to_screen(&self, world: Vec2) -> Vec2 {
        self.view.world_to_screen(world)
    }

    /// Java `FSMComponent.fitFSM`.
    pub fn fit(&mut self, width: f32, height: f32) {
        self.viewport = (width, height);
        let mut mm = MinMaxGraphic::new();
        self.fsm.draw_to(&mut mm);
        if let Some((min, max)) = mm.min_max() {
            self.is_manual_scale = !self.view.fit(min, max, width, height);
        } else {
            self.is_manual_scale = true;
        }
    }

    /// Java mouse wheel zoom (`Math.pow(0.9, rotation)`).
    pub fn zoom_wheel(&mut self, screen: Vec2, rotation: i32) {
        let factor = 0.9f64.powi(rotation);
        let pos = self.view.screen_to_world_rounded(screen);
        self.view.zoom_at_world(pos, factor);
        self.is_manual_scale = true;
    }

    /// Java `FSMComponent.scaleCircuit`.
    pub fn zoom_center(&mut self, factor: f64) {
        let (w, h) = self.viewport;
        let pos = self
            .view
            .screen_to_world_rounded(Vec2::new(w / 2.0, h / 2.0));
        self.view.zoom_at_world(pos, factor);
        self.is_manual_scale = true;
    }

    pub fn mouse_press(&mut self, screen: Vec2, button: MouseButton) {
        let world = self.view.screen_to_world_rounded(screen);
        self.press_pos = screen;
        self.screen_drag = false;
        match button {
            MouseButton::Primary => {
                if let Some(el) = self.fsm.get_movable(world)
                    && let Some(pos) = self.fsm.movable_pos(el)
                {
                    self.drag = Some(DragState {
                        element: el,
                        delta: world.sub(pos),
                    });
                }
            }
            MouseButton::Secondary => {
                if let Some(MovableRef::State(idx)) = self.fsm.get_movable(world) {
                    self.new_transition = Some(NewTransitionState {
                        from_state: idx,
                        start_pos: world,
                    });
                }
                self.screen_drag = true;
            }
        }
    }

    pub fn mouse_drag(&mut self, screen: Vec2) {
        let world = self.view.screen_to_world_rounded(screen);
        self.last_mouse_pos = world;
        if self.drag.is_none() && self.new_transition.is_none() && self.screen_drag {
            let delta = screen.sub(self.press_pos);
            self.view.pan_screen(delta.x as f64, delta.y as f64);
            self.press_pos = screen;
            self.is_manual_scale = true;
        }
        if let Some(drag) = self.drag {
            let pos = world.sub(drag.delta);
            self.fsm.set_movable_pos_dragging(drag.element, pos);
        }
    }

    pub fn mouse_release(&mut self, screen: Vec2) {
        let world = self.view.screen_to_world_rounded(screen);
        if let Some(drag) = self.drag.take() {
            let pos = world.sub(drag.delta);
            self.fsm.set_movable_pos(drag.element, pos);
        }
        if let Some(nt) = self.new_transition.take()
            && nt.start_pos.sub(world).len() > 10.0
            && let Some(MovableRef::State(target)) = self.fsm.get_movable(world)
        {
            let _ = self
                .fsm
                .add_transition(nt.from_state, target, &self.last_condition);
        }
        self.screen_drag = false;
    }

    /// Java `mouseClicked`: secondary click reports what the UI should open.
    pub fn mouse_click(&mut self, screen: Vec2, button: MouseButton) -> Option<ClickAction> {
        if button != MouseButton::Secondary {
            return None;
        }
        let world = self.view.screen_to_world_rounded(screen);
        match self.fsm.get_movable(world) {
            None => Some(ClickAction::CreateState(world)),
            Some(MovableRef::State(idx)) => Some(ClickAction::EditState(idx)),
            Some(MovableRef::Transition(idx)) => Some(ClickAction::EditTransition(idx)),
            Some(MovableRef::InitialMarker(_)) => None,
        }
    }

    /// Java delete action (Del/Backspace over the element under the cursor).
    pub fn delete_at(&mut self, screen: Vec2) -> bool {
        let world = self.view.screen_to_world_rounded(screen);
        self.delete_at_world(world)
    }

    pub fn delete_at_world(&mut self, world: Vec2) -> bool {
        match self.fsm.get_movable(world) {
            Some(MovableRef::State(idx)) => {
                self.fsm.remove_state(idx);
                true
            }
            Some(MovableRef::Transition(idx)) => {
                self.fsm.remove_transition(idx);
                true
            }
            _ => false,
        }
    }

    /// Java `FSMComponent.createNewState` (without the attribute dialog).
    pub fn create_state_at(
        &mut self,
        world: Vec2,
        name: impl Into<String>,
        number: i32,
        values: impl Into<String>,
    ) -> usize {
        let mut s = State::new(name);
        s.number = number;
        s.values = values.into();
        s.position = world;
        s.to_raster();
        self.fsm.add_state(s)
    }

    /// Java `FSMComponent.editState`.
    #[allow(clippy::too_many_arguments)]
    pub fn edit_state(
        &mut self,
        index: usize,
        number: i32,
        initial: bool,
        default_dc: bool,
        values: impl Into<String>,
        radius: i32,
        name: impl Into<String>,
    ) {
        self.fsm.set_state_number(index, number);
        self.fsm.set_state_initial(index, initial);
        self.fsm.set_state_default_dc(index, default_dc);
        self.fsm.set_state_values(index, values);
        self.fsm.set_state_radius(index, radius);
        self.fsm.set_state_name(index, name);
    }

    /// Java `FSMComponent.editTransition`.
    pub fn edit_transition(
        &mut self,
        index: usize,
        condition: impl Into<String>,
        values: impl Into<String>,
    ) {
        let condition = condition.into();
        self.last_condition = condition.clone();
        self.fsm.set_transition_condition(index, condition);
        self.fsm.set_transition_values(index, values);
    }

    pub fn set_moving_state(&mut self, state: MovingState) {
        self.fsm.set_moving_state(state);
    }

    pub fn moving_state(&self) -> MovingState {
        self.fsm.moving_state()
    }

    /// One layout timer tick (Java timer runs 100 steps of 10 ms).
    pub fn layout_tick(&mut self) {
        if self.fsm.moving_state() == MovingState::Stop {
            return;
        }
        let except = self.drag.map(|d| d.element);
        for _ in 0..100 {
            self.fsm.move_elements(10, except);
        }
    }

    pub fn layout_step(&mut self, dt: i32) {
        let except = self.drag.map(|d| d.element);
        self.fsm.move_elements(dt, except);
    }

    /// Preview of the transition currently being dragged (from state position
    /// to the last mouse position), if the drag exceeds the 10px threshold.
    pub fn new_transition_preview(&self) -> Option<(Vec2, Vec2)> {
        let nt = self.new_transition?;
        let dif = self.last_mouse_pos.sub(nt.start_pos);
        if dif.x.abs().max(dif.y.abs()) <= 10.0 {
            return None;
        }
        let from_pos = self.fsm.states.get(nt.from_state)?.position;
        Some((from_pos, self.last_mouse_pos))
    }

    /// Java `FSMComponent.paintComponent` preview arrow.
    pub fn draw_preview(&self, gr: &mut dyn Graphic) {
        let Some(nt) = self.new_transition else {
            return;
        };
        let dif = self.last_mouse_pos.sub(nt.start_pos);
        if dif.x.abs().max(dif.y.abs()) <= 10.0 {
            return;
        }
        let Some(from) = self.fsm.states.get(nt.from_state) else {
            return;
        };
        let d = self.last_mouse_pos.sub(from.position).norm().mul(16.0);
        let a = d.orthogonal().norm().mul(8.0);
        let mut poly = Polygon::new(false);
        poly.add_point(self.last_mouse_pos.sub(d).add(a));
        poly.add_point(self.last_mouse_pos);
        poly.add_point(self.last_mouse_pos.sub(d).sub(a));
        gr.draw_polygon(&poly, &Style::shape_pin());
        gr.draw_line(
            from.position,
            self.last_mouse_pos.sub(d.mul(0.2)),
            &Style::shape_pin(),
        );
    }

    /// Draws the FSM and the new-transition preview.
    pub fn draw_to(&self, gr: &mut dyn Graphic) {
        self.fsm.draw_to(gr);
        self.draw_preview(gr);
    }

    /// SVG export of the FSM (preview excluded, matching `FSMFrame` export).
    pub fn to_svg(&self) -> String {
        self.fsm.to_svg()
    }

    pub fn set_active_state_transition(&mut self, value: i32) -> bool {
        self.fsm.set_active_state_transition(value)
    }

    pub fn active_state(&self) -> Option<usize> {
        self.fsm.get_active_state()
    }

    pub fn active_transition(&self) -> Option<usize> {
        self.fsm.get_active_transition()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::MovingState;

    fn demo_fsm() -> Fsm {
        let mut fsm = Fsm::new();
        let a = fsm.add_state(State::new("a").with_position(Vec2::new(0.0, 0.0)));
        let b = fsm.add_state(State::new("b").with_position(Vec2::new(300.0, 0.0)));
        fsm.add_transition(a, b, "Run").unwrap();
        fsm
    }

    #[test]
    fn fit_and_screen_roundtrip() {
        let mut ed = FsmEditor::new(demo_fsm());
        ed.fit(600.0, 600.0);
        assert!(!ed.is_manual_scale());
        let screen = ed.world_to_screen(Vec2::new(0.0, 0.0));
        let world = ed.screen_to_world(screen);
        assert_eq!(world, Vec2::new(0.0, 0.0));
        let screen_b = ed.world_to_screen(Vec2::new(300.0, 0.0));
        let world_b = ed.screen_to_world(screen_b);
        assert_eq!(world_b, Vec2::new(300.0, 0.0));
    }

    #[test]
    fn drag_state_moves_and_snaps_on_release() {
        let mut ed = FsmEditor::new(demo_fsm());
        ed.fit(600.0, 600.0);
        let start = ed.world_to_screen(Vec2::new(0.0, 0.0));
        ed.mouse_press(start, MouseButton::Primary);
        let target = ed.world_to_screen(Vec2::new(75.0, 40.0));
        ed.mouse_drag(target);
        // dragging does not snap to raster
        assert_eq!(ed.fsm.states[0].position, Vec2::new(75.0, 40.0));
        ed.mouse_release(target);
        // release snaps to 60px raster
        assert_eq!(ed.fsm.states[0].position, Vec2::new(60.0, 60.0));
    }

    #[test]
    fn secondary_drag_creates_transition() {
        let mut ed = FsmEditor::new(demo_fsm());
        ed.fit(600.0, 600.0);
        let a = ed.world_to_screen(Vec2::new(0.0, 0.0));
        let b = ed.world_to_screen(Vec2::new(300.0, 0.0));
        ed.mouse_press(a, MouseButton::Secondary);
        ed.mouse_drag(b);
        assert!(ed.new_transition_preview().is_some());
        ed.mouse_release(b);
        assert_eq!(ed.fsm.transitions.len(), 2);
        assert_eq!(ed.fsm.transitions[1].from, 0);
        assert_eq!(ed.fsm.transitions[1].to, 1);
    }

    #[test]
    fn click_actions_and_delete() {
        let mut ed = FsmEditor::new(demo_fsm());
        ed.fit(600.0, 600.0);
        let a = ed.world_to_screen(Vec2::new(0.0, 0.0));
        assert_eq!(
            ed.mouse_click(a, MouseButton::Secondary),
            Some(ClickAction::EditState(0))
        );
        let empty = ed.world_to_screen(Vec2::new(150.0, 200.0));
        assert!(matches!(
            ed.mouse_click(empty, MouseButton::Secondary),
            Some(ClickAction::CreateState(_))
        ));
        assert!(ed.delete_at(a));
        assert_eq!(ed.fsm.states.len(), 1);
        assert_eq!(ed.fsm.transitions.len(), 0);
    }

    #[test]
    fn layout_modes_move_transitions_and_states() {
        let mut ed = FsmEditor::new(demo_fsm());
        // Move the transition off the midpoint so the attractive force is non-zero.
        ed.fsm.set_transition_pos(0, Vec2::new(150.0, 100.0), true);
        ed.set_moving_state(MovingState::Transitions);
        let before_states = ed.fsm.states.clone();
        let before_trans = ed.fsm.transitions[0].position;
        ed.layout_tick();
        assert_eq!(ed.fsm.states, before_states);
        assert_ne!(ed.fsm.transitions[0].position, before_trans);

        ed.set_moving_state(MovingState::Both);
        let before_a = ed.fsm.states[0].position;
        ed.layout_tick();
        assert_ne!(ed.fsm.states[0].position, before_a);
    }
}
