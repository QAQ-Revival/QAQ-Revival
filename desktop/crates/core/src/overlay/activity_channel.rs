//! The shared memory in which the loader reports the values of Mod flags every frame.

use std::path::Path;

pub const MAX_SENSORS: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub token: u32,
    /// The game's clock in seconds.
    pub tick: f32,
    pub flags: Vec<f32>,
}

/// True when the `d3d11.dll` in a loader's folder reports flags.
pub fn supports_activity_channel(_root: &Path) -> bool {
    todo!()
}

/// A reader of one mapping, opened on the first read.
#[derive(Default)]
pub struct ActivityChannel {}

impl ActivityChannel {
    pub fn read(&mut self, _token: u32, _count: usize) -> Option<Sample> {
        todo!()
    }
    pub fn close(&mut self) {
        todo!()
    }
}
