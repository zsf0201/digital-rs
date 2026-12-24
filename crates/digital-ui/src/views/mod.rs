//! Reusable GPUI view components for the Digital-RS workspace.
//!
//! Every view is a stateless renderer driven by simple data props and an
//! optional handler bundle. Colours, sizes, radii and motion durations come
//! from [`crate::Theme`]; UI copy is either passed in by the caller or looked
//! up through [`crate::t`].

use std::rc::Rc;

use gpui::{App, Window};

pub mod attribute_dialog;
pub mod data_editor;
pub mod fsm;
pub mod hdl;
pub mod help;
pub mod paint;
pub mod plugin_manager;
pub mod tests;
pub mod truth_table;
pub mod waveform;

/// Shared callback type for view events.
pub type Handler<E> = Rc<dyn Fn(&E, &mut Window, &mut App)>;
