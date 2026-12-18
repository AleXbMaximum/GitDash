use super::*;
use crate::store::testing::{MemoryStorage, Rig};
use serde_json::json;
use std::sync::Mutex;

fn values(value: Value) -> Map<String, Value> {
    serde_json::from_value(value).unwrap()
}

fn saved(rig: &Rig) -> Value {
    let file = rig.storage.file.lock().unwrap().clone();
    serde_json::from_str(&file.unwrap().unwrap()).unwrap()
}

#[test]
fn every_kind_of_file_loads_without_losing_it() {
    let future = r#"{"version":9,"roots":["/new"]}"#;
    let damaged = r#"{"roots":["/co"#;
    // what is on disk, the roots afterwards, the copy that is kept, whether saving still works
    for (file, roots, kept, saves) in [
        (None, Value::Null, None, true),
        (
            Some(r#"{"version":1,"roots":["/a"]}"#),
            json!(["/a"]),
            None,
            true,
        ),
        (
            Some(r#"{"roots":["/a"]}"#),
            json!(["/a"]),
            Some("before-v1"),
            true,
        ),
        (Some(future), json!(["/new"]), None, false),
        (
            Some(damaged),
            Value::Null,
            Some("damaged-1700000000000"),
            true,
        ),
    ] {
        let rig = Rig::with_settings(file);
        let loaded = rig
            .ctx()
            .read(|state| state.settings.values().get("roots").cloned());
        assert_eq!(loaded.unwrap_or_default(), roots, "{file:?}");
        let copies: Vec<_> = kept
            .map(|label| (label.to_string(), file.unwrap().to_string()))
            .into_iter()
            .collect();
        assert_eq!(*rig.storage.kept.lock().unwrap(), copies, "{file:?}");
        let quiet = file.is_none() || roots == json!(["/a"]);
        assert_eq!(rig.sink.notices().is_empty(), quiet, "{file:?}");

        rig.turn(|ctx| merge(ctx, values(json!({"autoPull": true}))));
        rig.finish_work();
        if saves {
            assert_eq!(saved(&rig)["autoPull"], json!(true), "{file:?}");
        } else {
            assert_eq!(*rig.storage.writes.lock().unwrap(), 0, "{file:?}");
        }
    }
}

#[test]
fn a_file_that_cannot_be_read_or_copied_is_left_alone() {
    let unreadable = MemoryStorage {
        file: Mutex::new(Err("Permission denied.".to_string())),
        ..MemoryStorage::default()
    };
    let uncopied = MemoryStorage {
        file: Mutex::new(Ok(Some("{\"roots\":".to_string()))),
        refuses: Mutex::new(true),
        ..MemoryStorage::default()
    };
    for storage in [unreadable, uncopied] {
        let rig = Rig::with_storage(storage);
        rig.turn(|ctx| merge(ctx, values(json!({"autoPull": true}))));
        rig.finish_work();
        assert_eq!(*rig.storage.writes.lock().unwrap(), 0);
        assert_eq!(rig.sink.notices().len(), 1);
    }
}

#[test]
fn changes_during_a_write_make_one_more_write_of_the_newest_values() {
    let rig = Rig::new();
    for height in 1..=5 {
        rig.turn(move |ctx| merge(ctx, values(json!({"dockHeight": height}))));
    }
    rig.finish_work();
    assert_eq!(*rig.storage.writes.lock().unwrap(), 2);
    assert_eq!(saved(&rig), json!({"version": 1, "dockHeight": 5}));
    assert!(!rig.ctx().read(|state| state.settings.is_saving()));

    rig.turn(|ctx| merge(ctx, values(json!({"dockHeight": 5}))));
    rig.finish_work();
    assert_eq!(*rig.storage.writes.lock().unwrap(), 2, "nothing changed");
}

#[test]
fn a_disk_that_stays_full_is_reported_once() {
    let rig = Rig::new();
    *rig.storage.refuses.lock().unwrap() = true;
    for height in 1..=3 {
        rig.turn(move |ctx| merge(ctx, values(json!({"dockHeight": height}))));
        rig.finish_work();
    }
    assert_eq!(rig.sink.notices().len(), 1);
    *rig.storage.refuses.lock().unwrap() = false;
    rig.turn(|ctx| merge(ctx, values(json!({"dockHeight": 4}))));
    rig.finish_work();
    assert_eq!(saved(&rig)["dockHeight"], json!(4));
}
