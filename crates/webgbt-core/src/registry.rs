use std::collections::BTreeMap;
use std::sync::Arc;

use webgbt_protocol::ToolSpec;

use crate::Config;
use crate::tool::{Need, Tool};

/// The tools of this process, by name.
#[derive(Default, Clone)]
pub struct Registry {
    tools: BTreeMap<String, Arc<dyn Tool>>,
}

impl Registry {
    /// Two tools with one name is a programming error, not something to resolve silently.
    pub fn register(&mut self, tool: impl Tool) {
        let name = tool.spec().name;
        assert!(self.tools.insert(name.clone(), Arc::new(tool)).is_none(), "tool '{name}' is registered twice");
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(name).cloned()
    }

    pub fn stop(&self) {
        self.tools.values().for_each(|tool| tool.stop());
    }

    /// Tools that could do something under this configuration, in a stable order.
    pub fn available(&self, config: &Config) -> Vec<ToolSpec> {
        self.tools.values().filter(|tool| usable(tool.need(), config)).map(|tool| tool.spec()).collect()
    }
}

pub fn usable(need: Need, config: &Config) -> bool {
    match need {
        Need::Read => true,
        Need::Write => config.roots.iter().any(|root| root.write),
        Need::Command => config.roots.iter().any(|root| root.commands),
        Need::Extensions => config.extensions,
    }
}
