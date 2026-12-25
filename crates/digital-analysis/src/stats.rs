//! Circuit statistics and speed test (`core/stats/Statistics.java`,
//! `core/SpeedTest.java`).

use crate::error::AnalysisError;
use digital_core::model::Model;
use std::collections::BTreeMap;
use std::time::Instant;

/// One aggregated row of the circuit statistics table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatisticsRow {
    pub name: String,
    pub inputs: u32,
    pub bits: u32,
    pub addr_bits: u32,
    pub count: u32,
}

/// Aggregated component statistics of a model (`Statistics`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Statistics {
    rows: Vec<StatisticsRow>,
}

impl Statistics {
    /// Aggregates the model's node contributions by `(name, inputs, bits,
    /// addrBits)`, sorted in the same order as Java's `TreeMap`.
    pub fn new(model: &Model) -> Self {
        let mut map: BTreeMap<(String, u32, u32, u32), u32> = BTreeMap::new();
        for e in &model.stats_entries {
            *map.entry((e.name.clone(), e.inputs, e.data_bits, e.addr_bits))
                .or_insert(0) += 1;
        }
        let rows = map
            .into_iter()
            .map(|((name, inputs, bits, addr_bits), count)| StatisticsRow {
                name,
                inputs,
                bits,
                addr_bits,
                count,
            })
            .collect();
        Statistics { rows }
    }

    pub fn rows(&self) -> &[StatisticsRow] {
        &self.rows
    }

    /// Renders the statistics as the CSV table used by the CLI `stats`
    /// command. Zero values are rendered as empty cells.
    pub fn to_csv(&self) -> String {
        let mut csv = String::new();
        csv.push_str("Component,Inputs,Bits,Addr. Bits,Number\n");
        let cell = |v: u32| if v == 0 { String::new() } else { v.to_string() };
        for r in &self.rows {
            csv.push_str(&format!(
                "{},{},{},{},{}\n",
                r.name,
                cell(r.inputs),
                cell(r.bits),
                cell(r.addr_bits),
                cell(r.count)
            ));
        }
        csv
    }
}

/// Result of a speed test run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeedTestResult {
    pub cycles: u64,
    pub time_seconds: f64,
    pub frequency: f64,
}

/// Measures the maximum clock frequency of a model (`SpeedTest`).
pub struct SpeedTest<'a> {
    model: &'a mut Model,
}

impl<'a> SpeedTest<'a> {
    pub fn new(model: &'a mut Model) -> Self {
        SpeedTest { model }
    }

    /// Runs the default test (10000 steps per loop, at least one second) and
    /// returns the maximal frequency in Hz.
    pub fn calculate(&mut self) -> Result<f64, AnalysisError> {
        Ok(self.calculate_result()?.frequency)
    }

    /// Runs the default test and returns cycles, elapsed time and frequency.
    pub fn calculate_result(&mut self) -> Result<SpeedTestResult, AnalysisError> {
        self.run(1000, 10_000)
    }

    /// Runs the test with a custom duration and loop counter.
    pub fn calculate_for(
        &mut self,
        duration_ms: u64,
        loop_counter: u32,
    ) -> Result<SpeedTestResult, AnalysisError> {
        self.run(duration_ms, loop_counter)
    }

    fn run(
        &mut self,
        duration_ms: u64,
        loop_counter: u32,
    ) -> Result<SpeedTestResult, AnalysisError> {
        let clocks = self.model.clocks.clone();
        if clocks.is_empty() {
            return Err(AnalysisError::new("No clock found in logic"));
        }
        if clocks.len() > 1 {
            return Err(AnalysisError::new("There is more than one clock"));
        }
        let clock_id = clocks[0].id;

        self.model.init();
        if let Some(err) = self.model.error() {
            return Err(AnalysisError::new(err.message.clone()));
        }

        let mut state = self.model.signals[clock_id].get_value() & 1;
        let start = Instant::now();
        let mut loops = 0u64;
        loop {
            for _ in 0..loop_counter {
                state = 1 - state;
                self.model
                    .drive(clock_id, state, 0)
                    .map_err(|e| AnalysisError::new(e.message))?;
                self.model.do_step();
                if let Some(err) = self.model.error() {
                    return Err(AnalysisError::new(err.message.clone()));
                }
            }
            loops += 1;
            if loop_counter == 0 || start.elapsed().as_millis() as u64 >= duration_ms {
                break;
            }
        }

        let cycles = loops * u64::from(loop_counter) / 2;
        let time_seconds = start.elapsed().as_secs_f64();
        let frequency = if time_seconds > 0.0 {
            cycles as f64 / time_seconds
        } else {
            0.0
        };
        Ok(SpeedTestResult {
            cycles,
            time_seconds,
            frequency,
        })
    }
}
