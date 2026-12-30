//! A stock Lua 5.4 VM that may compile, dump and load bytecode.

use mlua::chunk::ChunkMode;
use mlua::{Function, Lua, MultiValue, Value};

use crate::Check;

pub struct Vm(Lua);

impl Vm {
    /// # Safety of the VM
    ///
    /// Lua does not validate bytecode, so mlua only loads it in a VM made with `unsafe_new`. This one
    /// runs the repository's own hooks and mocks, and game scripts whose SHA-256 digest
    /// `extra_text::rewrite_script` matched against a measured build.
    #[allow(unsafe_code)]
    pub fn new() -> Self {
        // SAFETY: see above. The process is a developer check that holds no other state.
        Self(unsafe { Lua::unsafe_new() })
    }

    /// Compile Lua source and dump it without debug information.
    pub fn dump(&self, source: &str) -> Check<Vec<u8>> {
        let chunk = self.0.load(source).set_mode(ChunkMode::Text);
        Ok(chunk.into_function()?.dump(true))
    }

    /// Load bytecode without running it.
    pub fn load(&self, bytecode: &[u8]) -> Check<Function> {
        let chunk = self.0.load(bytecode).set_mode(ChunkMode::Binary);
        Ok(chunk.into_function()?)
    }

    /// Run a mock with the functions under test as its arguments.
    pub fn run(&self, name: &str, source: &str, functions: Vec<Function>) -> Check<()> {
        let arguments: MultiValue = functions.into_iter().map(Value::Function).collect();
        self.0
            .load(source)
            .set_name(format!("@{name}"))
            .set_mode(ChunkMode::Text)
            .call::<()>(arguments)?;
        Ok(())
    }
}
