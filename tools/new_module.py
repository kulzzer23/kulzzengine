import argparse
from pathlib import Path

MODULE_DIR = Path("crates/core_sim/src/modules")

def module_name(slug):
    return slug.strip().lower().replace("-", "_")

def create_module(slug, dsl):
    name = module_name(slug)
    if not name or not all(ch.isalnum() or ch == "_" for ch in name):
        raise SystemExit("invalid module slug")
    target = MODULE_DIR / (name + ".rs")
    template = MODULE_DIR / "_template.rs"
    if target.exists():
        raise SystemExit("module already exists")
    type_name = "".join(part.title() for part in name.split("_")) + "Module"
    text = '''use crate::sdk::{{
    BinReader, BinWriter, ConfigValue, FieldKind, FieldSpec, GameSignal, IdRemapView,
    ModifierSink, ModuleCmd, ModuleDiag, ModuleId, ModuleLoadError, ModuleManifest,
    OpSpec, SimModule, UiModulePanel, WorldCtx, WorldRead,
}};
use crate::{{CommandError, CommandOutcome, CountryId, Fixed64}};

#[derive(Default)]
pub struct {type_name};

impl SimModule for {type_name} {{
    fn manifest(&self) -> ModuleManifest {{
        ModuleManifest {{
            id: ModuleId(crate::sdk::module_id_from_slug("{slug}")),
            slug: "{slug}",
            version: 1,
            name_ru: "{slug}",
            depends_on: &[],
            priority: 100,
            tick_mask: crate::sdk::TickMask::SIGNALS_ONLY,
        }}
    }}
    fn ops(&self) -> &'static [OpSpec] {{ &[] }}
    fn config_schema(&self) -> &'static [FieldSpec] {{ &[] }}
    fn apply_config(&mut self, _values: &[ConfigValue]) -> bool {{ true }}
    fn contribute_modifiers(&self, _country: CountryId, _read: &WorldRead<'_>, _sink: &mut ModifierSink) {{}}
    fn on_signal(&mut self, _signal: &GameSignal, _ctx: &mut WorldCtx<'_>) {{}}
    fn handle_cmd(&mut self, _cmd: &ModuleCmd, _ctx: &mut WorldCtx<'_>) -> Result<CommandOutcome, CommandError> {{
        Err(CommandError::InvalidMechanic)
    }}
    fn state_hash(&self) -> u64 {{ 0 }}
    fn save_state(&self, _out: &mut BinWriter) {{}}
    fn load_state(&mut self, _input: &mut BinReader<'_>, _saved_ver: u16, _remap: &IdRemapView<'_>) -> Result<(), ModuleLoadError> {{ Ok(()) }}
    fn export_panel(&self, _viewer: CountryId, _read: &WorldRead<'_>) -> UiModulePanel {{
        UiModulePanel {{ module_id: self.manifest().id, slug: "{slug}", title_ru: "{slug}", subtitle_ru: String::new(), items: Vec::new() }}
    }}
    fn validate(&self, _read: &WorldRead<'_>) -> ModuleDiag {{ ModuleDiag {{ ok: true, messages: Vec::new() }} }}
}}
'''.replace("{type_name}", type_name).replace("{slug}", slug)
    target.write_text(text, encoding="utf-8", newline="")
    mod = MODULE_DIR / "mod.rs"
    mod_text = mod.read_text(encoding="utf-8")
    mod_text = mod_text.replace("pub mod war_exhaustion;\n", "pub mod war_exhaustion;\npub mod " + name + ";\n")
    mod_text = mod_text.replace(
        "    host.add_module(Box::new(war_exhaustion::WarExhaustion::default()))",
        "    host.add_module(Box::new(war_exhaustion::WarExhaustion::default()))?;\n"
        "    host.add_module(Box::new(" + name + "::" + type_name + "::default()))",
    )
    mod.write_text(mod_text, encoding="utf-8", newline="")
    if dsl:
        dsl_target = Path("game/common/modules") / (name + ".dsl")
        dsl_target.parent.mkdir(parents=True, exist_ok=True)
        dsl_target.write_text("// TODO: module DSL\n", encoding="utf-8", newline="")
    print(target)

def main():
    parser = argparse.ArgumentParser(description="Create a core_sim module skeleton")
    parser.add_argument("slug", nargs="?")
    parser.add_argument("--dsl", action="store_true")
    args = parser.parse_args()
    if not args.slug:
        parser.print_help()
        return
    create_module(args.slug, args.dsl)

if __name__ == "__main__":
    main()
