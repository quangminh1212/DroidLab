//! Batch planning and pushing against a recording fake `adb`.

use droidlab_adb::{Adb, AdbError, AdbRunner};
use droidlab_controller::transfer::{plan, sanitize, send, SendRequest, SendSlot};
use std::sync::Mutex;

#[derive(Default)]
struct Rec(Mutex<Vec<Vec<String>>>);
impl AdbRunner for Rec {
    fn run(&self, args: &[&str]) -> Result<String, AdbError> {
        self.0.lock().unwrap().push(args.iter().map(|s| (*s).to_owned()).collect());
        Ok(if args.contains(&"push") { "1 file pushed".into() } else { String::new() })
    }
}

#[test]
fn sanitize_blocks_quotes_flags_and_traversal() {
    assert_eq!(sanitize("a'b;c"), "a_b_c");
    assert_eq!(sanitize(".."), "f");
    assert_eq!(sanitize("-rf"), "f-rf");
    assert_eq!(sanitize("ảnh đẹp.jpg"), "ảnh_đẹp.jpg");
}

#[test]
fn plan_rejects_relative_and_empty() {
    assert!(plan(&["rel/path.jpg".into()]).is_err());
    assert!(plan(&[]).is_err());
}

#[test]
fn send_pushes_files_and_caption_to_every_phone() {
    let dir = std::env::temp_dir().join("dl-transfer-test");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a b.jpg");
    std::fs::write(&f, b"x").unwrap();
    let items = plan(&[f.to_string_lossy().into_owned()]).unwrap();
    assert_eq!(items[0].remote, "a_b.jpg");
    let req = SendRequest {
        paths: vec![],
        caption: "hello".into(),
        folder: "post 1".into(),
        serials: vec!["10.0.0.7:5555".into(), "R58".into()],
    };
    let adb = Adb::new(Rec::default());
    let slot = SendSlot::default();
    send(&adb, &req, &items, &slot);
    let view = slot.0.lock().unwrap().clone();
    assert!(!view.running);
    assert_eq!((view.done, view.total), (4, 4));
    let results = view.results.unwrap();
    assert!(results.iter().all(|r| r.ok == 2 && r.failed == 0));
    let calls = adb.runner.0.lock().unwrap();
    assert!(calls.iter().any(|c| c.contains(&"/sdcard/Pictures/DroidLab/post_1/a_b.jpg".to_owned())));
    assert!(calls.iter().any(|c| c.contains(&"/sdcard/Pictures/DroidLab/post_1/caption.txt".to_owned())));
}
