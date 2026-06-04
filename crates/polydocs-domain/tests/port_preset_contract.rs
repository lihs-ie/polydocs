use polydocs_domain::{Preset, PresetError, PresetRegistry};

struct FakePresetRegistry;

impl PresetRegistry for FakePresetRegistry {
    fn get<'a>(&'a self, _name: &str) -> Option<&'a Preset> {
        None
    }

    fn all(&self) -> Vec<&Preset> {
        Vec::new()
    }

    fn is_trusted_origin(&self, _url: &str) -> bool {
        true
    }

    fn nearest<'a>(&'a self, _name: &str, _n: usize) -> Vec<&'a str> {
        Vec::new()
    }
}

#[test]
fn preset_registry_port_is_implementable() {
    assert!(FakePresetRegistry.get("rust-book").is_none());
    assert!(FakePresetRegistry.all().is_empty());
    assert!(FakePresetRegistry.is_trusted_origin("https://example.com"));
    assert!(FakePresetRegistry.nearest("rust-bok", 3).is_empty());
}

#[test]
fn preset_error_display_messages_are_stable() {
    assert_eq!(
        PresetError::NotFound {
            name: "rust-book".into(),
            suggestions: Vec::new(),
        }
        .to_string(),
        "preset not found: rust-book"
    );
}
