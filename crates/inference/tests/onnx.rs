//! C022: optional ONNX adapter on a validated test model, cancellable, and
//! the manual flow untouched while disabled.

use creativity_inference::*;
use image::{Rgba, RgbaImage};
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("crt-onnx-{tag}-{}", uuid_like()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn uuid_like() -> String {
    format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos())
}

/// Left half green screen, right half red; 300×200 so tiles do not divide it.
fn picture() -> RgbaImage {
    RgbaImage::from_fn(300, 200, |x, _| if x < 150 { Rgba([20, 220, 30, 255]) } else { Rgba([200, 40, 40, 255]) })
}

#[test]
fn the_test_model_is_verified_validated_and_run_tile_by_tile() {
    let dir = tmp("pkg");
    write_sample_package(&dir).unwrap();
    let pkg = ModelPackage::open(&dir).unwrap();
    let rep = pkg.validate().unwrap();
    assert_eq!(rep.opset, 13);
    assert_eq!(rep.operators, ["Conv", "Sigmoid"]);
    assert_eq!(rep.device, "CPU");

    let mut calls = 0;
    let mask = segment(&pkg, &picture(), &mut |_| {
        calls += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(calls, 2, "two 256-px tiles across, one down");
    assert!(mask.get_pixel(10, 10)[0] < 5, "green screen goes");
    assert!(mask.get_pixel(299, 199)[0] > 250, "the subject stays, edges included");
    let cut = apply_mask(&picture(), &mask);
    assert!(cut.get_pixel(10, 10)[3] < 5 && cut.get_pixel(290, 10)[3] > 250);
}

#[test]
fn a_tampered_model_is_refused() {
    let dir = tmp("bad");
    write_sample_package(&dir).unwrap();
    let mut bytes = std::fs::read(dir.join(MODEL)).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(dir.join(MODEL), bytes).unwrap();
    assert!(ModelPackage::open(&dir).unwrap_err().contains("SHA-256"));
}

#[test]
fn inference_stops_when_cancelled() {
    let dir = tmp("cancel");
    write_sample_package(&dir).unwrap();
    let pkg = ModelPackage::open(&dir).unwrap();
    let r = segment(&pkg, &picture(), &mut |_| Err("cancelado".into()));
    assert_eq!(r.unwrap_err(), "cancelado");
}

#[test]
fn assistance_is_off_until_enabled_and_suggestions_are_traceable() {
    let reg = Registry { dir: tmp("reg") };
    assert_eq!(reg.require_enabled().unwrap_err(), DISABLED);
    let src = tmp("src");
    write_sample_package(&src).unwrap();
    let (pkg, _) = reg.install(&src).unwrap();
    assert_eq!(reg.for_task(Task::Segmentation).unwrap().manifest.id, SAMPLE_ID);
    assert_eq!(reg.require_enabled().unwrap_err(), DISABLED, "installing does not enable");
    reg.set_enabled(true).unwrap();
    reg.require_enabled().unwrap();

    let root = tmp("proj");
    std::fs::create_dir_all(root.join("assets/originals")).unwrap();
    picture().save(root.join("assets/originals/heroe.png")).unwrap();
    let s = Suggestions::segment(&root, "assets/originals/heroe.png", &pkg, &mut |_| Ok(())).unwrap();
    assert_eq!(s.status, Status::Pending);
    assert_eq!(s.model_id, SAMPLE_ID);
    assert_eq!(s.model_sha256, pkg.manifest.sha256);
    assert!(root.join(&s.output).is_file());
    let again = Suggestions::segment(&root, "assets/originals/heroe.png", &pkg, &mut |_| Ok(())).unwrap();
    assert_eq!(again.id, s.id, "same image, model and parameters reuse the result");
    Suggestions::set_status(&root, &s.id, Status::Rejected).unwrap();
    let fresh = Suggestions::segment(&root, "assets/originals/heroe.png", &pkg, &mut |_| Ok(())).unwrap();
    assert_ne!(fresh.id, s.id);
    assert_eq!(Suggestions::load(&root).items.len(), 2);
    assert!(Suggestions::segment(&root, "../fuera.png", &pkg, &mut |_| Ok(())).is_err());
}
