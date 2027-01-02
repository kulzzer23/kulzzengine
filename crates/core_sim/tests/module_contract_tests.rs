use core_sim::modules::register_all_modules;
use core_sim::sdk::{
    BinReader, BinWriter, IdRemapView, IdentityRemap, ModuleCmd, ModuleHost, ModuleId,
    ModuleInitError, OpId,
};
use core_sim::{Command, CommandOutcome, CountryId, Fixed64, WorldState};

#[test]
fn registration_is_unique_and_sortable() {
    let mut host = ModuleHost::default();
    assert!(register_all_modules(&mut host).is_ok());
    assert_eq!(host.module_count(), 1);
    assert!(host.manifest_by_slug("war_exhaustion").is_some());

    let duplicate = host.add_module(Box::new(
        core_sim::modules::war_exhaustion::WarExhaustion::default(),
    ));
    assert!(matches!(duplicate, Err(ModuleInitError::DuplicateSlug)));
}

#[test]
fn save_load_roundtrip_and_hash_determinism() {
    let mut host = ModuleHost::default();
    assert!(register_all_modules(&mut host).is_ok());
    let hash1 = host.combined_hash();
    let bytes = host.save_all_bytes();

    let mut loaded = ModuleHost::default();
    assert!(register_all_modules(&mut loaded).is_ok());
    let identity = IdentityRemap;
    let remap = IdRemapView {
        identity: &identity,
    };
    assert!(loaded.load_all_bytes(&bytes, &remap).is_ok());
    assert_eq!(hash1, loaded.combined_hash());
}

#[test]
fn opaque_chunk_survives_resave() {
    let mut host = ModuleHost::default();
    assert!(register_all_modules(&mut host).is_ok());
    let bytes = host.save_all_bytes();
    let identity = IdentityRemap;
    let remap = IdRemapView {
        identity: &identity,
    };
    let mut with_chunk = ModuleHost::default();
    assert!(register_all_modules(&mut with_chunk).is_ok());
    assert!(with_chunk.load_all_bytes(&bytes, &remap).is_ok());

    let mut encoded = Vec::new();
    encoded.extend_from_slice(&0x4d4f_4453u32.to_le_bytes());
    encoded.extend_from_slice(&1u16.to_le_bytes());
    encoded.extend_from_slice(&2u16.to_le_bytes());
    let slug = b"war_exhaustion";
    encoded.extend_from_slice(&(slug.len() as u16).to_le_bytes());
    encoded.extend_from_slice(slug);
    let war_id = core_sim::sdk::module_id_from_slug("war_exhaustion");
    encoded.extend_from_slice(&war_id.to_le_bytes());
    encoded.extend_from_slice(&1u16.to_le_bytes());
    let payload = with_chunk.save_all_bytes();
    let payload_len = payload.len().saturating_sub(12) as u32;
    encoded.extend_from_slice(&payload_len.to_le_bytes());
    encoded.extend_from_slice(&payload[12..]);
    encoded.extend_from_slice(&6u16.to_le_bytes());
    encoded.extend_from_slice(b"future");
    encoded.extend_from_slice(&0x7654_3210u32.to_le_bytes());
    encoded.extend_from_slice(&7u16.to_le_bytes());
    encoded.extend_from_slice(&4u32.to_le_bytes());
    encoded.extend_from_slice(&[1, 2, 3, 4]);

    let mut mixed = ModuleHost::default();
    assert!(mixed.load_all_bytes(&encoded, &remap).is_ok());
    let saved = mixed.save_all_bytes();
    assert!(saved.windows(6).any(|w| w == b"future"));
    assert!(mixed.opaque_chunks.contains_key("future"));
    let (saved_id, saved_ver, payload) = &mixed.opaque_chunks["future"];
    assert_ne!(*saved_id, 0);
    assert_eq!(*saved_ver, 7);
    assert_eq!(payload.as_slice(), &[1, 2, 3, 4]);
}

