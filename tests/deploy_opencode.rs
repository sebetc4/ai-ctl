//! The OpenCode configuration ai-ctl ships against the shipped inventory:
//! each model it offers is one the gateway serves, its context and output
//! within the model's `ctx_size`, as `docs/stack.md` §7.2 says.

use std::path::Path;

use ai_ctl::infrastructure::inventory_file::{SHIPPED, parse, render};
use serde_json::Value;

const OPENCODE: &str = include_str!("../deploy/opencode.json");
/// The provider `deploy/opencode.json` declares for the gateway.
const PROVIDER: &str = "llamacpp";

#[test]
fn opencode_names_only_shipped_models_within_their_context() {
    let inventory = parse(&render(SHIPPED, Path::new("/ai/models")).unwrap()).unwrap();
    let opencode: Value = serde_json::from_str(OPENCODE).unwrap();
    let offered = opencode["provider"][PROVIDER]["models"]
        .as_object()
        .expect("opencode.json declares the gateway's models");
    assert!(!offered.is_empty());
    for (id, offer) in offered {
        let model = inventory
            .models()
            .iter()
            .find(|model| model.id == *id)
            .unwrap_or_else(|| panic!("{id} is not in the shipped inventory"));
        let limit = &offer["limit"];
        let asked = limit["context"].as_u64().unwrap() + limit["output"].as_u64().unwrap();
        let ctx_size = model.ctx_size.expect("a language model has a ctx_size");
        assert!(
            asked <= u64::from(ctx_size),
            "{id}: {asked} over its ctx_size {ctx_size}"
        );
    }
    for key in ["model", "small_model"] {
        let named = opencode[key].as_str().unwrap();
        let id = named
            .strip_prefix(&format!("{PROVIDER}/"))
            .unwrap_or_else(|| panic!("{key} {named} is not the gateway's"));
        assert!(offered.contains_key(id), "{key} {named} is not offered");
    }
}
