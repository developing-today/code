//! A single, import-free `roc-web-wasm` v1 guest host. No browser, shell, or WASI services.
//!
//! Speaks the `web_*` guest ABI v1 defined in `../roc-web-wasm/ABI.md`:
//! requires exported linear `memory`, verifies `web_abi_version() -> 1`,
//! initializes via `web_init(0)`, delivers UTF-8 inputs via
//! `web_alloc`/`web_update`/`web_free` (participant `1`, 256 KiB cap), and
//! reads owned UTF-8/JSON copies from the shared `web_out_len` slot via
//! `web_view` and `web_records` (1 MiB cap) under a 64 MiB linear memory
//! limit and 500M fuel per call.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use wasmi::{
    Config, Engine, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder,
};

const FUEL: u64 = 500_000_000;
/// One model, fixed seed zero and participant 1. Discard after a trap.
pub struct Guest {
    store: Store<StoreLimits>,
    instance: Instance,
    memory: Memory,
    model: Option<i32>,
}

impl Guest {
    /// Instantiate the v1 ABI and initialize its model.
    pub fn new(bytes: &[u8]) -> Result<Self> {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, bytes)?;
        let limits = StoreLimitsBuilder::new()
            .memory_size(64 * 1024 * 1024)
            .memories(1)
            .build();
        let mut store = Store::new(&engine, limits);
        store.limiter(|s| s);
        store.set_fuel(FUEL)?;
        let instance = Linker::new(&engine)
            .instantiate(&mut store, &module)?
            .start(&mut store)?;
        let memory = instance
            .get_memory(&store, "memory")
            .context("missing WebAssembly memory")?;
        let version = instance
            .get_typed_func::<(), i32>(&store, "web_abi_version")?
            .call(&mut store, ())?;
        ensure!(version == 1, "expected roc-web-wasm ABI 1, got {version}");
        let model = instance
            .get_typed_func::<i64, i32>(&store, "web_init")?
            .call(&mut store, 0)?;
        Ok(Self {
            store,
            instance,
            memory,
            model: Some(model),
        })
    }

    /// Deliver a UTF-8 command or structured form action to the running guest.
    pub fn update(&mut self, input: &str) -> Result<()> {
        ensure!(
            input.len() <= 256 * 1024,
            "command exceeds desktop input limit"
        );
        let s = &mut self.store;
        s.set_fuel(FUEL)?;
        let alloc = self.instance.get_typed_func::<i32, i32>(&*s, "web_alloc")?;
        let free = self
            .instance
            .get_typed_func::<(i32, i32), ()>(&*s, "web_free")?;
        let update = self
            .instance
            .get_typed_func::<(i32, i32, i32, i32), i32>(&*s, "web_update")?;
        let len = i32::try_from(input.len())?;
        let ptr = alloc.call(&mut *s, len.max(1))?;
        // web_update consumes the previous model. Drop the guest on a trap.
        let model = self.model.take().context("guest has stopped")?;
        let result = self
            .memory
            .write(&mut *s, ptr as u32 as usize, input.as_bytes())
            .map_err(anyhow::Error::from)
            .and_then(|()| Ok(update.call(&mut *s, (model, 1, ptr, len))?));
        free.call(&mut *s, (ptr, len.max(1)))?;
        self.model = Some(result?);
        Ok(())
    }

    /// Copy the records document while the guest output buffer is valid.
    pub fn records(&mut self) -> Result<Value> {
        Ok(serde_json::from_slice(&self.read_output("web_records")?)?)
    }

    /// Return the guest's current view as owned UTF-8 without assuming a schema.
    pub fn view(&mut self) -> Result<String> {
        Ok(String::from_utf8(self.read_output("web_view")?)?)
    }

    fn read_output(&mut self, export: &str) -> Result<Vec<u8>> {
        let s = &mut self.store;
        s.set_fuel(FUEL)?;
        let ptr = self
            .instance
            .get_typed_func::<i32, i32>(&*s, export)?
            .call(&mut *s, self.model.context("guest has stopped")?)? as u32
            as usize;
        let len = self
            .instance
            .get_typed_func::<(), i32>(&*s, "web_out_len")?
            .call(&mut *s, ())? as u32 as usize;
        ensure!(
            len <= 1024 * 1024,
            "guest document exceeds desktop output limit"
        );
        let mut bytes = vec![0; len];
        self.memory.read(&*s, ptr, &mut bytes)?;
        Ok(bytes)
    }
}