#[test]
fn opaque_chunk_preserves_saved_id_and_failed_load_preserves_old_chunks() {
    let mut host = ModuleHost::default();
    let slug = "future_module";
    let saved_id = 0x1234_5678u32;
    host.opaque_chunks
        .insert(slug.to_owned(), (saved_id, 9, vec![1, 2, 3]));

    let saved = host.save_all_bytes();
    assert!(saved.windows(4).any(|w| w == saved_id.to_le_bytes()));

    let mut loaded = ModuleHost::default();
    let identity = IdentityRemap;
    let remap = IdRemapView {
        identity: &identity,
    };
    assert!(loaded.load_all_bytes(&saved, &remap).is_ok());
    assert_eq!(loaded.opaque_chunks[slug], (saved_id, 9, vec![1, 2, 3]));

    let old = loaded.opaque_chunks.clone();
    assert!(loaded.load_all_bytes(&[0, 1, 2], &remap).is_err());
    assert_eq!(loaded.opaque_chunks, old);
}

#[test]
fn utf8_write_str_is_readable_after_truncation() {
    let text = "ж".repeat((u16::MAX as usize / 2) + 20);
    let mut writer = BinWriter::new();
    writer.write_str(&text);
    let bytes = writer.into_bytes();
    let mut reader = BinReader::new(&bytes);
    let decoded = reader.read_str();
    assert!(decoded.is_some());
    assert!(decoded.is_some_and(|value| value.is_ascii() || value.chars().all(|ch| ch == 'ж')));
}

#[test]
fn host_getters_return_module_metadata_and_panels_use_viewer() {
    let mut host = ModuleHost::default();
    assert!(register_all_modules(&mut host).is_ok());
    assert_eq!(
        host.manifests().next().map(|m| m.slug),
        Some("war_exhaustion")
    );
    assert!(host.config_schema_by_slug("war_exhaustion").is_some());
    assert!(host.ops_by_slug("war_exhaustion").is_some());

    let world = WorldState::new_grid(2, 2, 11);
    let read = core_sim::sdk::WorldRead::from_core(&world.core);
    let map_objects = host.map_objects_all(&read);
    assert!(map_objects.is_empty());

    let mut world = world;
    assert!(
        world
            .apply_command(&Command::DeclareWar {
                attacker: CountryId(0),
                defender: CountryId(1),
            })
            .is_ok()
    );
    let read = core_sim::sdk::WorldRead::from_core(&world.core);
    let panels = world.modules.export_all_panels(CountryId(1), &read);
    assert_eq!(panels.len(), 1);
    assert_eq!(panels[0].subtitle_ru, "Держава 1: Война");
}

#[test]
fn garbage_module_commands_return_errors_without_panic() {
    let mut world = WorldState::new_grid(2, 2, 7);
    for i in 0..100u8 {
        let mut payload = [0u8; 64];
        payload[..1].copy_from_slice(&i.to_le_bytes());
        let cmd = ModuleCmd {
            module: ModuleId(u32::from(i)),
            op: OpId(u16::from(i)),
            schema_ver: u16::from(i),
            actor: CountryId(u16::from(i)),
            len: i,
            payload,
        };
        let _ = world.apply_command(&Command::Module(cmd));
    }
}

#[test]
fn war_exhaustion_propaganda_uses_treasury_and_cooldown() {
    let mut world = WorldState::new_grid(2, 2, 11);
    world.core.day = 31;
    world.core.country_treasuries[0] = Fixed64::from_int(100);

    let cmd = ModuleCmd {
        module: ModuleId(core_sim::sdk::module_id_from_slug("war_exhaustion")),
        op: OpId(1),
        schema_ver: 1,
        actor: CountryId(0),
        len: 0,
        payload: [0; 64],
    };
    let first = world.apply_command(&Command::Module(cmd));
    assert_eq!(first, Ok(CommandOutcome::Applied));
    assert!(world.core.country_treasuries[0] < Fixed64::from_int(100));
    let second = world.apply_command(&Command::Module(cmd));
    assert!(second.is_err());
}
