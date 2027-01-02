#![cfg(test)]

use crate::sdk::{
    BinReader, BinWriter, FieldSpec, GameSignal, IdRemapView, ModifierSink, ModuleCmd, ModuleDiag,
    ModuleLoadError, ModuleManifest, OpSpec, SimModule, UiModulePanel, WorldCtx, WorldRead,
};
use crate::{CommandError, CommandOutcome, CountryId};

pub struct TemplateModule;

impl SimModule for TemplateModule {
    fn manifest(&self) -> ModuleManifest {
        unreachable!("test-only template; instantiate in a real module")
    }
    fn ops(&self) -> &'static [OpSpec] {
        &[]
    }
    fn config_schema(&self) -> &'static [FieldSpec] {
        &[]
    }
    fn contribute_modifiers(
        &self,
        _country: CountryId,
        _read: &WorldRead<'_>,
        _sink: &mut ModifierSink,
    ) {
    }
    fn on_signal(&mut self, _signal: &GameSignal, _ctx: &mut WorldCtx<'_>) {}
    fn handle_cmd(
        &mut self,
        _cmd: &ModuleCmd,
        _ctx: &mut WorldCtx<'_>,
    ) -> Result<CommandOutcome, CommandError> {
        Err(CommandError::InvalidMechanic)
    }
    fn state_hash(&self) -> u64 {
        0
    }
    fn save_state(&self, _out: &mut BinWriter) {}
    fn load_state(
        &mut self,
        _input: &mut BinReader<'_>,
        _saved_ver: u16,
        _remap: &IdRemapView<'_>,
    ) -> Result<(), ModuleLoadError> {
        Ok(())
    }
    fn export_panel(&self, _viewer: CountryId, _read: &WorldRead<'_>) -> UiModulePanel {
        unreachable!("test-only template")
    }
    fn validate(&self, _read: &WorldRead<'_>) -> ModuleDiag {
        ModuleDiag {
            ok: true,
            messages: Vec::new(),
        }
    }
}

#[test]
fn template_compiles() {
    let _ = TemplateModule;
}
