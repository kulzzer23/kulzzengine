pub mod war_exhaustion;

#[cfg(test)]
mod _template;

use crate::sdk::{ModuleHost, ModuleInitError};

pub fn register_all_modules(host: &mut ModuleHost) -> Result<(), ModuleInitError> {
    host.add_module(Box::new(war_exhaustion::WarExhaustion::default()))
}
