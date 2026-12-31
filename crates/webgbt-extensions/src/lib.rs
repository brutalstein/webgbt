//! Skills, plugins and MCP servers that a user installs into WebGBT.

mod fetch;
mod hub;
mod inspect;
pub mod store;
pub mod tools;

use std::path::Path;
use std::sync::Arc;

use webgbt_core::registry::Registry;

pub use hub::Hub;
use store::Store;

/// Add the extension tools. They stay hidden until the user switches extensions on.
pub fn register(registry: &mut Registry, state: &Path) -> Arc<Hub> {
    register_with(registry, state, "https")
}

/// `schemes` are those git may use. Tests add `file`.
#[doc(hidden)]
pub fn register_with(registry: &mut Registry, state: &Path, schemes: &'static str) -> Arc<Hub> {
    let hub = Arc::new(Hub::new(Store::new(state), schemes));
    registry.register(tools::FindTools(hub.clone()));
    registry.register(tools::CallTool(hub.clone()));
    registry.register(tools::UseSkill(hub.clone()));
    registry.register(tools::InstallExtension(hub.clone()));
    registry.register(tools::EnableExtension(hub.clone()));
    hub
}
