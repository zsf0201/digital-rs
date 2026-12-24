//! `digital-core` node adapter for plugin elements.

use crate::abi::ElementSpec;
use crate::error::PluginError;
use crate::registry::PluginHandle;
use crate::runtime::PluginInstance;
use digital_core::model::{CoreResult, Node, Signal, SignalId, WriteCtx, wrong_bits_message};
use std::sync::{Arc, Mutex};

/// A simulation node backed by a sandboxed plugin instance.
///
/// Evaluation errors (traps, timeouts, memory limits) do not abort the whole
/// model: the node records the error in its diagnostic log, drives its
/// outputs to zero and keeps the simulation running (SUP-10).
pub struct PluginNode {
    handle: PluginHandle,
    instance: PluginInstance,
    inputs: Vec<SignalId>,
    outputs: Vec<SignalId>,
    cached_inputs: Vec<u64>,
    errors: Arc<Mutex<Vec<String>>>,
}

impl PluginNode {
    /// Instantiates the plugin behind `handle` and binds it to the given
    /// input/output signals.  Pin counts must match the plugin description.
    pub fn new(
        handle: &PluginHandle,
        inputs: Vec<SignalId>,
        outputs: Vec<SignalId>,
    ) -> Result<Self, PluginError> {
        let instance = handle.instantiate()?;
        let spec = instance.spec();
        if inputs.len() != spec.inputs.len() {
            return Err(PluginError::InvalidArgument(format!(
                "plugin element `{}` expects {} inputs, got {}",
                spec.name,
                spec.inputs.len(),
                inputs.len()
            )));
        }
        if outputs.len() != spec.outputs.len() {
            return Err(PluginError::InvalidArgument(format!(
                "plugin element `{}` expects {} outputs, got {}",
                spec.name,
                spec.outputs.len(),
                outputs.len()
            )));
        }
        let cached_inputs = vec![0; spec.inputs.len()];
        Ok(Self {
            handle: handle.clone(),
            instance,
            inputs,
            outputs,
            cached_inputs,
            errors: Arc::new(Mutex::new(Vec::new())),
        })
    }

    pub fn handle(&self) -> &PluginHandle {
        &self.handle
    }

    pub fn spec(&self) -> &ElementSpec {
        self.instance.spec()
    }

    pub fn instance(&self) -> &PluginInstance {
        &self.instance
    }

    pub fn instance_mut(&mut self) -> &mut PluginInstance {
        &mut self.instance
    }

    /// Shared diagnostic log of evaluation errors.
    pub fn errors(&self) -> Arc<Mutex<Vec<String>>> {
        self.errors.clone()
    }

    pub fn last_error(&self) -> Option<String> {
        self.errors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last()
            .cloned()
    }
}

impl Node for PluginNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let spec = self.instance.spec();
        for (i, &id) in self.inputs.iter().enumerate() {
            let expected = spec.inputs[i].bits;
            if signals[id].bits != expected {
                return Err(wrong_bits_message(signals[id].bits, expected));
            }
            self.cached_inputs[i] = signals[id].get_value();
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let spec = self.instance.spec().clone();
        for (i, &id) in self.outputs.iter().enumerate() {
            let expected = spec.outputs[i].bits;
            if signals[id].bits != expected {
                return Err(wrong_bits_message(signals[id].bits, expected));
            }
        }
        match self.instance.eval(&self.cached_inputs) {
            Ok(values) => {
                for (&id, &value) in self.outputs.iter().zip(values.iter()) {
                    ctx.set(signals, id, value)?;
                }
            }
            Err(error) => {
                let message = error.to_string();
                self.errors
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(message);
                for &id in &self.outputs {
                    ctx.set(signals, id, 0)?;
                }
            }
        }
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }
}
