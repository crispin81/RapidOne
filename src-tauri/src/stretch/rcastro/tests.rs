//! Against a stand-in for RC Astro's program (fake-rc-astro.py), which has its commands and answers but not its AI.
use super::*;

fn doc(schema: u64, valid: bool, url: &str) -> Value {
    serde_json::json!({ "schemaVersion": schema, "license": { "valid": valid, "message": "m" }, "activationUrl": url })
}

#[test]
fn licence_states() {
    let at = |s: u64, v: bool| status_of(&doc(s, v, "www.rc-astro.com/a")).state;
    assert_eq!(at(5, true), "ready");
    assert_eq!(at(5, false), "unlicensed");
    // Connected already in an older version: fine to use; but it can't take a code.
    assert_eq!(at(4, true), "ready");
    assert_eq!(at(4, false), "old");
    assert_eq!(at(3, true), "old");
}

#[test]
fn only_rc_astros_pages_open() {
    let u = |s: &str| code_url(&doc(5, false, s));
    assert_eq!(u("www.rc-astro.com/account").as_deref(), Some("https://www.rc-astro.com/account"));
    assert_eq!(u("https://rc-astro.com").as_deref(), Some("https://rc-astro.com"));
    for bad in ["https://evil.com/rc-astro.com", "https://notrc-astro.com", "file:///etc/passwd", "http://www.rc-astro.com", "https://rc-astro.com@evil.com"] {
        assert_eq!(u(bad), None, "{bad}");
    }
}

#[test]
fn amounts() {
    assert_eq!(blur_args(0.0, 0.0, 0.0), None);
    assert_eq!(noise_args(0.0), None);
    assert_eq!(blur_args(9.0, -0.25, 0.5).unwrap(), ["--ss", "0.70", "--ash", "-0.25", "--sn", "0.50"]);
    assert_eq!(noise_args(0.8).unwrap(), ["--dn", "0.80"]);
}

/// The whole way: found, each tool connected on its own, a picture through each, back to ours.
#[test]
fn stretch_with_rc_astro() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("rapidone-rctest-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let prog = dir.join(EXE);
    std::fs::write(&prog, include_str!("fake-rc-astro.py")).unwrap();
    std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
    crate::mask::set_user_models_dir(dir.join("models"));
    // (Another test may have set the folder first.)
    std::fs::create_dir_all(crate::mask::user_models_dir().unwrap()).unwrap();
    let runs = || std::fs::read_to_string(dir.join("runs.txt")).unwrap_or_default();

    assert!(pick("/bin/ls").is_err());
    pick(&prog.to_string_lossy()).unwrap();
    assert_eq!(status(Tool::Blur).state, "unlicensed");

    // An upright picture whose rows differ, so a flip shows.
    let (w, h) = (40usize, 30usize);
    let rgb: Vec<f32> = (0..w * h * 3).map(|i| 0.05 + 0.3 * ((i / 3 / w) as f32 / h as f32) + 0.01 * (i % 3) as f32).collect();
    let stack = dir.join("stack.fits");
    super::super::write_fits(&stack, &rgb, w, h, None).unwrap();
    let stack = stack.to_string_lossy().to_string();
    let near = |a: &str, f: &dyn Fn(f32) -> f32| {
        let (v, aw, ah) = load_linear(Path::new(a), 0).unwrap();
        assert_eq!((aw, ah), (w, h));
        for (x, y) in v.iter().zip(&rgb) {
            assert!((x - f(*y)).abs() < 1e-5, "{x} {}", f(*y));
        }
    };

    // Not connected: an error that says what to do, never another tool's picture.
    let blur = StretchParams { rc_deblur: true, rc_blur_stars: 50.0, ..Default::default() };
    let e = effective(&stack, &blur).unwrap_err();
    assert!(e.contains("BlurXTerminator") && e.contains("isn't connected") && e.contains("Press RC in the group") && e.contains("go back"), "{e}");

    // A wrong code, something that isn't one, then the right one.
    let s = connect(Tool::Blur, Some("BADCODE")).unwrap();
    assert_eq!((s.state.as_str(), s.message.as_deref()), ("unlicensed", Some("That activation code isn't valid.")));
    assert!(connect(Tool::Blur, Some("--activate")).is_err());
    let s = connect(Tool::Blur, Some(" GOODCODE ")).unwrap();
    assert_eq!(s.state, "ready");
    // Each on its own: Noise is owned but not on yet, Stars isn't owned. The account's email never comes through.
    let n = check(Tool::Noise);
    assert_eq!(n.state, "owned");
    let st = check(Tool::Star);
    assert_eq!((st.state.as_str(), st.message.as_deref()), ("unlicensed", Some("Not owned.")));
    assert!(!format!("{n:?}{st:?}").contains("secret@"));
    assert_eq!(connect(Tool::Noise, None).unwrap().state, "ready");

    // The same ask again now it's connected (the kept failure is forgotten).
    let (b, _) = effective(&stack, &blur).unwrap();
    near(&b, &|x| x * 1.35);
    assert!(runs().lines().last().unwrap().contains("--ss 0.35 --ash 0.00 --sn 0.00"), "{}", runs());

    // Noise after Blur, made once, and all at 0 runs nothing.
    let both = StretchParams { rc_noise: true, rc_noise_strength: 100.0, ..blur.clone() };
    let (n, _) = effective(&stack, &both).unwrap();
    near(&n, &|x| x * 1.35 * 0.9);
    let before = runs();
    assert_eq!(effective(&stack, &both).unwrap().0, n);
    let zero = StretchParams { rc_noise: true, rc_deblur: true, rc_stars: true, ..Default::default() };
    assert_eq!(effective(&stack, &zero).unwrap().0, stack);
    // An ask that a newer one has overtaken doesn't run.
    let late = StretchParams { rc_noise_strength: 40.0, ..both.clone() };
    assert_eq!(effective_or(&stack, &late, &|| true).unwrap_err(), SUPERSEDED);
    assert_eq!(runs(), before);
    // Off again: the stack as it was.
    assert_eq!(effective(&stack, &StretchParams::default()).unwrap().0, stack);

    // Stars: the starless copy the right way up though this answer is written top row first; kept apart from StarNet's.
    std::fs::write(dir.join("licensed.txt"), "bxt nxt sxt").unwrap();
    let q = StretchParams { rc_stars: true, ..Default::default() };
    let sl = stars::linear(&stack, &q, &|| false).unwrap();
    near(&sl, &|x| x.min(0.2));
    assert!(stars::made(&stack, &q).is_some());
    assert!(stars::made(&stack, &StretchParams::default()).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
